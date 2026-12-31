//! The cartridge's side of the console: one sandboxed process that runs the
//! cart's WebAssembly on Zap and gives it WebGPU, Web Audio, input and files.
//! It owns no window, device or path: frames, samples and save requests go
//! to the broker over the pipes it was started with.
mod compression;
mod cores;
mod input;
mod jobs;
mod ranks;
mod turbo;
pub mod fonts;
pub mod ipc;
mod web;

use anyhow::{Context, Result, bail, ensure};
use ipc::{Effect, Frame, Launch, Output};
use std::{
    collections::VecDeque,
    fs::File,
    io::{Read, Write},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicI32, AtomicUsize, Ordering::*},
    },
    time::Instant,
};
use zap::{Caller, Instance, Linker, Module, SharedMemory, Value};
use zeus_cart::Cart;

pub type Game = Arc<Cart<memmap2::Mmap>>;
pub fn open(file: &File) -> Result<Game> {
    open_with(file, |_, _| {})
}
/// `progress` hears the packed bytes verified so far and their total.
pub fn open_with(file: &File, progress: impl FnMut(usize, usize)) -> Result<Game> {
    // SAFETY: the broker passes a read-only, unlinked snapshot and retains no writer.
    let cart = Cart::open_with(unsafe { memmap2::MmapOptions::new().no_probe_handle().map(file)? }, progress)?;
    Ok(Arc::new(cart))
}

type Broker = Arc<Mutex<(Box<dyn Write + Send>, Box<dyn Read + Send>)>>;

/// What every CPU of the cartridge shares.
pub(crate) struct Shared {
    #[cfg(target_os = "linux")]
    restore_affinity: Box<dyn Fn() + Send + Sync>,
    game: Game,
    launch: Launch,
    max_width: u32,
    preview: AtomicBool,
    start: Instant,
    broker: Broker,
    input: input::Feed,
    team: Option<ranks::Team>,
    effects: Mutex<Vec<Effect>>,
    pointer_lock: Mutex<(bool, u32)>,
    /// The on-screen keyboard is asked for: odd, and new with each asking.
    keyboard: std::sync::atomic::AtomicU32,
    /// The sensors started: a bit for each `SensorType`.
    sensors: Vec<std::sync::atomic::AtomicU8>,
    /// The ranks whose startup is over: every thread of one may then ask
    /// for rumble or the pointer.
    running: Vec<AtomicBool>,
    /// The texture last made ready for this console's GPU, by its URL: a
    /// fetch asks for its size and then its bytes, often in parts.
    fetched: Mutex<(String, Arc<Vec<u8>>)>,
    /// How far the game has said its own loading is, of 1000.
    loading: std::sync::atomic::AtomicU16,
    jobs: jobs::Jobs,
    stream_id: std::sync::atomic::AtomicU32,
    compression: u32,
    /// The open `CompressionStream`s and `DecompressionStream`s, by number less one.
    streams: Mutex<std::collections::HashMap<(usize, u32), Arc<Mutex<jobs::Channel>>>>,
    done: AtomicBool,
    /// Why the game ended, if not by its own orderly choice.
    fault: Mutex<Option<String>>,
    gpu: Mutex<zeus_gpu::Engine>,
    audio: zeus_audio::Engine,
    video: zeus_video::Engine,
    program: OnceLock<(Module, Linker<Cpu>)>,
    threads: AtomicI32,
    /// Those of them that have not ended.
    live: AtomicI32,
}
pub(crate) struct Cpu {
    shared: Arc<Shared>,
    rank: usize,
    helper: bool,
    /// A successful AudioWorklet creation permits its SDK pthread.
    worklet: u64,
    media_started: bool,
}
impl Cpu {
    fn new(shared: &Arc<Shared>, rank: usize) -> Self {
        Self { shared: shared.clone(), rank, helper: false, worklet: 0, media_started: false }
    }
}
impl std::ops::Deref for Cpu {
    type Target = Arc<Shared>;
    fn deref(&self) -> &Self::Target { &self.shared }
}
pub(crate) type Call<'a> = Caller<'a, Cpu>;

/// The game asked to end (`close()`, `exit()`): not an error.
#[derive(Debug)]
struct Closed;
impl std::fmt::Display for Closed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("closed")
    }
}
impl std::error::Error for Closed {}

/// Bind every import the program names. A host function takes and returns
/// the raw bits of its values, so one table serves any pointer width libc
/// was built with.
fn link(module: &Module) -> Result<Linker<Cpu>> {
    let mut linker = Linker::new();
    for (ns, name, ty) in module.imports() {
        ensure!(zeus_cart::accepts_import(ns, name, ty), "unsupported host ABI for {ns}.{name}");
        let f = web::import(ns, name).with_context(|| format!("unknown import {ns}.{name}"))?;
        let results = ty.results().to_vec();
        ensure!(results.len() <= 1, "{ns}.{name} returns several values");
        linker.func(ns, name, ty.clone(), move |mut c, args| {
            let mut words = [0u64; 12];
            ensure!(args.len() <= words.len(), "too many arguments");
            for (w, a) in words.iter_mut().zip(args) {
                *w = match *a {
                    Value::I32(v) => v as u32 as u64,
                    Value::I64(v) => v as u64,
                    Value::F32(v) => v.to_bits() as u64,
                    Value::F64(v) => v.to_bits(),
                    Value::V128(_) => bail!("vector argument"),
                }
            }
            let r = f(&mut c, &words[..args.len()])?;
            Ok(results
                .iter()
                .map(|t| match t {
                    zap::ValType::I32 => Value::I32(r as i32),
                    zap::ValType::F32 => Value::F32(f32::from_bits(r as u32)),
                    zap::ValType::F64 => Value::F64(f64::from_bits(r)),
                    _ => Value::I64(r as i64),
                })
                .collect())
        });
    }
    Ok(linker)
}

/// Run an export if the program has it, with zeroes for whatever it takes
/// (C's `main` may be compiled to take an empty argument list). What `main`
/// returns is its exit status: not 0 is a failure.
fn run(instance: &mut Instance<Cpu>, module: &Module, name: &str) -> Result<()> {
    if let Some(ty) = module.export_type(name) {
        let args: Vec<Value> = ty
            .params()
            .iter()
            .map(|t| match t {
                zap::ValType::I32 => Value::I32(0),
                zap::ValType::F32 => Value::F32(0.),
                zap::ValType::F64 => Value::F64(0.),
                _ => Value::I64(0),
            })
            .collect();
        if let Some(Value::I32(status)) = instance.call_values(name, &args)?.first()
            && *status != 0
        {
            instance.data().report_exit(*status as u32);
            bail!("{name} returned {status}")
        }
    }
    Ok(())
}

fn startup(cpu: &mut Instance<Cpu>, module: &Module) -> Result<()> {
    run(cpu, module, "_initialize")?;
    if module.export_type("__web_start").is_some() {
        let mut state = cpu.call::<_, i32>("__web_start", ())?;
        while state > 0 {
            if cpu.data().done.load(Acquire) {
                return Err(Closed.into());
            }
            std::thread::sleep(std::time::Duration::from_micros(250));
            state = cpu.call::<_, i32>("__web_pump", ())?;
        }
        ensure!(state == 0, "game startup failed");
    }
    let cpu = cpu.data();
    cpu.running[cpu.rank].store(true, Release);
    Ok(())
}

// No animation time or input ticks elapse during the final completion turns.
fn shutdown(cpu: &mut Instance<Cpu>, module: &Module) -> Result<()> {
    if module.export_type("__web_pending").is_none() {
        return Ok(());
    }
    let until = Instant::now() + std::time::Duration::from_millis(ipc::QUIT_GRACE_MS - 300);
    while cpu.call::<_, i32>("__web_pending", ())? != 0 {
        if Instant::now() >= until {
            break;
        }
        cpu.call::<_, i32>("__web_pump", ())?;
        std::thread::sleep(std::time::Duration::from_micros(250));
    }
    Ok(())
}

/// A thread of the game's that has ended, however it did.
struct Ended<'a>(&'a Shared);
impl Drop for Ended<'_> {
    fn drop(&mut self) {
        self.0.live.fetch_sub(1, AcqRel);
    }
}
impl Shared {
    fn wanted_sensors(&self) -> u8 {
        self.sensors.iter().fold(0, |mask, value| mask | value.load(Relaxed))
    }
    fn finish(&self) {
        self.done.store(true, Release);
        self.input.close();
        if let Some(t) = &self.team { t.wake() }
    }
    fn fail(&self, reason: String) {
        self.fault.lock().unwrap().get_or_insert(reason);
        self.finish();
        if let Some(t) = &self.team { t.cancel.cancel() }
    }

    // Report the actual guest code separately from the worker's exit code
    // and from the game's own (untrusted, bounded) log messages.
    fn report_exit(&self, code: u32) {
        let packet = ipc::Request::Exit(code);
        let _ = ipc::write(&mut self.broker.lock().unwrap().0, &packet);
    }

    /// Another CPU: `wasi_thread_start` in an instance of its own on the
    /// same memory. Answers the thread's number, or a negative errno.
    pub(crate) fn spawn(self: &Arc<Self>, memory: &SharedMemory, arg: u64, rank: usize, worklet: u64) -> i32 {
        const EAGAIN: i32 = 6;
        if self.team.is_some() && worklet == 0 { return -EAGAIN }
        // Sixty-four at once; a thread that has ended makes room for another.
        // (A thread's number is not used again, and has 29 bits.)
        if self.live.fetch_add(1, AcqRel) >= 64 {
            self.live.fetch_sub(1, AcqRel);
            return -EAGAIN;
        }
        let tid = self.threads.fetch_add(1, AcqRel) + 1;
        if !(1..1 << 29).contains(&tid) {
            self.live.fetch_sub(1, AcqRel);
            return -EAGAIN;
        }
        let (shared, memory) = (self.clone(), memory.clone());
        let made = std::thread::Builder::new()
            .name(format!("cpu {tid}"))
            .stack_size(4 << 20)
            .spawn(move || {
                #[cfg(target_os = "linux")]
                if worklet == u64::MAX { (shared.restore_affinity)(); }
                let (module, linker) = shared.program.get().unwrap();
                let shared = &shared;
                let _ended = Ended(shared);
                let result = linker
                    .instantiate_with_memory(module, Cpu { helper: true, worklet, ..Cpu::new(shared, rank) }, None, None, Some(&memory))
                    .and_then(|mut i| i.call::<_, ()>("wasi_thread_start", (tid, arg as u32)));
                if let Err(e) = result
                    && !e.is::<Closed>()
                {
                    shared.fail(format!("cpu {tid}: {e:#}"));
                }
            });
        if made.is_ok() {
            tid
        } else {
            self.live.fetch_sub(1, AcqRel);
            -EAGAIN
        }
    }
}

struct Ram(Arc<zap::Budget>);
impl zeus_video::Budget for Ram {
    fn take(&self, pages: u64) -> bool { self.0.take(pages) }
    fn give(&self, pages: u64) { self.0.give(pages) }
}
impl zeus_gpu::SharedBudget for Ram {
    fn take(&self, pages: u64) -> bool { self.0.take(pages) }
    fn give(&self, pages: u64) { self.0.give(pages) }
}

/// Whether cartridges are compiled with Zap's register checks: what
/// `ZEUS_ZAP_CANARY` says, in a player built with the `canary` feature
/// and in no other.
fn canary(asked: Option<&std::ffi::OsStr>) -> bool {
    cfg!(feature = "canary") && asked.is_some_and(|v| v == "1")
}

#[test]
fn only_a_development_player_takes_the_canary() {
    assert!(!canary(None));
    assert_eq!(canary(Some("1".as_ref())), cfg!(feature = "canary"));
    let asked = zap::Config { canary: true, ..Default::default() };
    assert_eq!(zap::Engine::for_cartridge(asked).is_ok(), cfg!(feature = "canary"));
}

fn compiler(available: u64, input: u64) -> Result<(zap::Config, u64)> {
    const MIB: u64 = 1 << 20;
    // Leave room for the worker, driver and generated image. Bound both
    // parallelism and the size of a batch on memory-constrained hosts.
    let free = available.saturating_sub(input).saturating_sub(192 * MIB);
    ensure!(free >= 16 * MIB, "not enough available memory to compile the cartridge ({} MiB available, {} MiB input)", available / MIB, input / MIB);
    // A cartridge cannot select diagnostic or speculative-access options.
    let mut cfg = zap::Config {
        target: zap::Target::host(),
        guard_pages: true,
        unguarded: false,
        debug: false,
        rom: false,
        ..Default::default()
    };
    // (Only a player built for development with the `canary` feature.)
    cfg.canary = canary(std::env::var_os("ZEUS_ZAP_CANARY").as_deref());
    cfg.working_bytes = cfg.working_bytes.min((free / 2).max(16 * MIB) as usize);
    cfg.threads = cfg.threads.min(cfg.working_bytes / (16 << 20)).max(1);
    Ok((cfg, free))
}

#[test]
fn compiler_scales_to_available_memory() {
    assert!(compiler(210 << 20, 8 << 20).is_err());
    let (small, room) = compiler(224 << 20, 8 << 20).unwrap();
    assert_eq!(room, 24 << 20);
    assert_eq!((small.threads, small.working_bytes), (1, 16 << 20));
    assert_eq!(compiler(1 << 30, 0).unwrap().0.working_bytes, 192 << 20);
}

/// Compile the cartridge, build everything it declared, and play it until
/// the broker or the game says stop. `frames` and `pictures` are the frame
/// pipe (one `Frame` in, one `Output` back); `tx` and `rx` carry save files.
///
/// # Safety
/// If sharing is enabled, the broker and handle receiver must supply
/// fresh exports for the exact image description requested by the GPU.
pub unsafe fn play(
    game: Game,
    mut frames: impl Read,
    mut pictures: impl Write,
    mut tx: impl Write + Send + 'static,
    rx: impl Read + Send + 'static,
    launch: Launch,
    devices: (File, File),
    receive_handles: impl Fn(&ipc::Grant) -> std::io::Result<[zeus_gpu::share::Owned; zeus_gpu::share::SLOTS]> + Send + 'static,
) -> Result<()> {
    // How far along each stage made here is, for the console's loading
    // screen. The console knows how long each took before and weighs them.
    // It is told on the pipe of the save files, and is not answered.
    let shaders = game.manifest.shaders.len() as f64;
    let mut told = [0; ipc::stage::COUNT];
    let mut progress = |stage: usize, part: f64| {
        let permille = (1000. * part.clamp(0., 1.)) as u16;
        // A hundred steps of a stage are as fine as a bar is drawn.
        if permille == 1000 && told[stage] < 1000 || permille >= told[stage] + 10 {
            told[stage] = permille;
            let _ = ipc::write(&mut tx, &ipc::Request::Progress { stage: stage as u8, permille });
        }
    };
    // Everything that compiles does so here, before the first frame.
    let program = game.file(&game.manifest.entry)?;
    let mut stage = Instant::now();
    let mut lap = || {
        let us = stage.elapsed().as_micros() as u64;
        stage = Instant::now();
        us
    };
    let (mut config, room) = compiler(launch.available_bytes.min(launch.memory_bytes), program.len() as u64)?;
    #[cfg(all(target_os = "macos", feature = "canary"))]
    { config.canary = launch.canary; }
    let pins = if game.manifest.turbo {
        config.sparse = true;
        config.interruptible = true;
        cores::game(launch.ranks as usize)?
    } else { Vec::new() };
    let engine = zap::Engine::for_cartridge(config)?;
    let mut fits = true;
    let compiled = engine.compile_with_progress(&program, |s| {
        progress(ipc::stage::COMPILE, s.functions as f64 / s.total_functions.max(1) as f64);
        fits = s.code_bytes <= room;
        fits
    });
    ensure!(fits, "not enough available memory for compiled code");
    let module = compiled?;
    drop(engine);
    drop(program);
    progress(ipc::stage::COMPILE, 1.);
    let compile_us = lap();
    let budget = zap::Budget::new(launch.memory_bytes / 65536);
    let video = zeus_video::Engine::new(Ram(budget.clone()));
    #[cfg(target_os = "linux")]
    let video = {
        let mut video = video;
        if game.manifest.turbo {
            video.on_worker_start(cores::game_affinity());
        }
        video
    };
    let mut gpu = zeus_gpu::Engine::new(launch.software_gpu).map_err(|e| anyhow::anyhow!("WebGPU: {e}"))?;
    gpu.share_budget(Ram(budget.clone()));
    // A cart may hold exactly 80% of the adapter's video memory.
    if let Some(total) = gpu.vram_total() {
        gpu.set_vram_budget(total / 5 * 4);
    }
    progress(ipc::stage::DEVICE, 1.);
    let device_us = lap();
    for (i, name) in game.manifest.shaders.iter().enumerate() {
        gpu.prepare_shader(&game.file(name)?).map_err(anyhow::Error::msg)
            .with_context(|| format!("invalid SPIR-V shader {name}"))?;
        progress(ipc::stage::SHADERS, (i + 1) as f64 / shaders);
    }
    progress(ipc::stage::SHADERS, 1.);
    let shaders_us = lap();
    if let Some(name) = &game.manifest.pipelines {
        gpu.prepare_pipelines(&game.file(name)?, |i, of| progress(ipc::stage::PIPELINES, i as f64 / of as f64));
    }
    progress(ipc::stage::PIPELINES, 1.);
    let driver = gpu.driver();

    let pipelines_us = lap();
    let broker: Broker = Arc::new(Mutex::new((Box::new(tx), Box::new(rx))));
    if let Some(uuid) = launch.share {
        let channel = broker.clone();
        let allocate: zeus_gpu::share::Allocate = Box::new(move |width, height, mutable| {
            let mut pipes = channel.lock().map_err(|_| "broker disconnected")?;
            let request = ipc::Request::Surface(ipc::Surface { width, height, mutable });
            ipc::write(&mut pipes.0, &request).map_err(|e| e.to_string())?;
            let ipc::Reply::Surface(grant) = ipc::read(&mut pipes.1, 128).map_err(|e| e.to_string())? else {
                return Err("console declined image sharing".into());
            };
            let handles = receive_handles(&grant).map_err(|e| e.to_string())?;
            Ok(zeus_gpu::share::Grant {
                generation: grant.generation, memory_type: grant.memory_type, bytes: grant.bytes, handles
            })
        });
        // SAFETY: the trusted console allocates, clears and releases all four
        // images before answering the request on this serialized broker pipe.
        unsafe { gpu.share_screen(uuid, allocate) };
    }
    let mut linker = link(&module)?;
    let team = if game.manifest.turbo {
        let bus = turbo::Bus::within(pins.len(), game.memory.initial, budget.clone())
            .map_err(anyhow::Error::msg)?;
        let team = ranks::Team::new(bus);
        linker.cancellation(team.cancel.clone());
        Some(team)
    } else { None };
    if team.is_none() && game.memory.imported {
        let ty = module.memory_type().context("missing memory import")?;
        linker.memory(SharedMemory::within_budget(ty, launch.memory_bytes, Some(budget.clone()))?);
    } else if team.is_none() {
        linker.limit_defined_memory(launch.memory_bytes, budget.clone());
    }
    let max_width = gpu.max_picture_width();
    let input = input::Feed::new(pins.len().max(1));
    input.state.lock().unwrap().width = launch.width.min(max_width);
    let shared = Arc::new(Shared {
        game,
        max_width,
        preview: AtomicBool::new(launch.preview),
        launch,
        start: Instant::now(),
        broker,
        input,
        team,
        #[cfg(target_os = "linux")]
        restore_affinity: Box::new(cores::game_affinity()),
        effects: Default::default(),
        pointer_lock: Default::default(),
        keyboard: Default::default(),
        sensors: (0..pins.len().max(1)).map(|_| Default::default()).collect(),
        running: (0..pins.len().max(1)).map(|_| Default::default()).collect(),
        fetched: Default::default(),
        loading: Default::default(),
        jobs: jobs::Jobs::new(budget)?,
        stream_id: std::sync::atomic::AtomicU32::new(1),
        compression: gpu.compression(),
        streams: Default::default(),
        done: Default::default(),
        fault: Default::default(),
        gpu: Mutex::new(gpu),
        video,
        // Start the Web Audio decoder here, on the unrestricted game thread.
        // In particular, a thread spawned from a Linux rank would inherit its pin.
        audio: zeus_audio::Engine::new().map_err(|e| anyhow::anyhow!("Web Audio: {e}"))?,
        program: OnceLock::new(),
        threads: Default::default(),
        live: Default::default(),
    });
    let _ = shared.program.set((module.clone(), linker));
    let linker = &shared.program.get().unwrap().1;
    input::Feed::start(&shared, devices.0, devices.1)?;

    let ended = |r: Result<()>| match r {
        Err(e) if e.is::<Closed>() => Ok(()),
        r => r,
    };
    // A regular cart can wait for input in main or a constructor. Start
    // its clock first. Old cartridges retain the original startup timing.
    let early = shared.team.is_none() && module.imports().any(|(ns, name, _)| (ns, name) == ("web", "input_tick"));
    let ranks = pins.len().max(1);
    let mut ready = || -> Result<()> {
        let startup = ipc::Startup {
            ranks, ram_budget_bytes: shared.launch.memory_bytes,
            compile_us, device_us, shaders_us, pipelines_us, init_us: lap(),
        };
        Output { ready: Some(startup), ..Default::default() }.send(&mut pictures)
    };
    let mut cpu = if shared.team.is_some() {
        ranks::Team::launch(&shared, pins)?;
        None
    } else {
        let mut cpu = linker.instantiate(&module, Cpu::new(&shared, 0))?;
        // Before its constructors run: the console sends no input until then.
        if early { ready()? }
        ended(startup(&mut cpu, &module))?;
        ended(run(&mut cpu, &module, "main"))?;
        if module.export_type("__web_frame").is_none() { shared.finish() }
        Some(cpu)
    };
    if let Some(fault) = shared.fault.lock().unwrap().take() {
        bail!(fault)
    }
    if !early { ready()? }
    let mut driver = Some(driver);
    let record = shared.launch.record_pipelines;
    let (mut recorded, mut errors, mut elapsed) = (None, 0u64, 0.);
    loop {
        let mut frame: Frame = ipc::read(&mut frames, 1 << 20)?;
        frame.width = frame.width.min(shared.max_width);
        if frame.quit {
            shared.jobs.close();
        }
        for &(id, ref result) in &frame.device_results {
            shared.jobs.acknowledge(id, result.clone());
        }
        shared.input.before(&frame, &shared.sensors);
        let tick = Instant::now();
        if !frame.quit && !frame.pump {
            elapsed = frame.elapsed
        }
        if frame.pump {
            if let Some(cpu) = cpu.as_mut()
                && module.export_type("__web_pump").is_some()
                && !shared.done.load(Acquire)
            {
                ended(cpu.call::<_, i32>("__web_pump", ()).map(|_| ()))?;
            }
            std::thread::yield_now();
        } else if let Some(team) = &shared.team {
            team.dispatch(&shared, elapsed, frame.quit);
        } else if let Some(cpu) = cpu.as_mut()
            && module.export_type("__web_frame").is_some()
            && (frame.quit || !shared.done.load(Acquire))
        {
            let result = ended(cpu.call::<_, ()>("__web_frame", elapsed));
            if frame.quit { result.context("closing the game")? } else { result? }
        }
        if frame.quit {
            if let Some(cpu) = cpu.as_mut() {
                ended(shutdown(cpu, &module))?;
            }
            while shared.jobs.writing() {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
            ensure!(!shared.jobs.save_failed.load(Acquire), "saving the game on exit failed");
            if let Some(fault) = shared.fault.lock().unwrap().take() {
                bail!(fault)
            }
            break;
        }
        let render_us = tick.elapsed().as_micros() as u64;
        let mut gpu = shared.gpu.lock().unwrap();
        let image = gpu.picture(frame.released).map_err(anyhow::Error::msg)?.unwrap_or_default();
        let pending_pictures = gpu.pending_pictures() as u32;
        let blocked = gpu.surface_blocked();
        let done = shared.done.load(Acquire);
        // What the game did wrong goes to the log: the first few in full.
        for error in gpu.uncaptured().into_iter().chain(shared.audio.refusals()) {
            errors += 1;
            match errors {
                ..=32 => eprintln!("{error}"),
                33 => eprintln!("(further errors are counted, not logged)"),
                _ => {}
            }
        }
        if done && let Some(fault) = shared.fault.lock().unwrap().take() {
            bail!(fault)
        }
        // After preload only successful late creations change the recipe list.
        let generation = gpu.undeclared_pipelines();
        let pipelines = if record && recorded != Some(generation) {
            recorded = Some(generation);
            gpu.pipeline_list()
        } else {
            Vec::new()
        };
        drop(gpu);
        let (pointer_lock, lock_id) = {
            let mut state = shared.pointer_lock.lock().unwrap();
            (state.0, std::mem::take(&mut state.1))
        };
        Output {
            ready: None,
            pipelines,
            driver: driver.take(),
            undeclared_pipelines: generation,
            errors,
            pointer_lock,
            lock_id,
            keyboard: match shared.keyboard.load(Relaxed) {
                n if n & 1 != 0 => n,
                _ => 0,
            },
            sensors: shared.wanted_sensors(),
            scaling: image.scaling,
            width: image.width,
            height: image.height,
            render_us,
            readback_us: image.readback_us,
            rgba: image.rgba,
            picture_sequence: image.sequence,
            pending_pictures,
            blocked,
            picture: image.index.map(|slot| ipc::Picture { slot, generation: image.generation }),
            audio: if shared.launch.live { Vec::new() } else { shared.audio.take_audio() },
            effects: std::mem::take(&mut shared.effects.lock().unwrap()),
            done,
        }
        .send(&mut pictures)?;
        // Even after reporting done, wait for the broker's quit frame.
        // Its two-second grace period covers the pagehide handler.
    }
    // Other CPUs may be inside the program still: the process ends with us.
    Ok(())
}

#[cfg(test)]
#[test]
fn the_packer_takes_the_features_the_compiler_does() {
    assert_eq!(zeus_cart::features(), zap::features());
}

#[cfg(test)]
#[test]
fn the_packer_knows_every_import_and_no_other() {
    // The table itself is a `match`: its arms are read from the source.
    let arms: Vec<(&str, &str)> = include_str!("web.rs")
        .lines()
        .filter_map(|l| l.trim_start().strip_prefix("(\"")?.split_once("\") =>")?.0.split_once("\", \""))
        .filter(|(ns, _)| *ns != "wasi_snapshot_preview1")
        .collect();
    assert!(arms.len() > 20 && web::import("wasi_snapshot_preview1", "anything").is_none());
    assert!(web::import("wasi_snapshot_preview1", "sock_recv").is_none());
    assert!(web::import("wasi_snapshot_preview1", "fd_unknown").is_none());
    assert!(web::import("wasi_snapshot_preview1", "path_open").is_some());
    assert_eq!(arms, zeus_cart::IMPORTS);
    for (ns, name) in zeus_cart::IMPORTS {
        assert!(web::import(ns, name).is_some(), "{ns}.{name}");
    }
}

#[test]
fn linker_checks_the_abi_independently_of_packaging() -> Result<()> {
    let engine = zap::Engine::for_cartridge(Default::default())?;
    for (ns, name, ty) in [
        ("web", "log", "(param i64 i32)"),
        ("wasi_snapshot_preview1", "fd_unknown", "(result i32)"),
        ("wasi_snapshot_preview1", "random_get", "(param i32) (result i32)"),
        ("other", "now", "(result f64)"),
    ] {
        let wasm = wat::parse_str(format!(r#"(module (import "{ns}" "{name}" (func {ty})))"#))?;
        assert!(link(&engine.compile(&wasm)?).is_err());
    }
    Ok(())
}
