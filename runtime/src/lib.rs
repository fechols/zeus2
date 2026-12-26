//! The cartridge's side of the console: one sandboxed process that runs the
//! cart's WebAssembly on Zap and gives it WebGPU, Web Audio, input and files.
//! It owns no window, device or path: frames, samples and save requests go
//! to the broker over the pipes it was started with.
mod compression;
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
        atomic::{AtomicBool, AtomicI32, Ordering::*},
    },
    time::Instant,
};
use zap::{Caller, Instance, Linker, Module, SharedMemory, Value};
use zeus_cart::Cart;

pub type Game = Arc<Cart<memmap2::Mmap>>;
pub fn open(file: &File) -> Result<Game> {
    // SAFETY: the broker passes a read-only, unlinked snapshot and retains no writer.
    let cart = Cart::open(unsafe { memmap2::Mmap::map(file)? })?;
    cart.verify()?;
    Ok(Arc::new(cart))
}

/// What the broker last said of the player's devices.
#[derive(Default)]
struct Input {
    gamepads: Vec<u8>,
    sensors: Vec<u8>,
    events: VecDeque<u8>,
    hidden: bool,
}

/// What every CPU of the cartridge shares.
pub(crate) struct Shared {
    game: Game,
    launch: Launch,
    start: Instant,
    broker: Mutex<(Box<dyn Write + Send>, Box<dyn Read + Send>)>,
    input: Mutex<Input>,
    effects: Mutex<Vec<Effect>>,
    pointer_lock: AtomicBool,
    /// The on-screen keyboard is asked for: odd, and new with each asking.
    keyboard: std::sync::atomic::AtomicU32,
    /// The sensors started: a bit for each `SensorType`.
    sensors: std::sync::atomic::AtomicU8,
    /// The last texture a fetch had transcoded, by its URL.
    fetched: Mutex<(String, Vec<u8>)>,
    /// The compressed formats the GPU reads (`zeus_gpu::Engine::compression`).
    compression: u32,
    /// The open `CompressionStream`s and `DecompressionStream`s, by number less one.
    streams: Mutex<Vec<Option<Arc<Mutex<compression::Stream>>>>>,
    done: AtomicBool,
    /// Why the game ended, if not by its own orderly choice.
    fault: Mutex<Option<String>>,
    gpu: Mutex<zeus_gpu::Engine>,
    audio: zeus_audio::Engine,
    program: OnceLock<(Module, Linker<Cpu>)>,
    threads: AtomicI32,
    /// Those of them that have not ended.
    live: AtomicI32,
}
pub(crate) type Cpu = Arc<Shared>;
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
            bail!("{name} returned {status}")
        }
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
    /// Another CPU: `wasi_thread_start` in an instance of its own on the
    /// same memory. Answers the thread's number, or a negative errno.
    pub(crate) fn spawn(self: &Arc<Self>, memory: &SharedMemory, arg: u64) -> i32 {
        const EAGAIN: i32 = 6;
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
                let (module, linker) = shared.program.get().unwrap();
                let shared = &shared;
                let _ended = Ended(shared);
                let result = linker
                    .instantiate_with_memory(module, shared.clone(), None, None, Some(&memory))
                    .and_then(|mut i| i.call::<_, ()>("wasi_thread_start", (tid, arg as u32)));
                if let Err(e) = result
                    && !e.is::<Closed>()
                {
                    shared.fault.lock().unwrap().get_or_insert(format!("cpu {tid}: {e:#}"));
                    shared.done.store(true, Release);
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

/// Compile the cartridge, build everything it declared, and play it until
/// the broker or the game says stop. `frames` and `pictures` are the frame
/// pipe (one `Frame` in, one `Output` back); `tx` and `rx` carry save files.
pub fn play(
    game: Game,
    mut frames: impl Read,
    mut pictures: impl Write,
    mut tx: impl Write + Send + 'static,
    rx: impl Read + Send + 'static,
    launch: Launch,
) -> Result<()> {
    // How far along this is, for the console's loading screen: the three
    // things made here, each by what it is expected to take. It is told
    // on the pipe of the save files, and is not answered.
    let shaders = game.manifest.shaders.len() as f64;
    let weights = [game.file(&game.manifest.entry)?.len() as f64 / 50e3, shaders * 2., game.manifest.pipelines.as_ref().map_or(0., |name| game.file(name).map_or(0., |list| list.len() as f64 / 20.))];
    let mut told = 0;
    let mut progress = |stage: usize, part: f64| {
        let done = weights[..stage].iter().sum::<f64>() + weights[stage] * part.clamp(0., 1.);
        let percent = (100. * done / weights.iter().sum::<f64>().max(1e-9)) as u8;
        if percent > told {
            told = percent;
            let _ = ipc::write(&mut tx, &ipc::Request { op: "progress".into(), path: String::new(), bytes: vec![percent] });
        }
    };
    // Everything that compiles does so here, before the first frame.
    let program = game.file(&game.manifest.entry)?;
    let engine = zap::Engine::new(Default::default())?;
    let module = engine.compile_with_progress(program, |s| {
        progress(0, s.functions as f64 / s.total_functions.max(1) as f64);
        true
    })?;
    let mut gpu = zeus_gpu::Engine::new().map_err(|e| anyhow::anyhow!("WebGPU: {e}"))?;
    // A cart may hold exactly 80% of the adapter's video memory.
    if let Some(total) = gpu.vram_total() {
        gpu.set_vram_budget(total / 5 * 4);
        if let Some(uuid) = launch.share {
            gpu.share_screen(uuid);
        }
    }
    let shaders: Vec<Vec<u8>> = game
        .manifest
        .shaders
        .iter()
        .map(|name| Ok(game.file(name)?.to_vec()))
        .collect::<Result<_>>()?;
    for problem in gpu.prepare_shaders(&shaders, |i| progress(1, i as f64 / shaders.len() as f64)) {
        eprintln!("shader: {problem}");
    }
    if let Some(name) = &game.manifest.pipelines {
        gpu.prepare_pipelines(game.file(name)?, |i, of| progress(2, i as f64 / of as f64));
    }
    progress(2, 1.);
    let driver = gpu.driver();

    let memory = module
        .memory_type()
        .map(|t| SharedMemory::within(t, launch.memory_bytes))
        .transpose()?;
    let mut linker = link(&module)?;
    if let Some(m) = &memory {
        linker.memory(m.clone());
    }
    let shared = Arc::new(Shared {
        game,
        launch,
        start: Instant::now(),
        broker: Mutex::new((Box::new(tx), Box::new(rx))),
        input: Default::default(),
        effects: Default::default(),
        pointer_lock: Default::default(),
        keyboard: Default::default(),
        sensors: Default::default(),
        fetched: Default::default(),
        compression: gpu.compression(),
        streams: Default::default(),
        done: Default::default(),
        fault: Default::default(),
        gpu: Mutex::new(gpu),
        audio: zeus_audio::Engine::new().map_err(|e| anyhow::anyhow!("Web Audio: {e}"))?,
        program: OnceLock::new(),
        threads: Default::default(),
        live: Default::default(),
    });
    let _ = shared.program.set((module.clone(), linker));
    let linker = &shared.program.get().unwrap().1;
    let mut cpu = linker.instantiate(&module, shared.clone())?;

    let ended = |r: Result<()>| match r {
        Err(e) if e.is::<Closed>() => Ok(()),
        r => r,
    };
    ended(run(&mut cpu, &module, "_initialize").and_then(|()| run(&mut cpu, &module, "main")))?;
    let mut driver = Some(driver);
    let record = shared.launch.record_pipelines;
    let (mut recorded, mut errors, mut elapsed) = (0, 0u64, 0.);
    loop {
        let frame: Frame = ipc::read(&mut frames, 1 << 20)?;
        {
            // Being paused and being closed are events of the game's too.
            let mut input = shared.input.lock().unwrap();
            let event = |ty: u32| {
                let mut record = [0; ipc::EVENT_BYTES];
                record[..4].copy_from_slice(&ty.to_le_bytes());
                record
            };
            if (frame.hidden || frame.quit) != input.hidden {
                input.events.extend(event(ipc::VISIBILITYCHANGE))
            }
            if frame.quit {
                input.events.extend(event(ipc::PAGEHIDE))
            }
            input.hidden = frame.hidden || frame.quit;
            if !frame.quit {
                input.gamepads = frame.gamepads;
                input.events.extend(frame.events);
            }
        }
        if frame.quit {
            // One more turn, to save in: the broker waits `QUIT_GRACE_MS` for it.
            if !shared.done.load(Acquire) {
                let _ = cpu.call::<_, ()>("__web_frame", elapsed);
            }
            break;
        }
        elapsed = frame.elapsed;
        shared.input.lock().unwrap().sensors = frame.sensors;
        let tick = Instant::now();
        if !shared.done.load(Acquire) {
            ended(cpu.call::<_, ()>("__web_frame", frame.elapsed))?;
        }
        let render_us = tick.elapsed().as_micros() as u64;
        let mut gpu = shared.gpu.lock().unwrap();
        let opened = gpu.take_pictures().into_iter().map(|p| ipc::Picture { width: p.width, height: p.height, mutable: p.mutable, bytes: p.bytes, handle: p.handle }).collect();
        let picture = gpu.take_shared();
        let (width, height, rgba) = gpu.take_frame().unwrap_or_default();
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
        let mut pipelines = if record { gpu.pipeline_list() } else { vec![] };
        if pipelines.len() == recorded {
            pipelines.clear()
        } else {
            recorded = pipelines.len()
        }
        Output {
            pipelines,
            driver: driver.take(),
            undeclared_pipelines: gpu.undeclared_pipelines(),
            errors,
            pointer_lock: shared.pointer_lock.load(Relaxed),
            keyboard: shared.keyboard.load(Relaxed),
            sensors: shared.sensors.load(Relaxed),
            width,
            height,
            render_us,
            readback_us: tick.elapsed().as_micros() as u64 - render_us,
            rgba,
            pictures: opened,
            picture,
            audio: shared.audio.take_audio(),
            effects: std::mem::take(&mut shared.effects.lock().unwrap()),
            done,
        }
        .send(&mut pictures)?;
        if done {
            break;
        }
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
    assert!(arms.len() > 20 && web::import("wasi_snapshot_preview1", "anything").is_some());
    assert!(web::import("wasi_snapshot_preview1", "sock_recv").is_none());
    assert_eq!(arms, zeus_cart::IMPORTS);
    for (ns, name) in zeus_cart::IMPORTS {
        assert!(web::import(ns, name).is_some(), "{ns}.{name}");
    }
}
