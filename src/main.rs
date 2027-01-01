//! Zeus 2 runs wasm32, wasm64 and JavaScript in an isolated V8 worker.
//! A cartridge uses the console devices and predeclared SPIR-V shaders.
mod cpu;
mod display;
mod input;
mod library;
#[cfg(target_os = "macos")]
mod macos;
mod developer;
mod replay;
mod sandbox;
mod saves;
mod storage;
mod shell;
mod vulkan;
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use zeus_runtime::ipc::{Frame, INPUT_HZ, InputTick};

const USAGE: &str = "usage: zeus2 [game.zcart] [--games DIR]... [--data DIR] [--software-gpu] [--display-size WIDTHxHEIGHT]
       zeus2 game.zcart [--inspect [PORT] | --inspect-brk [PORT] | --dap [PORT] [--dap-wait] | --gdb [PORT] [--gdb-wait]]
           [--record FILE.zinput [--record-saves] | --replay FILE.zinput [--replay-allow-update]]
           [--debug-module FILE] [--profile] [--profile-out FILE] [--frame-log FILE]
       zeus2 --version | --help | --license
       zeus2 <game.zcart> [--watch] [--fullscreen] [--copy] [--seconds N] [--report FILE.json]
       zeus2 <game.zcart> --fullscreen-1080p --seconds N [--report FILE.json]  (macOS benchmark)
       zeus2 <game.zcart> [--watch | --headless] --data DIR --dev-saves
       zeus2 <game.zcart> --headless [--frames N [--fixed-step MS] | --seconds N] [--timeout SECONDS] [--ranks N]
               [--screenshot FILE.png] [--report FILE.json] [--record-pipelines FILE]
               [--input FRAME:BUTTON+BUTTON,...]   as 60:a,90:,120:right+a";

#[derive(Default)]
struct Options {
    tools: developer::Options,
    cart: Option<PathBuf>,
    headless: bool,
    display_size: Option<(u32, u32)>,
    frames: u32,
    timeout: Option<u64>,
    ranks: Option<u8>,
    fullscreen: bool,
    benchmark_1080p: bool,
    copy: bool,
    seconds: Option<f64>,
    fixed_step: Option<f64>,
    dev_saves: bool,
    screenshot: Option<PathBuf>,
    report: Option<PathBuf>,
    data: Option<PathBuf>,
    record_pipelines: Option<PathBuf>,
    test_input: bool,
    watch: bool,
    input: Option<String>,
    games: Vec<PathBuf>,
    shell_script: Option<String>,
    software_gpu: bool,
}
fn options() -> Result<Options> {
    let mut o = Options {
        frames: 60,
        ..Default::default()
    };
    let mut capture = replay::Options::default();
    let mut limited = false;
    let mut wait = None;
    let mut args = std::env::args_os().skip(1).peekable();
    while let Some(arg) = args.next() {
        let mut value = || args.next().context(USAGE);
        match arg.to_str() {
            Some("--help" | "-h") => {
                println!("{USAGE}");
                std::process::exit(0)
            }
            Some("--license") => {
                print!("{}", include_str!("../PLAYER-LICENSE.txt"));
                std::process::exit(0)
            }
            Some("--version" | "-V") => {
                println!("zeus2 {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0)
            }
            Some(flag @ ("--inspect" | "--inspect-brk" | "--dap" | "--gdb")) => {
                use zeus_runtime::dev::Protocol;
                let config = &mut o.tools.config;
                ensure!(config.protocol == Protocol::None, "select one debugger");
                let (protocol, port) = match flag {
                    "--dap" => (Protocol::Dap, 4711),
                    "--gdb" => (Protocol::Gdb, 2159),
                    _ => (Protocol::Inspector, 9229),
                };
                config.protocol = protocol;
                config.port = if args
                    .peek()
                    .is_some_and(|v| v.to_string_lossy().bytes().all(|b| b.is_ascii_digit()))
                {
                    args.next().unwrap().to_string_lossy().parse()?
                } else {
                    port
                };
                ensure!(config.port != 0, "invalid debug port");
                config.wait |= flag == "--inspect-brk";
            }
            Some(flag @ ("--gdb-wait" | "--dap-wait")) => {
                ensure!(wait.is_none(), "select one wait flag");
                wait = Some(if flag == "--gdb-wait" {
                    zeus_runtime::dev::Protocol::Gdb
                } else {
                    zeus_runtime::dev::Protocol::Dap
                });
                o.tools.config.wait = true;
            }
            Some("--debug-module") => o.tools.symbols = Some(value()?.into()),
            Some("--profile") => o.tools.config.profile = true,
            Some("--profile-out") => {
                o.tools.config.profile = true;
                o.tools.profile_out = Some(value()?.into());
            }
            Some("--frame-log") => {
                o.tools.config.frame_log = true;
                o.tools.frame_log = Some(value()?.into());
            }
            Some("--record") => capture.record = Some(value()?.into()),
            Some("--record-saves") => capture.saves = true,
            Some("--replay") => capture.replay = Some(value()?.into()),
            Some("--replay-allow-update") => capture.update = true,
            Some("--headless") => o.headless = true,
            Some("--display-size") => {
                let size = value()?;
                let (w, h) = size
                    .to_str()
                    .and_then(|s| s.split_once('x'))
                    .context("--display-size needs WIDTHxHEIGHT")?;
                o.display_size = Some((w.parse()?, h.parse()?));
            }
            Some("--test-input") => o.test_input = true,
            Some("--input") => o.input = Some(value()?.to_str().context(USAGE)?.into()),
            Some("--fullscreen") => o.fullscreen = true,
            #[cfg(target_os = "macos")]
            Some("--fullscreen-1080p") => {
                o.fullscreen = true;
                o.benchmark_1080p = true;
            }
            Some("--copy") => o.copy = true,
            Some("--software-gpu") => o.software_gpu = true,
            Some("--watch") => o.watch = true,
            Some("--dev-saves") => o.dev_saves = true,
            Some("--fixed-step") => o.fixed_step = Some(value()?.to_str().context(USAGE)?.parse()?),
            Some("--seconds") => o.seconds = Some(value()?.to_str().context(USAGE)?.parse()?),
            Some("--frames") => {
                limited = true;
                o.frames = value()?.to_str().context(USAGE)?.parse()?;
            }
            Some("--ranks") => o.ranks = Some(value()?.to_str().context(USAGE)?.parse()?),
            Some("--timeout") => o.timeout = Some(value()?.to_str().context(USAGE)?.parse()?),
            Some("--screenshot") => o.screenshot = Some(value()?.into()),
            Some("--report") => o.report = Some(value()?.into()),
            Some("--games") => o.games.push(value()?.into()),
            Some("--shell-script") => o.shell_script = Some(value()?.to_str().context(USAGE)?.into()),
            Some("--data") => o.data = Some(value()?.into()),
            Some("--record-pipelines") => o.record_pipelines = Some(value()?.into()),
            Some(flag) if flag.starts_with("--") => bail!(USAGE),
            _ => o.cart = Some(arg.into()),
        }
    }
    // (Also by the environment, for the scripts that run on a machine with no GPU.)
    o.software_gpu |= std::env::var_os("ZEUS_SOFTWARE_GPU").is_some_and(|v| v == "1");
    ensure!(
        o.ranks.is_none_or(|n| o.headless && (1..=64).contains(&n)),
        "--ranks requires --headless and 1 to 64"
    );
    ensure!(
        !o.benchmark_1080p || (o.cart.is_some() && !o.headless && o.seconds.is_some() && o.display_size.is_none()),
        "--fullscreen-1080p requires a cartridge and --seconds, without --headless or --display-size"
    );
    ensure!(o.frames > 0, "--frames must be positive");
    ensure!(
        o.display_size.is_none_or(|(w, h)| w > 0 && h > 0),
        "--display-size requires positive dimensions"
    );
    ensure!(
        o.seconds
            .is_none_or(|s| s > 0. && Duration::try_from_secs_f64(s).is_ok()),
        "--seconds must be positive and finite"
    );
    ensure!(
        !o.dev_saves || o.cart.is_some() && o.data.is_some(),
        "--dev-saves requires a cartridge and --data DIR"
    );
    if let Some(ms) = o.fixed_step {
        ensure!(
            o.headless && o.seconds.is_none(),
            "--fixed-step needs --headless and a frame count instead of --seconds"
        );
        ensure!(
            ms > 0. && (ms * f64::from(o.frames)).is_finite(),
            "--fixed-step must be positive and finite"
        );
    }
    // A log is opened before the cartridge and recording are read. Never
    // truncate an input or have two exporters writing to the same path.
    if o.tools.frame_log.is_some()
        || o.tools.profile_out.is_some()
        || capture.record.is_some()
        || capture.replay.is_some()
    {
        let normalized = |p: &PathBuf| -> Result<PathBuf> {
            let path = std::path::absolute(p)?;
            Ok(path.canonicalize().unwrap_or_else(|_| {
                if let (Some(dir), Some(name)) = (path.parent(), path.file_name())
                    && let Ok(parent) = dir.canonicalize()
                {
                    return parent.join(name);
                }
                path
            }))
        };
        let mut paths = Vec::new();
        let symbols = o.cart.as_deref().and_then(|p| o.tools.symbols_for(p));
        for input in [&o.cart, &symbols, &capture.replay].into_iter().flatten() {
            paths.push(normalized(input)?);
        }
        for output in [
            &o.tools.frame_log,
            &o.tools.profile_out,
            &capture.record,
            &o.report,
            &o.screenshot,
            &o.record_pipelines,
        ]
        .into_iter()
        .flatten()
        {
            let path = normalized(output)?;
            let conflict = paths.iter().any(|other| {
                *other == path || same_file::is_same_file(other, &path).unwrap_or(false)
            });
            ensure!(!conflict, "conflicting output path {}", output.display());
            paths.push(path);
        }
    }
    ensure!(
        !capture.update || capture.replay.is_some(),
        "--replay-allow-update requires --replay"
    );
    ensure!(
        !capture.saves || capture.record.is_some(),
        "--record-saves requires --record"
    );
    if capture.record.is_some() || capture.replay.is_some() {
        ensure!(
            o.cart.is_some() && !o.watch,
            "record or replay requires one directly launched cartridge without --watch"
        );
        if capture.replay.is_some() {
            ensure!(
                capture.record.is_none()
                    && o.input.is_none()
                    && !o.test_input
                    && o.fixed_step.is_none()
                    && o.ranks.is_none()
                    && o.display_size.is_none()
                    && !o.dev_saves,
                "replay supplies its own input, timing, display, ranks and saves"
            );
            if !limited {
                o.frames = u32::MAX;
            }
        }
        replay::configure(capture);
    }
    ensure!(
        wait.is_none_or(|p| p == o.tools.config.protocol),
        "use the wait flag of the selected debugger"
    );
    developer::configure(std::mem::take(&mut o.tools), o.cart.is_some())?;
    Ok(o)
}

/// Where the library and the saves are, unless `--data` says.
fn data_dir() -> Result<PathBuf> {
    #[cfg(target_os = "macos")]
    if macos::desktop() { return macos::data_dir() }
    #[cfg(target_os = "macos")]
    return Ok(PathBuf::from(std::env::var_os("HOME").context("no home directory")?)
        .join("Library/Application Support/Zeus 2"));
    #[cfg(not(target_os = "macos"))]
    let base = if cfg!(windows) { "APPDATA" } else { "XDG_DATA_HOME" };
    #[cfg(not(target_os = "macos"))]
    let root = match std::env::var_os(base) {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(std::env::var_os("HOME").context("no home directory")?).join(".local/share"),
    };
    #[cfg(not(target_os = "macos"))]
    Ok(root.join("Zeus 2"))
}

/// Whether this processor and its system have what the console is compiled
/// for: x86-64-v3's AVX2, FMA and BMI2, and the system's saving of the wide
/// registers. Asked of the processor itself: the compiler takes the answer
/// for granted.
#[cfg(target_arch = "x86_64")]
fn processor_is_v3() -> bool {
    use std::arch::x86_64::{__cpuid, __cpuid_count, _xgetbv};
    let basic = __cpuid(1);
    // OSXSAVE, AVX, FMA, MOVBE.
    const BASIC: u32 = 1 << 27 | 1 << 28 | 1 << 12 | 1 << 22;
    if __cpuid(0).eax < 7 || basic.ecx & BASIC != BASIC {
        return false;
    }
    // AVX2, BMI1, BMI2.
    const EXTENDED: u32 = 1 << 5 | 1 << 3 | 1 << 8;
    // SAFETY: the processor has XGETBV: OSXSAVE says so.
    let saved = unsafe { _xgetbv(0) };
    __cpuid_count(7, 0).ebx & EXTENDED == EXTENDED && saved & 6 == 6 && __cpuid(0x8000_0001).ecx & (1 << 5) != 0
}

/// Say why the console did not start or stopped, to a player who opened
/// it from the desktop and has no terminal to read.
fn alert(message: &str) {
    use sdl3::messagebox::{MessageBoxFlag, show_simple_message_box};
    let end = message.floor_char_boundary(message.len().min(1200));
    let _ = show_simple_message_box(MessageBoxFlag::ERROR, "Zeus 2", &message[..end], None);
}

fn main() -> Result<()> {
    #[cfg(target_os = "macos")]
    let gui = match sandbox::role() {
        0 => {
            use std::os::unix::process::CommandExt;
            let exe = std::env::current_exe()?;
            let cli = exe.with_file_name("Zeus 2 CLI.app/Contents/MacOS/zeus2");
            if cli.is_file() {
                return Err(std::process::Command::new(cli).args(std::env::args_os().skip(1)).exec().into());
            }
            bail!("build the signed macOS bundles with sh tools/macos.sh build");
        }
        role => role == 1,
    };
    #[cfg(target_os = "macos")]
    let _ = macos::GUI.set(gui);
    #[cfg(not(target_os = "macos"))]
    let gui = false;
    #[cfg(not(target_os = "macos"))]
    {
        let role = std::env::args_os().nth(1);
        let inspect = role.as_deref() == Some(std::ffi::OsStr::new("--zeus-inspect"));
        let worker = inspect || role.as_deref() == Some(std::ffi::OsStr::new("--zeus-worker"));
        #[cfg(target_arch = "x86_64")]
        if !processor_is_v3() {
            let message = "Zeus 2 needs a 64-bit x86 processor with AVX2 (x86-64-v3: Intel Haswell of 2013, AMD Excavator of 2015, or later).";
            eprintln!("zeus2: {message}");
            // (The system's own box: SDL is compiled for the processor this is not.)
            #[cfg(windows)]
            if !worker {
                use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MessageBoxW};
                let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
                // SAFETY: two terminated strings that outlive the call.
                unsafe { MessageBoxW(std::ptr::null_mut(), wide(message).as_ptr(), wide("Zeus 2").as_ptr(), MB_ICONERROR) };
            }
            std::process::exit(1);
        }
        if worker {
            return sandbox::worker(inspect);
        }
    }
    let opts = if gui { Options::default() } else { options()? };
    let path = opts.report.clone();
    let print = opts.headless || path.is_some();
    // A measured or scripted run has somebody reading its output.
    let desktop = !print && opts.shell_script.is_none() && opts.seconds.is_none();
    let mut report = serde_json::json!({});
    let result = execute(opts, &mut report);
    if desktop && let Err(e) = &result && e.downcast_ref::<shell::Seen>().is_none() {
        // In the system's language what can be, and then what the console knows.
        alert(&match e.downcast_ref::<Running>() {
            Some(_) => shell::said("alreadyRunning"),
            None => format!("{}\n\n{e:#}", shell::said("consoleError")),
        })
    }
    if print {
        let error = result.as_ref().err().map(|e| format!("{e:#}")).or_else(|| report["error"].as_str().map(String::from));
        report["exit_status"] = i32::from(result.is_err()).into();
        report["error"] = error.into();
        if result.is_err() {
            report["end_reason"] = "failure".into();
        } else if report["end_reason"].is_null() {
            report["end_reason"] = "quit".into();
        }
        let data = serde_json::to_string_pretty(&report)?;
        println!("{data}");
        if let Some(path) = path {
            std::fs::write(path, data)?;
        }
    }
    result
}

fn execute(opts: Options, report: &mut serde_json::Value) -> Result<()> {
    let root = match &opts.data {
        Some(p) => p.clone(),
        None => data_dir()?,
    };
    std::fs::create_dir_all(&root)?;
    // Every mode writes library.json.zst, even headless runs and developers
    // with their own saves: play time still belongs to the same profile.
    let _one = only(&root)?;
    let _ = sandbox::CACHE.set(root.join("cache"));
    sandbox::tidy();
    let settings = library::Settings::load(&root)?;
    if opts.headless {
        return headless(opts, root, settings, report);
    }
    let bench = shell::Bench {
        display_size: opts.display_size, copy: opts.copy, fullscreen: opts.fullscreen,
        benchmark_1080p: opts.benchmark_1080p, seconds: opts.seconds, collect: opts.report.is_some(),
        watch: opts.watch, dev_saves: opts.dev_saves, software_gpu: opts.software_gpu,
    };
    shell::run(opts.cart, opts.games, opts.shell_script, root, settings, bench, report)
}
/// Another Zeus 2 has this library open.
#[derive(Debug)]
struct Running;
impl std::fmt::Display for Running {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("Zeus 2 is already running. Close it first, or switch to its window.")
    }
}
impl std::error::Error for Running {}
/// The library's lock, or the reason this console may not have it.
fn only(root: &std::path::Path) -> Result<std::fs::File> {
    let path = root.join("console.lock");
    let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(&path).with_context(|| format!("cannot write in {}", root.display()))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(std::fs::TryLockError::WouldBlock) => Err(Running.into()),
        Err(std::fs::TryLockError::Error(e)) => Err(e).with_context(|| format!("cannot lock the library in {}", root.display())),
    }
}

#[test]
fn a_busy_library_uses_the_localized_running_alert() -> Result<()> {
    let root = tempfile::tempdir()?;
    let held = only(root.path())?;
    assert!(only(root.path()).unwrap_err().is::<Running>());
    drop(held);
    only(root.path())?;
    Ok(())
}

/// The `n`th percentile of sorted `v`, or 0 of none.
fn percentile(v: &[u64], n: usize) -> u64 {
    v.get((v.len() * n).div_ceil(100).saturating_sub(1)).copied().unwrap_or(0)
}

/// In a script, a button changes at a frame boundary and holds until
/// changed again. A fixed step may contain zero, one or many input ticks.
fn scripted_ticks(player: &sandbox::Session, sample: &mut InputTick, target: u64,
    update: Option<(Vec<u8>, Vec<u8>, Vec<u8>)>) -> Result<()> {
    let emit = |s: &mut InputTick| -> Result<()> {
        s.sequence += 1;
        s.timestamp = (s.sequence - 1) as f64 * 1000. / INPUT_HZ as f64;
        player.sample(s.clone())?;
        s.events.clear();
        Ok(())
    };
    sample.sequence = sample.sequence.max(target.saturating_sub(INPUT_HZ));
    while sample.sequence < target.saturating_sub(1) { emit(sample)? }
    if let Some((gamepads, events, sensors)) = update {
        sample.gamepads = gamepads;
        sample.sensors = sensors;
        let room = zeus_runtime::ipc::MAX_EVENTS * zeus_runtime::ipc::EVENT_BYTES - sample.events.len();
        sample.events.extend_from_slice(&events[..room.min(events.len())]);
    }
    if sample.sequence < target { emit(sample)? }
    Ok(())
}

/// In timed headless runs the clock keeps ticking even if a frame is late.
fn timed_wait(
    player: &mut sandbox::Session,
    sample: &mut InputTick,
    active: impl Fn() -> Duration,
    deadline: Duration,
) -> Result<()> {
    loop {
        // While a debugger owns the guest, neither the input sequence nor
        // the game-time deadline should advance. Still notice a worker exit.
        if developer::paused() {
            if player.wait(Duration::from_millis(20)) {
                return Ok(());
            }
            continue;
        }
        let now = active();
        if now >= deadline {
            return Ok(());
        }
        let next = Duration::from_secs_f64(sample.sequence as f64 / INPUT_HZ as f64);
        if player.wait(deadline.min(next).saturating_sub(now)) {
            return Ok(());
        }
        if !developer::paused() && next < deadline && active() >= next {
            scripted_ticks(player, sample, sample.sequence + 1, None)?;
        }
    }
}

/// Play a cartridge with no window, pad or sound device, and say what it did.
fn headless(opts: Options, root: PathBuf, mut settings: library::Settings, report: &mut serde_json::Value) -> Result<()> {
    let path = opts.cart.context(USAGE)?;
    let mut devices = match &opts.input {
        Some(plan) => Some(input::Script::planned(plan)?),
        None if opts.test_input => Some(input::Script::new()?),
        None => None,
    };
    if let Some(script) = &mut devices {
        script.timed = opts.seconds.is_some() && opts.fixed_step.is_none();
    }
    let mut player = sandbox::Session::open(&path)?;
    let digest = player.digest.clone();
    let title = player.manifest.title.clone();
    ensure!(settings.player().can_play(&player.manifest), "profile restricted");
    if !replay::playing() && !opts.dev_saves && !settings.player().changed(&player.manifest.id, &digest) {
        settings.active().launch(&player.manifest.id, &digest, false);
        settings.save(&root)?;
    }
    let display_size = opts.display_size.or(settings.console.simulated());
    let mut launch = settings.launch_options(&player.manifest, display_size.unwrap_or_default());
    let mut scaling = player.manifest.scaling;
    launch.ranks = opts.ranks.unwrap_or(64);
    launch.record_pipelines = opts.record_pipelines.is_some();
    launch.software_gpu = opts.software_gpu;
    if opts.test_input {
        // The scripted keyboard is French: its Q key types "a".
        launch.layout = vec![(20, 'a')]
    }
    let store = settings.play_store(&root, &digest, &player.manifest.id, opts.dev_saves);
    player.start(store, launch)?;
    let mut pipelines = vec![];
    let loading = Instant::now();
    let (mut frames, mut presented, mut samples, mut startup_ms) = (0, 0, 0, 0);
    let (mut first_image, mut picture) = (None, None);
    let digest_frame = |pixels: std::sync::Arc<Vec<u8>>| std::thread::spawn(move || hex::encode(Sha256::digest(&*pixels)));
    let (mut timing, mut readback, mut game) = (Vec::new(), Vec::new(), Vec::new());
    let (mut driver, mut undeclared, mut errors, mut peak) = (None, 0, 0, 0f32);
    let mut wanted = 0;
    let mut locked = false;
    let mut sample = InputTick::default();
    // Both headless clocks run uncapped. Wall time bounds a timed run.
    let duration_limit = opts.seconds.map(Duration::from_secs_f64);
    let mut charged = 0;
    let mut reason = "frames";
    let mut startup = None;
    let mut start = None;
    let mut beginning=Duration::ZERO;
    let play = (|| -> Result<()> {
        startup = Some(player.ready(Duration::from_secs(opts.timeout.unwrap_or(90)))?.context("startup timed out")?);
        let start = *start.insert(Instant::now());
        let initial_pause=developer::stopped_time();
        beginning=initial_pause;
        let active=||start.elapsed().saturating_sub(developer::stopped_time().saturating_sub(initial_pause));
        let mut commands = input::Commands::default();
        let (mut backlog, mut blocked, mut finished) = (0, false, false);
        loop {
            if duration_limit.is_none() && frames >= opts.frames {
                finished = true
            }
            if finished && backlog == 0 {
                break;
            }
            let pump = finished || blocked;
            settings.account(&root, active().as_secs(), &mut charged, false)?;
            if !finished && settings.player().expired() {
                reason = "time_limit";
                finished = true;
                continue;
            }
            if !finished && duration_limit.is_some_and(|d| active() >= d) && frames != 0 {
                reason = "seconds";
                finished = true;
                continue;
            }
            let turn_start = active();
            let mut elapsed = match opts.fixed_step {
                Some(ms) => ms * f64::from(frames),
                None if frames == 0 => 0.,
                None => active().as_secs_f64() * 1000.,
            };
            let target = if opts.fixed_step.is_some() || duration_limit.is_some() {
                ((elapsed * INPUT_HZ as f64 / 1000. + 1e-4).floor() as u64).saturating_add(1)
            } else {
                2 * u64::from(frames) + 1
            };
            let recorded=if !pump && replay::playing(){
                let Some(frame)=player.playback()? else{reason="replay_end";finished=true;continue};
                elapsed=frame.elapsed;sample.sequence=frame.sequence;
                Some(frame)
            }else{None};
            if !pump && recorded.is_none() {
                let update = devices.as_mut().map(|d| d.frame(frames, wanted, elapsed));
                sample.sampled_sensors = wanted;
                scripted_ticks(&player, &mut sample, target, update)?;
            }
            player.send(&recorded.unwrap_or_else(||Frame {
                width: 0,
                elapsed,
                sequence: sample.sequence,
                quit: false,
                pump,
                released: 0,
                locked,
                device_results: commands.collect(elapsed, false),
            }))?;
            let wait = Duration::from_secs(opts.timeout.unwrap_or(if frames == 0 { 90 } else { 30 }));
            let out = if let Some(length) = duration_limit.filter(|_| !pump&&!replay::playing()) {
                let deadline = length.min(turn_start.saturating_add(wait));
                timed_wait(&mut player, &mut sample, active, deadline)?;
                let reply = player.receive(Duration::ZERO)?;
                if reply.is_none() && active() >= length {
                    reason = "seconds";
                    finished = true;
                    player.receive(wait.saturating_sub(active().saturating_sub(turn_start)))?
                } else {
                    reply
                }
            } else {
                player.receive(wait)?
            }
            .context("frame timed out")?;
            developer::frame(&out,elapsed,sample.sequence,active().saturating_sub(turn_start))?;
            if !pump {
                frames += 1;
            }
            backlog = out.pending_pictures;
            blocked = out.blocked;
            undeclared = out.undeclared_pipelines;
            errors = out.errors;
            wanted = out.sensors;
            if !out.pipelines.is_empty() {
                pipelines = out.pipelines
            }
            if out.driver.is_some() {
                driver = out.driver;
            }
            if !out.rgba.is_empty() {
                scaling = zeus_cart::Scaling::from_code(out.scaling.into()).unwrap_or(player.manifest.scaling);
                ensure!(out.picture_sequence == presented as u64 + 1, "out of order frame");
                let pixels = std::sync::Arc::new(out.rgba);
                if presented == 0 {
                    startup_ms = loading.elapsed().as_millis();
                    first_image = Some(digest_frame(pixels.clone()));
                } else {
                    timing.push(active().saturating_sub(turn_start).as_micros() as u64);
                    readback.push(out.readback_us);
                    game.push(out.render_us);
                }
                presented += 1;
                picture = Some((out.width, out.height, pixels));
            }
            samples += out.audio.len() / 8;
            peak = out.audio.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b).abs()).fold(peak, f32::max);
            if !replay::playing() {
                locked = out.pointer_lock;
                commands.lock(out.lock_id, locked);
                for e in &out.effects {
                    commands.rumble(e, true, elapsed);
                    eprintln!("effect: pad {} for {} ms, strong {} weak {}", e.index, e.duration, e.strong, e.weak)
                }
            }
            if out.done {
                reason = "game_exit";
                finished = true;
            }
        }
        Ok(())
    })();
    let elapsed = start.map_or(Duration::ZERO, |s| s.elapsed().saturating_sub(developer::stopped_time().saturating_sub(beginning)));
    let final_image = picture.as_ref().filter(|_| presented > 1).map(|(_, _, pixels)| digest_frame(pixels.clone()));
    let log = player.log.clone();
    if play.is_err() { player.abort(); }
    let (guest_exit, stop) = player.stop();
    let (log, log_cut) = log.lock().map(|l| l.clone()).unwrap_or_default();
    let save = settings.account(&root, elapsed.as_secs(), &mut charged, true);
    let hashed = |job: std::thread::JoinHandle<String>| job.join().map_err(|_| anyhow::anyhow!("screenshot hash worker failed"));
    let first_image = first_image.map(hashed).transpose()?;
    let image = final_image.map(hashed).transpose()?.or_else(|| first_image.clone());
    timing.sort_unstable();
    readback.sort_unstable();
    game.sort_unstable();
    *report = serde_json::json!({
        "end_reason": reason, "guest_exit_status": guest_exit, "startup": startup,
        "title": title, "sha256": digest, "driver": driver,
        "display_size": display_size, "scaling": scaling, "picture": picture.as_ref().map(|p| [p.0,p.1]),
        "replay":replay::playing(), "frames": frames, "input_ticks": sample.sequence, "presented": presented, "audio_frames": samples, "audio_peak": peak,
        "startup_ms": startup_ms, "elapsed_ms": loading.elapsed().as_millis(), "play_ms": elapsed.as_millis(),
        "ready_ms": start.map(|s| s.duration_since(loading).as_millis()), "fixed_step_ms": opts.fixed_step,
        "frame_p50_us": percentile(&timing, 50), "frame_p95_us": percentile(&timing, 95),
        "render_p50_us": percentile(&game, 50), "render_p95_us": percentile(&game, 95),
        "display_read_p50_us": percentile(&readback, 50),
        "undeclared_pipelines": undeclared, "errors": errors,
        "first_image_sha256": first_image, "image_sha256": image,
        "log": log, "log_cut": log_cut,
    });
    play?;
    stop?;
    save?;
    if let Some(path) = &opts.record_pipelines {
        std::fs::write(path, &pipelines)?
    }
    if let Some(path) = opts.screenshot {
        let (w, h, data) = picture.context("no rendered frame")?;
        save_png(&path, w, h, &data)?;
    }
    Ok(())
}

fn save_png(path: &std::path::Path, width: u32, height: u32, data: &[u8]) -> Result<()> {
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut enc = png::Encoder::new(file, width, height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header()?;
    w.write_image_data(data)?;
    w.finish()?;
    Ok(())
}
/// A PNG of 8-bit RGBA: its size and pixels.
fn read_png(from: impl std::io::BufRead + std::io::Seek) -> Option<(u32, u32, Vec<u8>)> {
    let mut options = png::DecodeOptions::default();
    options.set_skip_ancillary_crc_failures(false);
    let mut png = png::Decoder::new_with_options(from, options).read_info().ok()?;
    if png.info().width > 1024 || png.info().height > 1024 {
        return None;
    }
    let mut rgba = vec![0; png.output_buffer_size()?];
    let info = png.next_frame(&mut rgba).ok()?;
    png.finish().ok()?; // Includes the last IDAT and IEND checksums.
    (info.color_type == png::ColorType::Rgba && info.bit_depth == png::BitDepth::Eight).then_some((info.width, info.height, rgba))
}
