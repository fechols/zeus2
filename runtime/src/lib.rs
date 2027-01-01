//! The cartridge's side of the console: one sandboxed process that runs the
//! cart on sandboxed V8 and gives it WebGPU, Web Audio, input and files.
//! It owns no window, device or path: frames, samples and save requests go
//! to the broker over the pipes it was started with.
mod compression;
mod physics;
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
mod backing;
mod budget;
mod engine;
pub mod dev;
mod debug;
use backing::SharedMemory;
use budget::Budget;
use engine::{Module,Instance,Arg};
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
    tools: dev::Tools,
    debug: Option<debug::Debug>,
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
    physics: physics::Device,
    program: OnceLock<Module>,
    budget: Arc<Budget>,
    cancel: engine::Cancellation,
    threads: AtomicI32,
    /// Those of them that have not ended.
    live: AtomicI32,
}
pub(crate) struct Cpu {
    id: usize,
    shared: Arc<Shared>,
    rank: usize,
    helper: bool,
    /// A successful AudioWorklet creation permits its SDK pthread.
    worklet: u64,
    media_started: bool,
    physics_owner: usize,
    physics_scratch: Option<u64>,
    barrier: Option<u64>,
}
impl Cpu {
    fn new(shared: &Arc<Shared>, rank: usize) -> Self {
        Self { id: rank, shared: shared.clone(), rank, helper: false, worklet: 0, physics_owner: rank, physics_scratch: None, media_started: false, barrier: None }
    }
}
impl std::ops::Deref for Cpu {
    type Target = Arc<Shared>;
    fn deref(&self) -> &Self::Target { &self.shared }
}
pub(crate) struct Call<'a> {
    data:&'a mut Cpu,
    memory:&'a SharedMemory,
}

/// The game asked to end (`close()`, `exit()`): not an error.
#[derive(Debug)]
struct Closed;
impl std::fmt::Display for Closed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("closed")
    }
}
impl std::error::Error for Closed {}

fn run(cpu:&mut Instance, name:&str) -> Result<()> {
    if cpu.has(name) {
        let status=cpu.call(name,&[])?;
        if status!=0 {
            cpu.shared().report_exit(status as u32);
            bail!("{name} returned {status}");
        }
    }
    Ok(())
}

fn startup(cpu: &mut Instance) -> Result<()> {
    run(cpu, "_initialize")?;
    if cpu.has("__web_start") {
        let mut state = cpu.call("__web_start", &[])?;
        while state > 0 {
            if cpu.shared().done.load(Acquire) {
                return Err(Closed.into());
            }
            std::thread::sleep(std::time::Duration::from_micros(250));
            state = cpu.call("__web_pump", &[])?;
        }
        ensure!(state == 0, "game startup failed");
    }
    cpu.shared().running[cpu.rank].store(true, Release);
    Ok(())
}

// No animation time or input ticks elapse during the final completion turns.
fn shutdown(cpu: &mut Instance) -> Result<()> {
    if !cpu.has("__web_pending") {
        return Ok(());
    }
    let until = Instant::now() + std::time::Duration::from_millis(ipc::QUIT_GRACE_MS - 300);
    while cpu.call("__web_pending", &[])? != 0 {
        if Instant::now() >= until {
            break;
        }
        cpu.call("__web_pump", &[])?;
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
        self.physics.stop();
        self.input.close();
        if let Some(t) = &self.team { t.wake() }
    }
    fn fail(&self, reason: String) {
        self.fault.lock().unwrap().get_or_insert(reason);
        self.finish();
        self.cancel.cancel();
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
                let _ended = Ended(&shared);
                let cpu=Cpu { helper:true, worklet, ..Cpu::new(&shared,rank) };
                let ptr = if memory.wide() {Arg::I64(arg)} else {Arg::I32(arg as i32)};
                let result = Instance::new(cpu).and_then(|mut i|
                    i.call("wasi_thread_start",&[Arg::I32(tid),ptr]).map(|_|()));
                if worklet == physics::HOOK {
                    shared.physics.close_hook(rank, 0);
                } else if let Err(e) = result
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

struct Ram(Arc<Budget>);
impl zeus_video::Budget for Ram {
    fn take(&self, pages: u64) -> bool { self.0.take(pages) }
    fn give(&self, pages: u64) { self.0.give(pages) }
}
impl zeus_gpu::SharedBudget for Ram {
    fn take(&self, pages: u64) -> bool { self.0.take(pages) }
    fn give(&self, pages: u64) { self.0.give(pages) }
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
    developer: Option<(File, File)>,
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
    // Set up the engine, reserve rank memory and compile any Wasm entry.
    let program = game.file(&game.manifest.entry)?;
    let mut stage = Instant::now();
    let mut lap = || {
        let us = stage.elapsed().as_micros() as u64;
        stage = Instant::now();
        us
    };
    ensure!(launch.available_bytes.min(launch.memory_bytes) >= (192<<20) + program.len() as u64*2,
        "not enough available memory to prepare the cartridge");
    let pins = if game.manifest.turbo {cores::game(launch.ranks as usize)?} else {Vec::new()};
    let budget = Budget::new(launch.memory_bytes/65536);
    let (mut tools, debug) = dev::Tools::new(developer, &program, game.manifest.kind)?;
    let module = Module::compile(&game, &program, pins.len().max(1), budget.clone(), debug.is_some(), tools.locations())?;
    drop(program);
    progress(ipc::stage::COMPILE, 1.);
    let compile_us = lap();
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
    if tools.frame_log() {
        gpu.enable_timestamps();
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
    let team = if game.manifest.turbo {
        let bus=turbo::Bus::with_memories(module.memories()).map_err(anyhow::Error::msg)?;
        Some(ranks::Team::new(bus))
    } else { None };
    let early = team.is_none() && module.early;
    let max_width = gpu.max_picture_width();
    let input = input::Feed::new(pins.len().max(1));
    input.state.lock().unwrap().width = launch.width.min(max_width);
    let shared = Arc::new(Shared {
        tools, debug,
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
        jobs: jobs::Jobs::new(budget.clone())?,
        physics: physics::Device::new(budget.clone()),
        budget, cancel:Default::default(),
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
    let _ = shared.program.set(module);
    shared.tools.start(&shared)?;
    input::Feed::start(&shared, devices.0, devices.1)?;

    let ended = |r: Result<()>| match r {
        Err(e) if e.is::<Closed>() => Ok(()),
        r => r,
    };
    // A regular cart can wait for input in main or a constructor. Start
    // its clock first. Old cartridges retain the original startup timing.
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
        let mut cpu = Instance::new(Cpu::new(&shared,0))?;
        // Before its constructors run: the console sends no input until then.
        if early { ready()? }
        ended(startup(&mut cpu))?;
        ended(run(&mut cpu, "main"))?;
        if !cpu.has("__web_frame") { shared.finish() }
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
            shared.physics.stop();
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
                && cpu.has("__web_pump")
                && !shared.done.load(Acquire)
            {
                ended(cpu.call("__web_pump", &[]).map(|_| ()))?;
            }
            std::thread::yield_now();
        } else if let Some(team) = &shared.team {
            team.dispatch(&shared, elapsed, frame.quit);
        } else if let Some(cpu) = cpu.as_mut()
            && cpu.has("__web_frame")
            && (frame.quit || !shared.done.load(Acquire))
        {
            let result = ended(cpu.call("__web_frame",&[Arg::F64(elapsed)]).map(|_|()));
            if frame.quit { result.context("closing the game")? } else { result? }
        }
        if frame.quit {
            if let Some(cpu) = cpu.as_mut() {
                ended(shutdown(cpu))?;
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
        let gpu_us = gpu.submission_time();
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
            render_us, gpu_us,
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
    shared.tools.finish();
    // Other CPUs may be inside the program still: the process ends with us.
    Ok(())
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
    for (ns, name, ty) in [
        ("web", "log", "(param i64 i32)"),
        ("wasi_snapshot_preview1", "fd_unknown", "(result i32)"),
        ("wasi_snapshot_preview1", "random_get", "(param i32) (result i32)"),
        ("other", "now", "(result f64)"),
    ] {
        let wasm = wat::parse_str(format!(r#"(module (import "{ns}" "{name}" (func {ty})))"#))?;
        assert!(engine::bindings(&wasm,false).is_err());
    }
    Ok(())
}
