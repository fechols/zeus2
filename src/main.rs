//! Zeus 2: a game console that runs only compiled code. A cartridge is
//! WASM32 and SPIR-V 1.6; it sees WebGPU, Web Audio and the web's
//! input and file interfaces, and nothing of this machine.
mod display;
mod input;
mod library;
mod sandbox;
mod saves;
mod shell;
mod vulkan;
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use zeus_runtime::ipc::Frame;

const USAGE: &str = "usage: zeus2 [game.zcart] [--games DIR]... [--data DIR]
       zeus2 <game.zcart> [--watch] [--fullscreen] [--copy] [--seconds N] [--report FILE.json]
       zeus2 <game.zcart> --headless [--frames N] [--timeout SECONDS]
               [--screenshot FILE.png] [--report FILE.json] [--record-pipelines FILE]
               [--input FRAME:BUTTON+BUTTON,...]   as 60:a,90:,120:right+a";

#[derive(Default)]
struct Options {
    cart: Option<PathBuf>,
    headless: bool,
    frames: u32,
    timeout: Option<u64>,
    fullscreen: bool,
    copy: bool,
    seconds: Option<f64>,
    screenshot: Option<PathBuf>,
    report: Option<PathBuf>,
    data: Option<PathBuf>,
    record_pipelines: Option<PathBuf>,
    test_input: bool,
    watch: bool,
    input: Option<String>,
    games: Vec<PathBuf>,
    shell_script: Option<String>,
}
fn options() -> Result<Options> {
    let mut o = Options { frames: 60, ..Default::default() };
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || args.next().context(USAGE);
        match arg.to_str() {
            Some("--headless") => o.headless = true,
            Some("--test-input") => o.test_input = true,
            Some("--input") => o.input = Some(value()?.to_str().context(USAGE)?.into()),
            Some("--fullscreen") => o.fullscreen = true,
            Some("--copy") => o.copy = true,
            Some("--watch") => o.watch = true,
            Some("--seconds") => o.seconds = Some(value()?.to_str().context(USAGE)?.parse()?),
            Some("--frames") => o.frames = value()?.to_str().context(USAGE)?.parse()?,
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
    ensure!(o.frames > 0, "--frames must be positive");
    Ok(o)
}
/// Where the library and the saves are, unless `--data` says.
fn data_dir() -> Result<PathBuf> {
    let base = if cfg!(windows) { "APPDATA" } else { "XDG_DATA_HOME" };
    let root = match std::env::var_os(base) {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(std::env::var_os("HOME").context("no home directory")?).join(".local/share"),
    };
    Ok(root.join("Zeus 2"))
}

fn main() -> Result<()> {
    if std::env::args_os().nth(1).is_some_and(|a| a == "--zeus-worker") {
        return sandbox::worker();
    }
    let opts = options()?;
    let root = match &opts.data {
        Some(p) => p.clone(),
        None => data_dir()?,
    };
    std::fs::create_dir_all(&root)?;
    let settings = library::Settings::load(&root)?;
    if opts.headless {
        return headless(opts, root, settings);
    }
    let bench = shell::Bench { copy: opts.copy, fullscreen: opts.fullscreen, seconds: opts.seconds, report: opts.report, watch: opts.watch };
    shell::run(opts.cart, opts.games, opts.shell_script, root, settings, bench)
}
/// The `n`th percentile of sorted `v`, or 0 of none.
fn percentile(v: &[u64], n: usize) -> u64 {
    v.get((v.len() * n).div_ceil(100).saturating_sub(1)).copied().unwrap_or(0)
}

/// Play a cartridge with no window, pad or sound device, and say what it did.
fn headless(opts: Options, root: PathBuf, mut settings: library::Settings) -> Result<()> {
    let path = opts.cart.context(USAGE)?;
    let mut player = sandbox::Session::open(&path)?;
    let digest = player.digest.clone();
    let title = player.manifest.title.clone();
    ensure!(settings.player().can_play(&player.manifest), "profile restricted");
    settings.active().launch(&player.manifest.id, &digest, false);
    settings.save(&root)?;
    let mut launch = settings.launch_options();
    launch.record_pipelines = opts.record_pipelines.is_some();
    if opts.test_input {
        // The scripted keyboard is French: its Q key types "a".
        launch.layout = vec![(20, 'a')]
    }
    player.start(settings.store(&root, &digest), launch)?;
    let mut pipelines = vec![];
    let start = Instant::now();
    let (mut frames, mut presented, mut samples, mut startup_ms) = (0, 0, 0, 0);
    let (mut first_image, mut image, mut picture) = (None, None, None);
    let (mut timing, mut readback) = (Vec::new(), Vec::new());
    let (mut driver, mut undeclared, mut errors, mut peak) = (None, 0, 0, 0f32);
    let mut devices = match &opts.input {
        Some(plan) => Some(input::Script::planned(plan)?),
        None if opts.test_input => Some(input::Script::new()?),
        None => None,
    };
    let mut wanted = 0;
    // `--seconds N` plays that long at 60 frames a second in place of
    // `--frames`: what a game that loads as it goes needs to be recorded.
    let paced = opts.seconds.map(Duration::from_secs_f64);
    for _ in 0..if paced.is_some() { u32::MAX } else { opts.frames } {
        let tick = Instant::now();
        let (gamepads, events, sensors) = devices.as_mut().map(|d| d.frame(frames, wanted)).unwrap_or_default();
        player.send(&Frame {
            hidden: false,
            elapsed: if frames == 0 { 0. } else { start.elapsed().as_secs_f64() * 1000. },
            gamepads,
            events,
            sensors,
            quit: false,
        })?;
        let wait = opts.timeout.unwrap_or(if presented == 0 { 90 } else { 30 });
        let out = player.receive(Duration::from_secs(wait))?.context("frame timed out")?;
        frames += 1;
        undeclared = out.undeclared_pipelines;
        errors = out.errors;
        wanted = out.sensors;
        if !out.pipelines.is_empty() {
            pipelines = out.pipelines
        }
        driver = driver.or(out.driver);
        if !out.rgba.is_empty() {
            if presented == 0 {
                startup_ms = start.elapsed().as_millis()
            } else {
                timing.push(tick.elapsed().as_micros() as u64);
                readback.push(out.readback_us);
            }
            presented += 1;
            image = Some(hex::encode(Sha256::digest(&out.rgba)));
            first_image = first_image.or_else(|| image.clone());
            picture = Some((out.width, out.height, out.rgba));
        }
        samples += out.audio.len() / 8;
        peak = out.audio.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap()).abs()).fold(peak, f32::max);
        for e in &out.effects {
            println!("effect: pad {} for {} ms, strong {} weak {}", e.index, e.duration, e.strong, e.weak)
        }
        if out.done || paced.is_some_and(|d| start.elapsed() >= d) {
            break;
        }
        if paced.is_some() {
            std::thread::sleep(Duration::from_micros(16_667).saturating_sub(tick.elapsed()));
        }
    }
    player.stop()?;
    if let Some(path) = &opts.record_pipelines {
        std::fs::write(path, &pipelines)?
    }
    if let Some(path) = opts.screenshot {
        let (w, h, data) = picture.context("no rendered frame")?;
        save_png(&path, w, h, &data)?;
    }
    settings.active().seconds += start.elapsed().as_secs();
    settings.save(&root)?;
    timing.sort_unstable();
    readback.sort_unstable();
    let data = serde_json::to_string_pretty(&serde_json::json!({
        "title": title, "sha256": digest, "driver": driver,
        "frames": frames, "presented": presented, "audio_frames": samples, "audio_peak": peak,
        "startup_ms": startup_ms, "elapsed_ms": start.elapsed().as_millis(),
        "frame_p50_us": percentile(&timing, 50), "frame_p95_us": percentile(&timing, 95),
        "display_read_p50_us": percentile(&readback, 50),
        "undeclared_pipelines": undeclared, "errors": errors,
        "first_image_sha256": first_image, "image_sha256": image,
    }))?;
    if let Some(p) = opts.report {
        std::fs::write(p, &data)?
    }
    println!("{data}");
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
    let mut png = png::Decoder::new(from).read_info().ok()?;
    let mut rgba = vec![0; png.output_buffer_size()?];
    let info = png.next_frame(&mut rgba).ok()?;
    (info.color_type == png::ColorType::Rgba && info.bit_depth == png::BitDepth::Eight).then_some((info.width, info.height, rgba))
}
