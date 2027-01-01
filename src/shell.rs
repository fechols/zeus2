//! The console's own screens, and a cartridge on the screen: its pictures
//! in an SDL window, its sound on the speakers, and the player's devices
//! sampled 120 times a second. Everything is drawn with SDL's 2D renderer.
use crate::{
    input::{self, Input, View},
    library::{self, Console, Settings},
    sandbox::Session,
};
use anyhow::{Context, Result, ensure};
use sdl3::{
    event::{Event, WindowEvent},
    keyboard::{Keycode, Mod},
    mouse::MouseButton,
    pixels::PixelFormat,
};
use sdl3_sys::render::SDL_Renderer;
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use zeus_cart::{Buffering, Scaling};
use zeus_runtime::ipc::{Frame, INPUT_HZ, InputTick};

// See tools/sdl-ready.cmake. SDL's Vulkan renderer acquires the next
// backbuffer in bounded waits so we can pump window events between waits.
unsafe extern "C" {
    fn Zeus_SDLReady(renderer: *mut SDL_Renderer, timeout_ns: u64) -> i32;
    fn Zeus_SDLSetDoubleBuffered(renderer: *mut SDL_Renderer, enabled: bool);
    fn Zeus_SDLGetSwapchain(renderer: *mut SDL_Renderer, double: *mut bool, requested: *mut u32, actual: *mut u32) -> bool;
    #[cfg(test)]
    fn Zeus_SDLImageCount(double: bool, minimum: u32, maximum: u32) -> u32;
}

mod capture;
use capture::Captures;
mod draw;
mod gestures;
mod layouts;
mod launch;
mod menu;
mod preview;
mod scale;
mod sound;
use preview::Preview;
use sound::Sound;
use draw::{AMBER, CYAN, INK, Keys, Nav, Ui, WHITE};
use menu::{Action, Menu};

#[rustfmt::skip]
const LOCALES: [(&str, &str); 9] = [
    ("en", "English"), ("zh-Hans", "简体中文"), ("ru", "Русский"), ("es-ES", "Español"), ("pt-BR", "Português"),
    ("de", "Deutsch"), ("fr", "Français"), ("ja", "日本語"), ("pl", "Polski"),
];
type T = BTreeMap<String, String>;
type Strings = BTreeMap<String, T>;

#[derive(PartialEq)]
enum Control {
    Resume,
    Restart,
    Quit,
    Shot,
}
/// A timed run of one cartridge: `--fullscreen`, `--seconds` and `--report`.
pub struct Bench {
    pub display_size: Option<(u32, u32)>,
    /// The player allowed a GPU that is a program for the games.
    pub software_gpu: bool,
    pub fullscreen: bool,
    pub benchmark_1080p: bool,
    /// Copy each of the game's pictures, even where they could be shared.
    pub copy: bool,
    pub seconds: Option<f64>,
    pub collect: bool,
    /// Start the cartridge again whenever its file is written anew.
    pub watch: bool,
    pub dev_saves: bool,
}
/// A cartridge's file, looked at for `--watch`.
struct Watch {
    path: PathBuf,
    /// Its size and time when the game was last started from it.
    played: Option<(u64, std::time::SystemTime)>,
    /// What it was found changed to, and when: it must stay so a moment.
    found: Option<((u64, std::time::SystemTime), Instant)>,
    looked: Instant,
}
impl Watch {
    fn state(&self) -> Option<(u64, std::time::SystemTime)> {
        let m = std::fs::metadata(&self.path).ok()?;
        Some((m.len(), m.modified().ok()?))
    }
    fn new(path: &Path) -> Self {
        let mut watch = Self { path: path.into(), played: None, found: None, looked: Instant::now() };
        watch.played = watch.state();
        watch
    }
    /// Has the file been written anew, and been left alone for 300 ms since?
    fn rebuilt(&mut self) -> bool {
        if self.looked.elapsed() < Duration::from_millis(100) {
            return false;
        }
        self.looked = Instant::now();
        let Some(now) = self.state().filter(|now| Some(*now) != self.played) else {
            self.found = None;
            return false;
        };
        match self.found {
            Some((state, since)) if state == now && since.elapsed() >= Duration::from_millis(300) => {
                (self.played, self.found) = (Some(now), None);
                true
            }
            Some((state, _)) if state == now => false,
            _ => {
                self.found = Some((now, Instant::now()));
                false
            }
        }
    }
}
/// The seconds of play a report leaves out, while the cartridge settles.
const WARMUP: f64 = 2.;
/// What a run measures once warm, for its report. Times are microseconds.
#[derive(Default)]
struct Stats {
    collect: bool,
    startup: Option<zeus_runtime::ipc::Startup>,
    ready_ms: u128,
    /// When the first picture and the last one were presented.
    first: Option<Duration>,
    last: Option<Duration>,
    /// A picture not presented yet: the child's render and readback, and our upload.
    fresh: Option<(bool, [u64; 3])>,
    received: u64,
    /// Includes the warmup and final picture, for comparison to the IPC sequence.
    submitted: u64,
    shared: u64,
    samples: u64,
    missed: u64,
    first_input_miss: Option<Duration>,
    previous_input: Option<Duration>,
    intervals: Vec<u64>,
    /// Per picture presented: since the one before, render, readback, upload, present.
    series: [Vec<u64>; 5],
    undeclared: u64,
    errors: u64,
    /// Times the sound device had nothing left to play.
    underruns: u64,
    audio_driver: Option<&'static str>,
    audio_frames: u64,
    audio_preroll_frames: u64,
    first_game_audio_ms: Option<u128>,
    first_audio_underrun_ms: Option<u128>,
    driver: Option<String>,
}
impl Stats {
    fn warm(&self, now: Duration) -> bool {
        self.first.is_some_and(|f| now.saturating_sub(f).as_secs_f64() >= WARMUP)
    }
    // Pick a single side of the warmup boundary for both counters. The
    // display can cross it between receiving and submitting the picture.
    fn received(&mut self, now: Duration, times: [u64; 3]) {
        let measured = self.collect && self.warm(now);
        self.received += u64::from(measured);
        self.fresh = Some((measured, times));
    }
    /// The window was presented, having taken `tick` to; perhaps with a new picture.
    fn presented(&mut self, tick: Instant, now: Duration, shared: bool) {
        let Some((measured, [render, readback, upload])) = self.fresh.take() else { return };
        // Count both transports at submission. Pictures previously shown
        // on the shelf belong to the same worker but precede this run.
        self.submitted += 1;
        self.shared += u64::from(shared);
        self.first.get_or_insert(now);
        if measured {
            let since = self.last.map_or(0, |l| now.saturating_sub(l).as_micros() as u64);
            for (v, n) in self.series.iter_mut().zip([since, render, readback, upload, tick.elapsed().as_micros() as u64]) {
                v.push(n)
            }
        }
        self.last = Some(now);
    }
    fn report(mut self, elapsed: Duration, ui: &Ui, picture: (u32, u32)) -> serde_json::Value {
        let seconds = self.first.map_or(0., |f| elapsed.saturating_sub(f).as_secs_f64() - WARMUP).max(0.);
        let window = ui.canvas.window();
        let fullscreen = window.fullscreen_state() != sdl3::video::FullscreenType::Off;
        let mode = window.get_display().and_then(|d| d.get_mode()).ok();
        let hz = mode.as_ref().map_or(0., |m| m.refresh_rate);
        let presented = self.series[0].len() as u64;
        self.series.iter_mut().for_each(|v| v.sort_unstable());
        let [interval, render, readback, upload, present] = &self.series;
        self.intervals.sort_unstable();
        let p = crate::percentile;
        let mut report = serde_json::json!({
            "startup": self.startup, "ready_ms": self.ready_ms,
            "startup_ms": self.first.map_or(0, |d| self.ready_ms + d.as_millis()),
            "driver": self.driver, "fullscreen": fullscreen, "refresh_hz": hz,
            "desktop_mode": mode.map(|m| [m.w, m.h]), "viewport": ui.scaler.last_viewport,
            "output": ui.canvas.output_size().unwrap_or_default(), "picture": picture,
            "warmup_seconds": WARMUP, "seconds": seconds,
            "play_ms": elapsed.as_millis(),
            "input_ticks": self.samples, "input_missed": self.missed,
            "input_interval_p95_us": p(&self.intervals, 95),
            "input_interval_max_us": p(&self.intervals, 100),
            "first_input_miss_ms": self.first_input_miss.map(|at| at.as_millis()),
            "received": self.received, "presented": presented,
            "pictures_submitted": self.submitted, "shared_pictures": self.shared,
            "repeats": ((seconds * f64::from(hz)).round() as u64).saturating_sub(presented),
            "fps": presented as f64 / seconds.max(0.001),
            "interval_p50_us": p(interval, 50), "interval_p95_us": p(interval, 95),
            "interval_p99_us": p(interval, 99), "interval_max_us": p(interval, 100),
            "render_p50_us": p(render, 50), "render_p95_us": p(render, 95),
            "readback_p50_us": p(readback, 50), "readback_p95_us": p(readback, 95),
            "upload_p50_us": p(upload, 50), "upload_p95_us": p(upload, 95),
            "present_p50_us": p(present, 50), "present_p95_us": p(present, 95),
            "audio_driver": self.audio_driver, "audio_frames": self.audio_frames,
            "undeclared_pipelines": self.undeclared, "errors": self.errors, "audio_underruns": self.underruns,
        });
        report["audio_preroll_frames"] = self.audio_preroll_frames.into();
        report["first_game_audio_ms"] = serde_json::json!(self.first_game_audio_ms);
        report["first_audio_underrun_ms"] = serde_json::json!(self.first_audio_underrun_ms);
        let (mut double, mut requested, mut actual) = (false, 0, 0);
        // SAFETY: on the renderer's thread, reading only the live swapchain's counts.
        if unsafe { Zeus_SDLGetSwapchain(ui.canvas.raw(), &mut double, &mut requested, &mut actual) } {
            report["buffering"] = serde_json::json!(if double { Buffering::Double } else { Buffering::Triple });
            report["swapchain_min_images"] = requested.into();
            report["swapchain_images"] = actual.into();
        }
        report
    }
}
/// How long Start is held for the menu.
const HOLD: Duration = Duration::from_secs(1);
/// How long the console's mark takes to fade over a game's first picture, in seconds.
const FADE: f32 = 0.5;
/// How long a screenshot's note stays over the game.
const NOTE: Duration = Duration::from_secs(2);
/// How long a game asked to end may take over the frame it is making.
const END_WAIT: Duration = Duration::from_millis(250);
struct Player {
    layouts: [library::Layout; 4],
    debug_time: Duration,
    stats: Stats,
    session: Session,
    path: PathBuf,
    resize: scale::Resize,
    scaling: Scaling,
    /// The size of the picture on screen; none yet if 0.
    size: (u32, u32),
    start: Instant,
    pending: Option<Instant>,
    draining: bool,
    end: Option<&'static str>,
    /// When the console asked for the end: how long a reply has been waited for.
    ending: Option<Instant>,
    blocked: bool,
    last_picture: u64,
    released: u64,
    /// Since when, with the overlay's rows and its message.
    paused: Option<(Instant, Nav, String)>,
    sent_hidden: bool,
    input_hidden: bool,
    sequence: u64,
    next_tick: u64,
    pressed: input::Pressed,
    pointer_lock: bool,
    locked: bool,
    lock_id: u32,
    commands: input::Commands,
    /// The game's asking for the keyboard, the one the player put away,
    /// the keyboard, and where the game was last told it is.
    keyboard: (u32, u32, menu::Osk, [f64; 4]),
    /// The sensors the game has started.
    sensors: u8,
    gestures: gestures::Gestures,
    playtime: library::Playtime,
    preview: bool,
    /// Keep the game's clock continuous across takeover, bill only active play.
    preview_time: Duration,
    gain: f32,
    target_gain: f32,
    next: Instant,
    fps: f32,
    last: Option<Instant>,
    /// When the game's first picture was drawn.
    shown: Option<Instant>,
    /// Sound has been given to the device since the game last had the screen.
    sounded: bool,
    /// A screenshot was asked for: the next picture drawn is saved.
    shoot: bool,
    /// Where it was saved, or why not, shown briefly over the game.
    note: Option<(Instant, String)>,
    /// The loading bar under the console's mark, until the first picture.
    bar: launch::Bar,
}
impl Player {
    fn finish(mut self, settings: &mut Settings, root: &Path, ui: &Ui, bench: &Bench, report: &mut serde_json::Value, reason: &str) -> Result<()> {
        let elapsed = self.play_elapsed();
        // What this launch took gives the next one's loading bar its shares.
        // A game first run as a preview on the shelf started under other conditions.
        if let (Some(startup), Some(first)) = (&self.stats.startup, self.stats.first)
            && self.preview_time.is_zero()
        {
            settings.launched(launch::measured(&self.session.digest, &self.session.launching, startup, first.as_millis()));
        }
        if bench.collect {
            *report = self.stats.report(elapsed, ui, self.size);
            report["display_size"] = serde_json::json!(ui.scaler.simulated);
            report["scaling"] = serde_json::json!(self.scaling);
            report["effective_scaling"] = serde_json::json!(ui.scaler.effective);
            report["scaling_fallbacks"] = ui.scaler.fallbacks.into();
            report["last_picture_sequence"] = self.last_picture.into();
            report["elapsed_ms"] = (elapsed.as_millis() as u64).into();
            report["end_reason"] = reason.into();
        }
        let (guest_exit, stop) = self.session.stop();
        if bench.collect {
            report["guest_exit_status"] = guest_exit.into();
        }
        self.playtime.finish(settings, root, elapsed.as_secs())?;
        stop
    }
    /// The on-screen keyboard is up.
    fn typing(&self) -> bool {
        self.paused.is_none() && self.keyboard.0 != 0 && self.keyboard.0 != self.keyboard.1
    }
    fn elapsed(&self) -> Duration {
        if self.stats.startup.is_none() { return Duration::ZERO; }
        self.paused.as_ref().map_or_else(Instant::now, |v| v.0).saturating_duration_since(self.start)
    }
    /// Keep the worker clock continuous across takeover. Reports and the
    /// player's time allowance both start when control transfers.
    fn play_elapsed(&self) -> Duration {
        self.elapsed().saturating_sub(self.preview_time)
    }
    fn sync_debug_clock(&mut self) {
        // The pause menu shifts start by its entire duration on resume.
        // Sample at both boundaries so time stopped by both is charged once.
        let stopped = crate::developer::stopped_time();
        let delta = stopped.saturating_sub(self.debug_time);
        self.debug_time = stopped;
        if self.paused.is_none() || self.stats.startup.is_none() {
            self.start += delta;
            self.next += delta;
            if let Some(pending) = self.pending.as_mut() { *pending += delta; }
        }
    }
    fn pause(&mut self, input: &mut Input, sound: Option<&Sound>) {
        self.sync_debug_clock();
        self.gestures = Default::default();
        self.paused.get_or_insert_with(|| (Instant::now(), Nav::default(), String::new()));
        self.pressed.cancel();
        input.silence();
        self.sounded = false;
        if let Some(s) = sound {
            s.clear_game();
        }
    }
    fn resume(&mut self, input: &mut Input) {
        self.sync_debug_clock();
        if let Some((at, ..)) = self.paused.take() {
            if self.stats.startup.is_some() { self.start += at.elapsed(); }
            self.gestures = Default::default();
            self.next = Instant::now();
            if let Some(asked) = &mut self.pending { *asked = self.next; }
            self.last = None;
            input.reset_controls();
        }
    }
    fn shot(&self, root: &Path, ui: &Ui, captures: &mut Captures) -> Result<()> {
        ensure!(self.size.0 != 0, "waiting for first frame");
        let dir = root.join("screenshots");
        std::fs::create_dir_all(&dir)?;
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis();
        let path = dir.join(format!("zeus-{now}.png"));
        // Both transports capture the filtered image before the console overlays.
        captures.request(ui, path)
    }
    fn notify(&mut self, message: String) {
        match &mut self.paused {
            Some(overlay) => overlay.2 = message,
            None => {
                eprintln!("{message}");
                self.note = Some((Instant::now(), message))
            }
        }
    }
    /// Deadlines stay on the original grid even after a late wakeup.
    fn input_delay(&self) -> Duration {
        if self.stats.startup.is_none()
            || self.paused.is_some()
            || crate::developer::paused()
            || crate::replay::playing()
        {
            return Duration::MAX;
        }
        let ns = (u128::from(self.next_tick) * 1_000_000_000).div_ceil(INPUT_HZ.into());
        Duration::from_nanos(ns as u64).saturating_sub(self.elapsed())
    }
    // Completed audio batches can arrive just after an input tick. Feed
    // them to SDL during display waits instead of waiting another 8.33 ms.
    fn feed_audio(&mut self, sound: Option<&Sound>, c: Console) -> Result<()> {
        let hidden = self.paused.is_some();
        while let Some(mut frame) = self.session.audio.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.sensors = frame.sensors;
            let Some(output) = sound else { continue };
            if hidden || frame.audio.is_empty() { continue }
            limit(&mut frame.audio);
            preview::gain(&mut frame.audio, &mut self.gain, self.target_gain);
            if c.mono {
                mix_mono(&mut frame.audio);
            }
            self.stats.audio_driver = Some(output.driver);
            if preroll(self.sounded, &frame.audio) {
                self.stats.audio_preroll_frames += (frame.audio.len() / 8) as u64;
                continue;
            }
            let (empty, frames) = output.queue_game(&mut frame.audio)?;
            self.stats.audio_frames += frames as u64;
            if !self.sounded {
                let now = self.elapsed().as_millis();
                self.stats.first_game_audio_ms.get_or_insert(now);
                self.sounded = true;
            } else if empty {
                let now = self.elapsed().as_millis();
                self.stats.first_audio_underrun_ms.get_or_insert(now);
                self.stats.underruns += 1;
            }
        }
        Ok(())
    }
    fn sample(&mut self, input: &mut Input, pads: &[u8]) -> Result<()> {
        if crate::developer::paused() || crate::replay::playing() {
            input.events();
            return Ok(());
        }
        let hidden = self.paused.is_some();
        let elapsed = self.elapsed();
        let tick = (elapsed.as_nanos() * INPUT_HZ as u128 / 1_000_000_000) as u64;
        if self.preview {
            // A 60 Hz shelf can owe two 120 Hz samples. The worker's
            // independent simulation and audio keep running at their own rate.
            self.next_tick = self.next_tick.max(tick.saturating_sub(12));
            while self.next_tick <= tick {
                self.sequence += 1;
                self.session.sample(InputTick {
                    sequence: self.sequence,
                    preview: true,
                    timestamp: self.next_tick as f64 * 1000. / INPUT_HZ as f64,
                    gamepads: vec![0; 4 * input::GAMEPAD_BYTES],
                    ..Default::default()
                })?;
                self.next_tick += 1;
            }
            return Ok(());
        }
        let visibility = hidden != self.input_hidden;
        if !visibility && (hidden || tick < self.next_tick) { return Ok(()) }
        self.input_hidden = hidden;
        if !hidden {
            let missed = tick.saturating_sub(self.next_tick);
            self.next_tick = tick + 1;
            self.sequence += missed;
            if missed > 0 {
                self.stats.first_input_miss.get_or_insert(elapsed);
            }
            self.stats.missed += missed;
            self.stats.samples += 1;
            if self.stats.collect && let Some(last) = self.stats.previous_input.replace(elapsed) {
                self.stats.intervals.push(elapsed.saturating_sub(last).as_micros() as u64);
            }
        }
        self.sequence += 1;
        let timestamp = elapsed.as_secs_f64() * 1000.;
        let mut gamepads = if hidden || self.typing() {
            vec![0; pads.len()]
        } else {
            self.gestures.frame(pads)
        };
        let taps = layouts::apply(&mut gamepads, &self.layouts);
        self.session.sample(InputTick {
            sequence: self.sequence,
            timestamp,
            taps: Some(taps),
            hidden,
            preview: false,
            gamepads,
            events: self.pressed.deliver(if hidden { vec![] } else { input.events() }),
            sampled_sensors: if hidden { 0 } else { self.sensors },
            sensors: input.sensors(if hidden { 0 } else { self.sensors }, timestamp),
        })
    }
    /// Ask for a frame if one is due and none is being made.
    fn ask(&mut self, fps: u16) -> Result<()> {
        let hidden = self.paused.is_some();
        let now = Instant::now();
        if self.pending.is_none()
            && (self.draining || self.blocked || hidden != self.sent_hidden || !hidden && now >= self.next)
        {
            let mut recorded = None;
            if crate::replay::playing() && !self.draining && !self.blocked {
                if hidden {
                    return Ok(());
                }
                let Some(mut frame) = self.session.playback()? else {
                    self.draining = true;
                    return Ok(());
                };
                self.sequence = frame.sequence;
                frame.released = std::mem::take(&mut self.released);
                recorded = Some(frame);
            }
            let turn = recorded.unwrap_or_else(|| Frame {
                width: self.resize.width,
                elapsed: self.elapsed().as_secs_f64() * 1000.,
                sequence: self.sequence,
                pump: self.draining || self.blocked,
                released: std::mem::take(&mut self.released),
                locked: self.locked && !hidden,
                device_results: self.commands.collect(self.elapsed().as_secs_f64() * 1000., hidden),
                quit: false,
            });
            self.session.send(&turn)?;
            self.sent_hidden = hidden;
            self.pending = Some(now);
            let period = Duration::from_secs_f64(1. / f64::from(fps.max(1)));
            self.next = if fps == 0 {
                now
            } else if now.duration_since(self.next) > period {
                now + period
            } else {
                self.next + period
            };
        }
        Ok(())
    }
    /// Ask for a frame when one is due and take one when it has come; true when the game is over.
    fn advance(&mut self, ui: &mut Ui, input: &mut Input, pads: &[u8], sound: Option<&Sound>, c: Console) -> Result<bool> {
        // Configuration can happen in a constructor, before ready, or
        // while a frame is pending. Never wait for that frame to service it.
        self.session.serve_surface(|request, id, room| ui.allocate(request, id, room))?;
        self.sync_debug_clock();
        if crate::developer::paused() {
            if let Some(s) = sound { s.clear_game(); }
            return Ok(false);
        }
        let fps = c.fps;
        let wait = if self.preview { Duration::ZERO } else { Duration::from_millis(2) };
        if self.stats.startup.is_none() {
            let Some(startup) = self.session.ready(wait)? else {
                ensure!(self.start.elapsed() < Duration::from_secs(90), "startup timed out");
                return Ok(false);
            };
            self.stats.ready_ms = self.start.elapsed().as_millis();
            self.stats.startup = Some(startup);
            self.start = Instant::now();
            self.next = self.start;
            if let Some((at, ..)) = &mut self.paused { *at = self.start; }
        }
        let hidden = self.paused.is_some();
        if !hidden && let Ok(output) = ui.canvas.output_size() {
            self.resize.observe(&self.session.manifest, ui.scaler.simulated.unwrap_or(output), Instant::now());
        }
        self.feed_audio(sound, c)?;
        self.sample(input, pads)?;
        self.ask(fps)?;
        if self.pending.is_some()
            && let Some(frame) = self.session.receive(self.input_delay().min(wait))?
        {
            if crate::developer::logging() {
                crate::developer::frame(
                    &frame,
                    self.elapsed().as_secs_f64() * 1000.,
                    self.sequence,
                    self.pending.unwrap().elapsed(),
                )?;
            }
            self.pending = None;
            // Playback supplies its own acknowledgements. Queuing live
            // results would retain one per effect until a display pump.
            if !crate::replay::playing() {
                self.lock_id = frame.lock_id;
                for e in &frame.effects {
                    self.commands.rumble(
                        e, !self.preview && !hidden && (c.vibration || e.reset) && input.effect(e),
                        self.elapsed().as_secs_f64() * 1000.,
                    );
                }
            }
            self.blocked = frame.blocked;
            self.draining |= frame.done;
            self.stats.undeclared = frame.undeclared_pipelines;
            self.stats.errors = frame.errors;
            if frame.driver.is_some() {
                self.stats.driver = frame.driver
            }
            let shared = frame.picture;
            if !frame.rgba.is_empty() || shared.is_some() {
                ensure!(frame.picture_sequence == self.last_picture + 1, "out of order picture");
                self.released = self.last_picture;
                self.last_picture = frame.picture_sequence;
                let now = Instant::now();
                if let Some(prev) = self.last {
                    let hz = 1. / now.duration_since(prev).as_secs_f32().max(0.0001);
                    self.fps = if self.fps == 0. { hz } else { self.fps * 0.85 + hz * 0.15 };
                }
                self.last = Some(now);
                match shared {
                    Some(id) => self.size = ui.present_shared(id)?,
                    None => {
                        ui.show(frame.width, frame.height, &frame.rgba)?;
                        self.size = (frame.width, frame.height)
                    }
                }
                self.stats.received(self.play_elapsed(), [frame.render_us, frame.readback_us, now.elapsed().as_micros() as u64]);
                self.scaling = Scaling::from_code(frame.scaling.into()).unwrap_or(self.session.manifest.scaling);
            }
            if (self.preview || hidden) && self.lock_id != 0 {
                self.commands.lock(std::mem::take(&mut self.lock_id), false);
            }
            if !crate::replay::playing() && !hidden && !self.preview {
                self.pointer_lock = frame.pointer_lock;
                let typing = self.typing();
                self.keyboard.0 = frame.keyboard;
                if self.typing() != typing { self.gestures = Default::default(); }
            }
            if self.draining && frame.pending_pictures == 0 {
                return Ok(true);
            }
            // The game starts its next frame while this one is drawn here.
            self.ask(fps)?;
        }
        let limit = if self.size.0 == 0 { 90 } else { 30 };
        // A paused game may be asleep by design: a rank waiting for input
        // or for a peer that is. Its time to answer starts again at resume.
        ensure!(self.paused.is_some() || !self.pending.is_some_and(|p| p.elapsed() > Duration::from_secs(limit)), "the cartridge stopped answering");
        Ok(false)
    }
    /// The game's picture, and over it the pause menu, the loading screen or the frame rate.
    #[allow(clippy::too_many_arguments)]
    fn draw(
        &mut self,
        ui: &mut Ui,
        captures: &mut Captures,
        k: Keys,
        pad: Keys,
        input: &mut Input,
        t: &T,
        settings: &mut Settings,
        root: &Path,
        back: &str,
        locale: &str,
    ) -> (Option<Control>, View) {
        let c = &mut settings.console;
        let mut action = None;
        let view = ui.game(self.scaling, self.session.manifest.fsr_sharpness);
        // A screenshot is of the game: it is taken before anything of the
        // console's is drawn over the picture.
        if std::mem::take(&mut self.shoot)
            && let Err(e) = self.shot(root, ui, captures)
        {
            self.notify(e.to_string());
        }
        let mut covered = [0.; 4];
        if self.paused.is_none() && view.is_none() {
            let ready = self.stats.startup.is_some();
            splash(ui, self.bar.fraction(&self.session.launching, ready, Instant::now()));
        }
        if self.typing() {
            let (typed, place) = self.keyboard.2.draw(ui, pad);
            match typed {
                Some(menu::Typed::Text(text)) => input.typed(&text),
                Some(menu::Typed::Erase) => input.tap(42, "Backspace"),
                Some(menu::Typed::Enter) => input.tap(40, "Enter"),
                None => {}
            }
            // The player puts it away; the game's next `show` brings it back.
            if pad.on(draw::BACK) {
                self.gestures = Default::default();
                self.keyboard.1 = self.keyboard.0
            }
            // In the picture's own pixels, as a pointer's place is.
            let (v, points) = (view.unwrap_or_default(), ui.u / ui.canvas.window().pixel_density());
            if v.scale_x > 0. && v.scale_y > 0. {
                let x = |n: f32, origin: f32| f64::from((n * points - origin) / v.scale_x);
                let y = |n: f32, origin: f32| f64::from((n * points - origin) / v.scale_y);
                covered = [x(place.0, v.x), y(place.1, v.y), x(place.2, 0.), y(place.3, 0.)]
            }
        }
        if self.paused.is_none() && covered != self.keyboard.3 {
            self.keyboard.3 = covered;
            input.geometry(covered)
        }
        if let Some((_, nav, message)) = &mut self.paused {
            ui.shade(0., 0., ui.w, ui.h, if c.contrast { (0, 0, 0) } else { INK }, 174);
            // The way back to the game, as the controller in hand names it.
            ui.text(&format!("{back}  {}", t["resume"]), 28., ui.h - 32., 14., ui.dim());
            let h = (ui.h - 72.).min(608.);
            let (x, y) = ((ui.w - 540.) / 2., (ui.h - h) / 2. - 6.);
            ui.panel_box(x - 24., y, 588., h);
            nav.begin(ui, k, x, y + 19., 540., y + h - 16.);
            nav.label(ui, self.session.manifest.localized(locale).0, 28., CYAN);
            if !message.is_empty() {
                nav.label(ui, message, 14., AMBER)
            }
            if nav.press(ui, &t["resume"]) || k.on(draw::BACK) {
                action = Some(Control::Resume)
            }
            // Asked twice: what was not saved is lost, and the row is
            // one beside the one that returns to the game.
            let sure = format!("{}?", t["restart"]);
            if nav.press(ui, &t["restart"]) {
                if *message == sure {
                    action = Some(Control::Restart)
                } else {
                    *message = sure
                }
            }
            if nav.press(ui, &t["shot"]) {
                action = Some(Control::Shot)
            }
            nav.av(ui, t, c);
            nav.layouts(ui, settings, t);
            if nav.press(ui, &t["quit"]) {
                action = Some(Control::Quit)
            }
            nav.end(ui);
        } else if view.is_some() {
            // It gives way to the game's first picture.
            let left = 1. - self.shown.get_or_insert_with(Instant::now).elapsed().as_secs_f32() / FADE;
            if left > 0. && self.preview_time.is_zero() && !c.reduce_motion {
                let alpha = (left * 255.) as u8;
                ui.shade(0., 0., ui.w, ui.h, if c.contrast { (0, 0, 0) } else { INK }, alpha);
                emblem(ui, alpha);
            }
            if c.stats && self.fps > 0. {
                ui.round(10., 10., 196., 32., 9., INK, 225);
                ui.text(&format!("{:.1} FPS    {:.1} ms", self.fps, 1000. / self.fps), 20., 15., 15., CYAN);
            }
            if let Some((_, message)) = self.note.as_ref().filter(|n| n.0.elapsed() < NOTE) {
                ui.toast(message);
            }
        }
        (action, view.unwrap_or_default())
    }
}

// A live context can produce seconds of silence while a game loads. The
// device already plays silence (or the boot chime) during that time. Prime
// the game queue with the first complete batch containing a signal. Once
// playing, even a wholly silent batch is part of the game's timeline.
fn preroll(started: bool, audio: &[u8]) -> bool {
    !started && audio.as_chunks::<4>().0.iter().all(|&s| f32::from_le_bytes(s) == 0.)
}

/// A game's sound is its own arithmetic: what is not a number is silence,
/// and nothing is louder than full scale.
fn limit(audio: &mut [u8]) {
    for sample in audio.as_chunks_mut::<4>().0 {
        let f = f32::from_le_bytes(*sample);
        *sample = if f.is_finite() { f.clamp(-1., 1.) } else { 0. }.to_le_bytes();
    }
}

// Apply mono at the speaker output. Leave the game's stereo graph intact.

#[cfg(test)]
#[test]
fn sound_is_limited_before_the_speakers() {
    let mut audio: Vec<u8> = [0.25f32, -0.5, 1000., -1e30, f32::NAN, f32::INFINITY, f32::NEG_INFINITY].iter().flat_map(|v| v.to_le_bytes()).collect();
    limit(&mut audio);
    let out: Vec<f32> = audio.as_chunks::<4>().0.iter().map(|s| f32::from_le_bytes(*s)).collect();
    assert_eq!(out, [0.25, -0.5, 1., -1., 0., 0., 0.]);
}

fn mix_mono(audio: &mut [u8]) {
    for [l, r] in audio.as_chunks_mut::<4>().0.as_chunks_mut::<2>().0 {
        let m = (f32::from_le_bytes(*l) * 0.5 + f32::from_le_bytes(*r) * 0.5).to_le_bytes();
        *l = m;
        *r = m;
    }
}

fn present(ui: &mut Ui, sound: Option<&mut Sound>) -> Result<()> {
    ensure!(ui.canvas.present(), "presenting the display: {}", sdl3::get_error());
    if let Some(output) = sound {
        output.presented(ui);
    }
    Ok(())
}

/// A cartridge being read and checked, on a thread of its own: the
/// console's mark is on the screen meanwhile.
struct Opening {
    /// How far the opening is, and the bar that shows it.
    launching: std::sync::Arc<crate::sandbox::Launching>,
    bar: launch::Bar,
    session: crossbeam_channel::Receiver<Result<Session>>,
    wanted: std::sync::Arc<std::sync::atomic::AtomicBool>,
    approval: Option<Session>,
    nav: Nav,
    path: PathBuf,
    expected: Option<String>,
    share: bool,
    title: String,
}
impl Drop for Opening {
    fn drop(&mut self) {
        self.wanted.store(false, std::sync::atomic::Ordering::Release);
        if let Ok(Ok(session)) = self.session.try_recv() {
            session.discard();
        }
    }
}
impl Opening {
    fn new(path: &Path, expected: Option<&str>, share: bool, title: &str) -> Self {
        // One thread opens every game, and lasts as long as the console:
        // on Linux a game's process is ended when the thread that started
        // it ends (PR_SET_PDEATHSIG), so it is not a thread for each.
        type Job = (PathBuf, std::sync::Arc<std::sync::atomic::AtomicBool>, std::sync::Arc<crate::sandbox::Launching>, crossbeam_channel::Sender<Result<Session>>);
        static OPENER: std::sync::LazyLock<crossbeam_channel::Sender<Job>> = std::sync::LazyLock::new(|| {
            let (jobs, rx) = crossbeam_channel::unbounded::<Job>();
            std::thread::spawn(move || {
                for (file, wanted, launching, tx) in rx {
                    let current = || wanted.load(std::sync::atomic::Ordering::Acquire);
                    if current() {
                        let _ = tx.send(Session::open_tracked(&file, launching, current));
                    }
                }
            });
            jobs
        });
        let (tx, session) = crossbeam_channel::bounded(1);
        let wanted = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        let launching = std::sync::Arc::<crate::sandbox::Launching>::default();
        let _ = OPENER.send((path.to_owned(), wanted.clone(), launching.clone(), tx));
        Self {
            launching,
            bar: launch::Bar::default(),
            wanted,
            session,
            approval: None,
            nav: Nav::default(),
            path: path.into(),
            expected: expected.map(Into::into),
            share,
            title: title.into(),
        }
    }
}
/// A line of the console's in the system's language: for what is said
/// before the player's own choice of language can be read.
pub fn said(key: &str) -> String {
    let strings: Strings = serde_json::from_str(include_str!("../assets/locales.json")).unwrap_or_default();
    let locale = preferred(&LOCALES).unwrap_or("en");
    strings.get(locale).and_then(|t| t.get(key)).cloned().unwrap_or_else(|| key.into())
}
/// A fault the player has already been shown, on the way out.
#[derive(Debug)]
pub struct Seen(String);
impl std::fmt::Display for Seen {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Seen {}
/// A game that a fault stopped: what there is to say of it, and what is
/// needed to start it again.
struct Stopped {
    message: String,
    path: PathBuf,
    digest: Option<String>,
    title: String,
    /// It had started: it did not fail to.
    started: bool,
    nav: Nav,
}
impl Stopped {
    /// Also kept as a file, for whoever made the game: the last five are.
    fn new(root: &Path, message: String, path: &Path, digest: Option<&str>, title: &str, driver: Option<&str>, started: bool) -> Self {
        let dir = root.join("reports");
        let text = format!("{title}\nsha256 {}\nZeus 2 {}\n{}\n\n{message}\n", digest.unwrap_or("?"), env!("CARGO_PKG_VERSION"), driver.unwrap_or("?"));
        if !message.is_empty() && let Err(e) = save_report(&dir, &text) {
            eprintln!("zeus2: could not save the game report: {e}");
        }
        Self { message, path: path.into(), digest: digest.map(Into::into), title: title.into(), started, nav: Nav::default() }
    }
}

fn save_report(dir: &Path, text: &str) -> std::io::Result<()> {
    use std::{fs, io::{Read, Write}};
    const HEADER: &[u8] = b"Zeus 2 game report\n";
    fs::create_dir_all(dir)?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let mut file = fs::File::create_new(dir.join(format!("zeus2-{now:020}.txt")))?;
    file.write_all(HEADER)?;
    file.write_all(text.as_bytes())?;
    drop(file);

    // Players may have put their own notes or logs beside the reports.
    let mut reports = Vec::new();
    for entry in fs::read_dir(dir)?.flatten() {
        let name = entry.file_name();
        let Some(stamp) = name.to_str().and_then(|n| n.strip_prefix("zeus2-")).and_then(|n| n.strip_suffix(".txt")) else { continue };
        if stamp.len() != 20 || !stamp.bytes().all(|c| c.is_ascii_digit()) || !entry.file_type().is_ok_and(|t| t.is_file()) {
            continue;
        }
        let mut header = [0; HEADER.len()];
        if fs::File::open(entry.path()).and_then(|mut f| f.read_exact(&mut header)).is_ok() && header == HEADER {
            reports.push(entry.path());
        }
    }
    reports.sort();
    for path in reports.iter().rev().skip(5) {
        let _ = fs::remove_file(path);
    }
    Ok(())
}
/// The console's mark while a game is made ready, and under it how far
/// along the launch is, of 1 (`launch::Bar`). There are no words.
fn splash(ui: &mut Ui, progress: f32) {
    emblem(ui, 255);
    let (w, x, y) = (280., ui.w / 2. - 140., ui.h * 0.75);
    // The whole of the way is seen with high contrast too, where a panel is black.
    let track = if ui.contrast { ui.dim() } else { ui.panel() };
    ui.round(x, y, w, 6., 3., track, 255);
    // Its rounded end needs the room of its own height.
    let filled = w * progress.clamp(0., 1.);
    if filled >= 6. {
        ui.round(x, y, filled, 6., 3., CYAN, 255);
    }
}

fn emblem(ui: &mut Ui, alpha: u8) {
    let side = ui.h * 0.29;
    ui.glow(ui.w / 2., ui.h * 0.4, side * 3.4, side * 2.8, CYAN, alpha / 3);
    ui.logo(ui.h * 0.4 - side / 2., side, alpha);
}

fn authorize(
    session: &Session,
    expected: Option<&str>,
    share: bool,
    settings: &mut Settings,
    root: &Path,
    bench: &Bench,
) -> Result<()> {
    ensure!(expected.is_none_or(|hash| hash == session.digest), "cartridge changed, rescan the library");
    let p = settings.active();
    p.reset_day();
    ensure!(p.can_play(&session.manifest), "profile restricted");
    let changed = p.changed(&session.manifest.id, &session.digest);
    if !crate::replay::playing() && !bench.dev_saves && !(bench.watch && changed) {
        if share && changed {
            settings.approve_shared(root, &session.manifest.id, &session.digest)?;
        } else {
            p.launch(&session.manifest.id, &session.digest, false);
            settings.save(root)?;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn start(
    mut session: Session,
    path: &Path,
    expected: Option<&str>,
    share: bool,
    settings: &mut Settings,
    root: &Path,
    ui: &mut Ui,
    bench: &Bench,
    preview: bool,
) -> Result<Player> {
    if preview {
        ensure!(
            expected == Some(&session.digest) && settings.player().can_play(&session.manifest),
            "preview no longer available"
        );
    } else {
        authorize(&session, expected, share, settings, root, bench)?;
    }
    let mut launch = settings.launch_options(&session.manifest, ui.scaler.simulated.or_else(|| ui.canvas.output_size().ok()).unwrap_or_default());
    let resize = scale::Resize::new(launch.width, launch.height);
    let scaling = session.manifest.scaling;
    launch.live = true;
    launch.software_gpu = bench.software_gpu;
    launch.share = ui.gpu.map(|g| g.uuid);
    launch.layout = crate::input::layout();
    let store = settings.play_store(root, &session.digest, &session.manifest.id, bench.dev_saves);
    if preview {
        session.preview(store, settings.player().changed(&session.manifest.id, &session.digest), launch)?;
    } else {
        session.start(store, launch)?;
    }
    ui.forget();
    ui.scaler.fallbacks = 0;
    ui.scaler.last_viewport = None;
    let (start, path) = (Instant::now(), path.into());
    Ok(Player {
        layouts: settings.layouts(),
        debug_time: crate::developer::stopped_time(),
        stats: Stats::default(),
        size: (0, 0),
        session,
        path,
        resize,
        scaling,
        start,
        pending: None,
        draining: false,
        end: None,
        ending: None,
        blocked: false,
        last_picture: 0,
        released: 0,
        paused: None,
        sent_hidden: false,
        input_hidden: false,
        sequence: 0,
        next_tick: 0,
        pressed: input::Pressed::default(),
        pointer_lock: false,
        locked: false,
        lock_id: 0,
        commands: Default::default(),
        keyboard: Default::default(),
        sensors: 0,
        gestures: Default::default(),
        playtime: Default::default(),
        preview,
        preview_time: Duration::ZERO,
        gain: if preview { 0. } else { 1. },
        target_gain: if preview { preview::QUIET } else { 1. },
        next: start,
        fps: 0.,
        last: None,
        shown: None,
        sounded: false,
        shoot: false,
        note: None,
        bar: launch::Bar::default(),
    })
}

/// The first of the system's languages the console has, if any.
fn preferred(have: &[(&'static str, &'static str)]) -> Option<&'static str> {
    use sdl3::sys::{locale::SDL_GetPreferredLocales, stdinc::SDL_free};
    let mut count = 0;
    // SAFETY: SDL gives an array of `count` locales, or null, to be freed once.
    let list = unsafe { SDL_GetPreferredLocales(&mut count) };
    if list.is_null() {
        return None;
    }
    let text = |s: *const std::ffi::c_char| (!s.is_null()).then(|| unsafe { std::ffi::CStr::from_ptr(s) }.to_string_lossy().into_owned());
    // SAFETY: `count` valid pointers, each to a locale that outlives the array.
    let wanted: Vec<_> = (0..count as usize).filter_map(|i| unsafe { (*list.add(i)).as_ref() }).map(|l| (text(l.language).unwrap_or_default(), text(l.country))).collect();
    // SAFETY: the array is SDL's allocation, used no more.
    unsafe { SDL_free(list.cast()) };
    wanted.iter().find_map(|(language, country)| locale_for(language, country.as_deref(), have))
}
/// The console's language for a system's: Chinese only as it is written
/// in the simplified script, which Taiwan, Hong Kong and Macau do not use.
fn locale_for(language: &str, country: Option<&str>, have: &[(&'static str, &'static str)]) -> Option<&'static str> {
    if language == "zh" && matches!(country, Some("TW" | "HK" | "MO")) {
        return None;
    }
    have.iter().map(|l| l.0).find(|id| id.split('-').next() == Some(language))
}

const STEPS: [(&str, u32); 10] = [("up", 1 << 12), ("down", 1 << 13), ("left", 1 << 14), ("right", 1 << 15), ("ok", 1), ("back", 2), ("search", 4), ("more", 8), ("lb", 1 << 4), ("rb", 1 << 5)];

/// The buttons held on any controller, as bits in the web's standard
/// order; a left stick pushed over counts as the D-pad.
fn held(pads: &[u8]) -> u32 {
    let mut bits = 0;
    for r in pads.chunks_exact(input::GAMEPAD_BYTES) {
        for b in 0..17 {
            bits |= u32::from(r[112 + b * 16]) << b
        }
        let axis = |n: usize| f64::from_le_bytes(r[80 + n * 8..88 + n * 8].try_into().unwrap());
        for (n, edge, bit) in [(1, -0.5, 12), (1, 0.5, 13), (0, -0.5, 14), (0, 0.5, 15)] {
            bits |= u32::from(axis(n) * edge > 0.25) << bit
        }
    }
    bits
}

// Let both a normal close and a failed frame return through the same
// worker shutdown and playtime accounting path.
fn until_closed(mut frame: impl FnMut() -> Result<bool>) -> Result<()> {
    while frame()? {}
    Ok(())
}

/// The launcher, or with `cart` just that cartridge. `script` is a test
/// aid: words played as if a player pressed them, a moment apart —
/// `up down left right ok back more search lb rb pause f11`, `type:TEXT`,
/// `hover:X,Y`, `spectate`, `click:X,Y` (layout units), `wait:MS`, and `shot:NAME`, which writes the
/// window to `shots/NAME.png` in the data folder. `resize:WIDTHxHEIGHT` changes the
/// window size. The launcher closes at the end.
pub fn run(cart: Option<PathBuf>, mut roots: Vec<PathBuf>, script: Option<String>, root: PathBuf, mut settings: Settings, bench: Bench, report: &mut serde_json::Value) -> Result<()> {
    input::hints();
    let sdl = sdl3::init()?;
    let video = sdl.video()?;
    #[cfg(target_os = "macos")]
    if video.current_video_driver() == "cocoa" {
        // The UI thread samples devices between presents. Give it priority
        // over the game's CPU ranks during parallel asset loading.
        unsafe extern "C" {
            fn pthread_set_qos_class_self_np(class: u32, priority: i32) -> i32;
        }
        // SAFETY: QOS_CLASS_USER_INTERACTIVE applies to this thread only.
        unsafe { pthread_set_qos_class_self_np(0x21, 0); }
        if let Err(e) = video.vulkan_load_library(zeus_gpu::share::loader()) {
            eprintln!("zeus2: Vulkan loader unavailable: {e}");
        }
    }
    // Both shared and copied pictures use a Vulkan swapchain. The library
    // and settings remain available even on a machine without Vulkan.
    let build = |vulkan| {
        let mut w = video.window("Zeus 2", 1280, 720);
        w.high_pixel_density().resizable();
        if vulkan {
            w.vulkan();
        }
        w.build()
    };
    let mut gpu = None;
    // Copy mode changes the cartridge transport only. Keep Vulkan's
    // display fence and asynchronous screenshot path for either transport.
    let canvas = match build(true) {
        Ok(window) => match crate::vulkan::Gpu::new().and_then(|g| Ok((g.renderer(window.raw())?, g))) {
            // SAFETY: the renderer is this window's, just made.
            Ok((renderer, g)) => {
                gpu = Some(g);
                unsafe { sdl3::render::Canvas::from_window_and_renderer(window, renderer) }
            }
            Err(e) => {
                eprintln!("zeus2: using copied pictures: {e:#}");
                match sdl3::render::create_renderer(window, Some(c"vulkan")) {
                    Ok(canvas) => canvas,
                    Err(e) => {
                        eprintln!("zeus2: Vulkan presentation unavailable: {e}");
                        build(false)?.into_canvas()
                    }
                }
            }
        },
        _ => build(false)?.into_canvas(),
    };
    // Text is asked of the system only while a field is typed into: asked
    // for always, some systems keep their own keyboard or an input method up.
    let mut texting = false;
    let creator = canvas.texture_creator();
    // Software VSync is an uninterruptible SDL sleep. Use our timer there.
    // SAFETY: canvas owns a valid renderer and its static driver name.
    let renderer = unsafe {
        std::ffi::CStr::from_ptr(sdl3::sys::render::SDL_GetRendererName(canvas.raw()))
    };
    let vulkan = renderer == c"vulkan";
    let software = renderer == c"software";
    let test_display = software && video.current_video_driver() == "dummy";
    let mut synced = false;
    let mut ui = Ui::new(canvas, &creator, gpu.as_ref().filter(|_| !bench.copy));
    let mut captures = Captures::new(vulkan)?;
    let mut input = Input::new(&sdl)?;
    let mut pump = sdl.event_pump()?;
    let mut sound = Sound::open(&sdl, settings.console)
        .inspect_err(|e| eprintln!("zeus2: audio device unavailable: {e:#}")).ok();
    let strings: Strings = serde_json::from_str(include_str!("../assets/locales.json"))?;
    ensure!(strings.contains_key(&settings.locale), "unsupported language");
    if settings.fresh {
        // A new console speaks the language of the system it is on.
        if let Some(locale) = preferred(&ui.locales) {
            settings.locale = locale.into();
            settings.active().name = format!("{} 1", strings[locale]["player"]);
        }
    }
    #[cfg(target_os = "macos")]
    let mut files = crate::macos::Menu::new();
    #[cfg(target_os = "macos")]
    let finder = crate::macos::desktop();
    #[cfg(not(target_os = "macos"))]
    let finder = false;
    if roots.is_empty() && !finder {
        roots.push(std::env::current_dir()?);
        roots.push(std::env::current_exe()?.parent().unwrap().to_owned());
    }
    let mut script = script.map(|s| (s.split_whitespace().map(String::from).collect::<std::collections::VecDeque<_>>(), Instant::now()));
    let (mut drives, mut library) = (vec![], library::remembered(&root));
    let mut problems = vec![];
    let mut gamepad_hints = input.has_gamepad();
    let mut prompts = input.prompts(None).unwrap_or(input::labels(sdl3::gamepad::GamepadType::Unknown));
    let mut menu = Menu::default();
    let mut preview = Preview::default();
    let mut departing: Option<Instant> = None;
    let mut notice = None;
    let mut swallow = false;
    let mut focused = true;
    let mut mouse = None::<(f32, f32)>;
    let mut player = None::<Player>;
    let mut stopped = None::<Stopped>;
    // The shelf scans and accepts input during the boot mark. A direct
    // cartridge launch already shows the two marks on its loading screen.
    let mut boot = cart.is_none().then(Instant::now);
    let mut opening = cart.as_ref().map(|path| Opening::new(path, None, false, ""));
    let mut watch = cart.as_ref().filter(|_| bench.watch).map(|path| Watch::new(path));
    let mut refresh = Instant::now();
    let mut scanning = None::<crossbeam_channel::Receiver<(Vec<PathBuf>, library::Scan)>>;
    let (mut applied, mut saved) = (None, String::new());
    let mut view = View::default();
    let (mut buttons, mut repeat) = (0, Instant::now());
    // When the mouse last did anything: its pointer is shown a while after.
    let mut pointed = None::<Instant>;
    // The fingers on a touch screen: where each is, and whether it has moved.
    let mut fingers = Vec::<(u64, f32, f32, bool)>::new();
    let mut desktop = None::<crate::display::Desktop>;
    let mut redisplay = false;
    // F11 goes back to whichever full screen the player last chose.
    let mut last_fullscreen = 2;
    // A measured or scripted run of one cartridge ends at a fault; a
    // player's is shown why the game stopped.
    let measured = bench.seconds.is_some() || bench.collect || script.is_some();
    let run = until_closed(|| {
        let c = settings.console;
        ui.scaler.simulated = if bench.benchmark_1080p { None } else { bench.display_size.or(c.simulated()) };
        // All SDL video, touch, pen and controller calls stay on this thread.
        // Deliver events to the game at the sample boundary. Keep a copy for
        // the shell's next draw (menus, focus, shortcuts and gestures).
        let mut deferred = Vec::new();
        let mut reserved = false;
        let mut gesture = false;
        let mut early_error = None;
        let mut waited = false;
        let mut closing = false;
        let deadline = Instant::now() + Duration::from_millis(20);
        loop {
            if let Some(p) = &mut player && early_error.is_none() {
                early_error = p.feed_audio(sound.as_ref(), c).err();
            }
            let delay = player.as_ref().filter(|_| !reserved && !gesture && early_error.is_none()).map_or(Duration::MAX, Player::input_delay);
            // A fence can fire just before Metal starts waiting for a new
            // drawable. Bound this polling slice while sampling a game.
            let slice = if cfg!(target_os = "macos") && delay != Duration::MAX { 1 } else { 4 };
            let timeout = delay.min(Duration::from_millis(slice));
            // SAFETY: no renderer calls between present and successful acquisition.
            let ready = unsafe { Zeus_SDLReady(ui.canvas.raw(), timeout.as_nanos() as u64) };
            ensure!(ready >= 0, "acquiring the display: {}", sdl3::get_error());
            if ready == 0 && delay == Duration::MAX {
                // Let a minimized or obscured window receive restore events.
                // They are kept for the next draw, as the sampled ones are.
                for e in pump.poll_iter() {
                    input.event(&e, view);
                    closing |= matches!(e, Event::Quit { .. });
                    deferred.push(e);
                }
            }
            // A window that cannot be drawn can still be closed. Nothing
            // is drawn on the way out: the game has its final turn below.
            if ready == 0 && closing {
                return Ok(false);
            }
            if ready > 0 {
                let Some(p) = &mut player else { break };
                if p.paused.is_some()
                    || crate::developer::paused()
                    || p.size.0 == 0
                    || reserved
                    || gesture
                    || early_error.is_some()
                {
                    break;
                }
                let now = Instant::now();
                if now >= deadline { break }
                waited = true;
                let most = p.input_delay().min(deadline - now);
                if p.pending.is_some() {
                    if p.session.wait(most) { break }
                } else {
                    if now >= p.next { break }
                    std::thread::sleep(most.min(p.next - now));
                }
            }
            if let Some(p) = &mut player
                && !crate::developer::paused()
                && !crate::replay::playing()
                && !reserved
                && !gesture
                && early_error.is_none()
                && p.input_delay().is_zero()
            {
                for e in pump.poll_iter() {
                    input.event(&e, view);
                    closing |= matches!(e, Event::Quit { .. });
                    reserved |= matches!(e, Event::Quit { .. }
                        | Event::KeyDown { keycode: Some(Keycode::Escape), .. }
                        | Event::Window { win_event: WindowEvent::Minimized | WindowEvent::FocusLost, .. });
                    deferred.push(e);
                }
                let pads = input.gamepads(p.elapsed().as_secs_f64() * 1000.);
                gesture = p.gestures.poll(&pads, Instant::now(), true);
                reserved |= input.lost;
                if !gesture && !reserved {
                    early_error = p.sample(&mut input, &pads).err();
                }
            }
        }
        captures.collect(&ui)?;
        while let Some(result) = captures.poll() {
            let message = match result {
                Ok(path) if script.is_some() && path.parent() == Some(root.join("shots").as_path()) => continue,
                Ok(path) => format!("{} \u{2014} {}", strings[&settings.locale]["shotSaved"], path.display()),
                Err(e) => format!("{} ({e:#})", strings[&settings.locale]["shotFailed"]),
            };
            if let Some(p) = &mut player { p.notify(message) } else { notice = Some((Instant::now(), message)) }
        }
        // A display plugged in or reset mid-game has a mode of its own: full
        // screen asks for the console's again, unless it still has it.
        if std::mem::take(&mut redisplay) && (c.mode >= 2 || bench.fullscreen)
            && (crate::display::incompatible(ui.canvas.window())
                || crate::display::asked(&video) && !desktop.as_ref().is_some_and(|d| d.current()))
        {
            applied = None
        }
        if applied != Some(c) {
            let window = ui.canvas.window_mut();
            if applied.is_none_or(|old: Console| old.mode != c.mode || old.resolution != c.resolution) {
                // A display that refuses is no reason to end the console, or
                // a game with it: the window stays as it was and says so.
                let changed = (|| -> Result<(), String> {
                    if c.mode >= 2 || bench.fullscreen {
                        desktop = None;
                        // Clear stale exclusive modes even if the new display query fails.
                        window.set_display_mode(None).map_err(|e| e.to_string())?;
                        if c.mode != 3 {
                            // A display that will not change its mode still shows the game, scaled.
                            desktop = crate::display::enter(&video, window).unwrap_or_else(|e| {
                                eprintln!("zeus2: keeping the desktop's display mode: {e:#}");
                                None
                            })
                        }
                        #[cfg(target_os = "macos")]
                        if bench.benchmark_1080p {
                            // AppKit centers a size-limited fullscreen content view.
                            // Restrict the benchmark drawable, never the monitor's aspect.
                            let (w, h) = crate::display::SIZE;
                            let density = window.pixel_density();
                            window.set_maximum_size((w as f32 / density).round() as u32, (h as f32 / density).round() as u32)
                                .map_err(|e| e.to_string())?;
                        }
                        window.set_fullscreen(true).map_err(|e| e.to_string())?;
                        // Cocoa enters a fullscreen Space asynchronously. Read the
                        // final drawable size before the cartridge configures its scene.
                        #[cfg(target_os = "macos")]
                        if !window.sync() {
                            return Err(sdl3::get_error().to_string());
                        }
                    } else {
                        window.set_fullscreen(false).map_err(|e| e.to_string())?;
                        desktop = None;
                        window.set_bordered(c.mode == 0);
                        let (w, h) = library::RESOLUTIONS[c.resolution];
                        let (w, h) = (w.max(960), h.max(540));
                        // A picture larger than the desktop is shown in a window that fits it.
                        let room = window.get_display().and_then(|d| d.get_usable_bounds()).map_or((w, h), |b| (b.width(), b.height()));
                        let (w, h) = library::fit((w, h), room);
                        window.set_size(w, h).map_err(|e| e.to_string())?;
                    }
                    Ok(())
                })();
                if let Err(e) = changed {
                    eprintln!("zeus2: the display mode stays as it was: {e}");
                    menu.message = format!("{} ({e})", strings[&settings.locale]["modeFailed"]);
                    if c.mode != 0 {
                        desktop = None;
                        settings.console.mode = 0;
                    }
                }
            }
            // SDL can simulate VSync on unsupported backends. Only our Vulkan
            // renderer enforces FIFO on every actual swapchain creation.
            // SAFETY: the canvas and renderer remain on the window thread.
            synced = vulkan && unsafe { sdl3::sys::render::SDL_SetRenderVSync(ui.canvas.raw(), 1) };
            if player.is_some() && !synced && !test_display {
                early_error = Some(anyhow::anyhow!("{}", strings[&settings.locale]["fifoRequired"]));
            }
            input.deadzone = c.deadzone;
            if !c.vibration && applied.is_none_or(|old| old.vibration) {
                input.stop_vibration();
            }
            if let Some(output) = &sound && let Err(e) = output.set_volume(c) {
                eprintln!("zeus2: sound unavailable: {e}");
                sound = None;
            }
            applied = Some(c)
        }
        if c.mode >= 2 { last_fullscreen = c.mode }
        let other = if c.mode >= 2 { 0 } else { last_fullscreen };
        if !ui.locales.iter().any(|(id, _)| *id == settings.locale) {
            settings.locale = "en".into();
        }
        // Only foreground play owns the display preference. The shelf keeps
        // its default through previews, including Spectate, until takeover.
        let double = player.as_ref().is_some_and(|p| p.session.manifest.buffering == Buffering::Double);
        // SAFETY: back on the renderer's thread after acquisition and capture
        // collection, before queueing any draws for this frame.
        unsafe { Zeus_SDLSetDoubleBuffered(ui.canvas.raw(), double) };
        ui.begin(&c, settings.locale == "ja");
        let mut keys = Keys::default();
        let (mut quit, mut shot, mut toggled, mut snap, mut away) = (false, false, gesture, None, false);
        // SDL has the pointer in window points.
        let points = ui.canvas.window().pixel_density() / ui.u;
        let mut activity = false;
        let delivered = deferred.len();
        for (i, e) in deferred.into_iter().chain(pump.poll_iter()).enumerate() {
            if i >= delivered {
                input.event(&e, view)
            }
            activity |= matches!(
                e,
                Event::KeyDown { .. }
                    | Event::MouseButtonDown { .. }
                    | Event::FingerDown { .. }
                    | Event::PenDown { .. }
                    | Event::MouseWheel { .. }
            );
            if matches!(
                e,
                Event::KeyDown { .. } | Event::MouseButtonDown { .. } | Event::FingerDown { .. } | Event::PenDown { .. }
            ) {
                gamepad_hints = false;
            }
            if matches!(e, Event::MouseMotion { .. } | Event::MouseButtonDown { .. } | Event::MouseWheel { .. }) {
                pointed = Some(Instant::now());
            }
            match e {
                #[cfg(target_os = "macos")]
                Event::DropFile { ref filename, .. } if finder => {
                    let path = PathBuf::from(filename);
                    if path.extension().is_some_and(|s| s.eq_ignore_ascii_case("zcart")) {
                        files.open = Some(path);
                    }
                }
                Event::Quit { .. } => quit = true,
                Event::KeyDown { keycode: Some(Keycode::F11), repeat: false, .. } => settings.console.mode = other,
                Event::KeyDown { keycode: Some(Keycode::Return), keymod, repeat: false, .. } if keymod.intersects(Mod::LALTMOD | Mod::RALTMOD) => settings.console.mode = other,
                Event::KeyDown { keycode: Some(Keycode::F12), repeat: false, .. } => shot = true,
                Event::KeyDown { keycode: Some(Keycode::Escape), repeat: false, .. } if player.is_some() => toggled = true,
                Event::KeyDown { keycode: Some(k), repeat, .. } => keys.key(k, repeat),
                Event::TextInput { text, .. } => ui.typed += &text,
                Event::MouseMotion { x, y, xrel, yrel, .. } if xrel != 0. || yrel != 0. => {
                    if mouse.is_none_or(|(a, b)| (x - a).hypot(y - b) >= 3.) {
                        mouse = Some((x, y));
                        ui.hover = Some((x * points, y * points));
                        activity = true;
                    }
                }
                Event::MouseButtonDown { mouse_btn: MouseButton::Left, x, y, .. } => ui.click = Some((x * points, y * points)),
                // A finger that moves scrolls what is under it, as the wheel
                // does; one that is lifted where it was put down is the press.
                // Three at once ask for the console's menu: a touch screen
                // has no Guide button.
                Event::FingerDown { finger_id, x, y, .. } => {
                    fingers.retain(|f| f.0 != finger_id);
                    fingers.push((finger_id, x * ui.w, y * ui.h, false));
                    if fingers.len() == 3 && player.as_ref().is_some_and(|p| p.paused.is_none()) {
                        toggled = true;
                    }
                }
                Event::FingerMotion { finger_id, x, y, .. } => {
                    let many = fingers.len() > 1;
                    if let Some(f) = fingers.iter_mut().find(|f| f.0 == finger_id) {
                        let (px, py) = (x * ui.w, y * ui.h);
                        if !f.3 && (px - f.1).hypot(py - f.2) > 14. {
                            f.3 = true;
                        }
                        if f.3 && !many {
                            activity = true;
                            ui.swipe += px - f.1;
                            ui.wheel = (px, py, ui.wheel.2 + (py - f.2) / 54.);
                            (f.1, f.2) = (px, py);
                        }
                    }
                }
                Event::FingerUp { finger_id, .. } | Event::FingerCanceled { finger_id, .. } => {
                    let lifted = matches!(e, Event::FingerUp { .. });
                    if let Some(at) = fingers.iter().position(|f| f.0 == finger_id) {
                        let f = fingers.remove(at);
                        if lifted && !f.3 && fingers.is_empty() {
                            ui.click = Some((f.1, f.2));
                        }
                    }
                }
                // A pen is no mouse to SDL here (`input::hints`): its touch is the press.
                Event::PenDown { x, y, .. } => ui.click = Some((x * points, y * points)),
                Event::MouseWheel { x, y, mouse_x, mouse_y, .. } => {
                    let delta = if menu.browsing() && x.abs() > y.abs() { -x } else { y };
                    ui.wheel = (mouse_x * points, mouse_y * points, ui.wheel.2 + delta);
                }
                // (A Wayland compositor may say so of a window it has not shown yet.)
                Event::Window { win_event: WindowEvent::Minimized | WindowEvent::FocusLost, .. } => {
                    away = true;
                    focused = false;
                }
                Event::Window { win_event: WindowEvent::FocusGained, .. } => focused = true,
                Event::Display { .. } | Event::Window { win_event: WindowEvent::DisplayChanged(_), .. } => redisplay = true,
                _ => {}
            }
        }
        #[cfg(target_os = "macos")]
        let switching = {
            if files.poll(&mut roots, &root, &settings, player.is_none() && opening.is_none(), &mut refresh)? {
                return Ok(false);
            }
            if player.is_none() && let Some(path) = files.open.take() {
                preview.clear(sound.as_ref());
                preview.release(&mut ui);
                stopped = None;
                opening = Some(Opening::new(&path, None, false, ""));
                input.silence();
            }
            files.open.is_some()
        };
        #[cfg(not(target_os = "macos"))]
        let switching = false;
        let rebuilt = opening.is_none() && watch.as_mut().is_some_and(Watch::rebuilt);
        // A player who has looked away, or whose controller has gone, finds the game waiting.
        if std::mem::take(&mut input.lost) | away
            && script.is_none()
            && bench.seconds.is_none()
            && let Some(p) = &mut player
            && p.stats.startup.is_some()
        {
            p.pause(&mut input, sound.as_ref())
        }
        // Controllers are read as the game would read them. A direction held repeats.
        let pads = input.gamepads(player.as_ref().map_or(0., |p| p.elapsed().as_secs_f64() * 1000.));
        let (now, bits) = (Instant::now(), held(&pads));
        let mut fresh = bits & !buttons;
        if fresh != 0 {
            gamepad_hints = true;
            prompts = input.prompts(Some(&pads)).unwrap_or(prompts);
        } else if !input.has_gamepad() {
            gamepad_hints = false;
        }
        if (bits ^ buttons) & 0xf000 != 0 {
            repeat = now + Duration::from_millis(400)
        } else if bits & 0xf000 != 0 && now >= repeat {
            fresh |= bits & 0xf000;
            repeat = now + Duration::from_millis(90)
        }
        buttons = bits;
        keys.0 |= fresh & 0xf23f;
        // The on-screen keyboard uses controller buttons only. A short Start
        // is known on release, once it cannot turn into a pause gesture.
        let mut pad = Keys(fresh & 0xf03f);
        if let Some(p) = &mut player {
            toggled |= p.gestures.poll(&pads, now, p.paused.is_none());
            if p.typing() && p.gestures.keyboard_start() {
                pad.0 |= draw::START;
            }
            // In the menu Start is the way back to the game, as it was the way in.
            toggled |= p.paused.is_some() && fresh & draw::START != 0 && bits & 1 << 8 == 0;
        }
        if let Some((steps, due)) = &mut script
            && now >= *due
        {
            let Some(step) = steps.pop_front() else { return Ok(false) };
            *due = now + Duration::from_millis(150);
            match step.split_once(':').unwrap_or((&step, "")) {
                ("pause", _) => toggled = true,
                ("f11", _) => settings.console.mode = other,
                ("f12", _) => shot = true,
                ("type", text) => ui.typed += text,
                ("wait", ms) => *due = now + Duration::from_millis(ms.parse()?),
                ("resize", size) => {
                    let (w, h) = size.split_once('x').context("resize:WIDTHxHEIGHT")?;
                    ui.canvas.window_mut().set_size(w.parse()?, h.parse()?)?;
                }
                ("shot", name) => snap = Some(root.join("shots").join(format!("{name}.png"))),
                ("spectate", _) => keys.0 |= draw::WATCH,
                ("rescan", _) => keys.0 |= draw::REFRESH,
                ("hover", at) => {
                    let (x, y) = at.split_once(',').context("hover:X,Y")?;
                    ui.hover = Some((x.parse()?, y.parse()?));
                }
                ("click", at) => {
                    let (x, y) = at.split_once(',').context("click:X,Y")?;
                    ui.click = Some((x.parse()?, y.parse()?))
                }
                (name, _) => {
                    let bit = STEPS.iter().find(|s| s.0 == name).with_context(|| format!("unknown step {name}"))?.1;
                    (keys.0, pad.0) = (keys.0 | bit, pad.0 | bit)
                }
            }
        }
        if quit {
            if let Some(p) = &mut player
                && p.stats.startup.is_some()
            {
                p.draining = true;
                p.end = Some("window_close");
                p.ending.get_or_insert_with(Instant::now);
            } else {
                return Ok(false);
            }
        }
        if toggled && let Some(p) = &mut player {
            keys = Keys::default();
            if p.paused.is_some() { p.resume(&mut input) } else { p.pause(&mut input, sound.as_ref()) }
        }
        if let Some(p) = player.as_mut() {
            // A game asked for as many pictures as the display shows is paced
            // by the display, one to a refresh: a timer would drift against it.
            let hz = ui.canvas.window().get_display().and_then(|d| d.get_mode()).map_or(0., |m| m.refresh_rate);
            let fps = if software {
                let rate = if hz > 0. { hz.round() as u16 } else { 60 };
                if c.fps == 0 { rate } else { c.fps.min(rate) }
            } else if hz > 0. && f32::from(c.fps) >= hz - 1. {
                0
            } else {
                c.fps
            };
            let mut fault = None;
            p.layouts=settings.layouts();
            let mut stop = match early_error.map_or_else(|| p.advance(&mut ui, &mut input, &pads, sound.as_ref(), Console { fps, ..c }), Err) {
                Ok(finished) => finished,
                Err(e) => {
                    p.session.abort();
                    fault = Some(format!("{e:#}"));
                    true
                }
            };
            let control;
            let locale = settings.locale.clone();
            (control, view) = p.draw(
                &mut ui,
                &mut captures,
                keys,
                pad,
                &mut input,
                &strings[&settings.locale],
                &mut settings,
                &root,
                if gamepad_hints { prompts[4] } else { "Esc" },
                &locale,
            );
            // Control transfers immediately. The last view of the shelf
            // fades independently, without intercepting any game input.
            if let Some(at) = departing {
                let left = 1. - at.elapsed().as_secs_f32() / 0.18;
                if left > 0. && p.paused.is_none() && !p.typing() {
                    ui.opacity = left * left;
                    ui.live = true;
                    ui.click = None;
                    ui.hover = None;
                    ui.wheel.2 = 0.;
                    ui.swipe = 0.;
                    let shelf = menu::Library {
                        root: &root,
                        drives: &drives,
                        items: &library,
                        pads: &pads,
                        scanning: false,
                        roots: &roots,
                        problems: &problems,
                        gamepad_hints,
                        prompts,
                    };
                    menu.draw(&mut ui, &mut settings, &strings, shelf, Keys::default());
                    ui.opacity = 1.;
                } else {
                    departing = None;
                }
            }
            // The last five minutes of a day's play are counted down in the corner.
            let today = settings.player();
            let left = (u64::from(today.minutes) * 60).saturating_sub(today.seconds);
            if today.minutes > 0 && left <= 300 && p.paused.is_none() {
                ui.shade(ui.w - 86., 10., 76., 32., INK, 225);
                ui.text(&format!("{}:{:02}", left / 60, left % 60), ui.w - 72., 15., 15., AMBER);
            }
            // Start held: how long until the menu.
            let share = p.gestures.progress();
            if p.paused.is_none() && (0.25..1.).contains(&share) {
                ui.shade(ui.w / 2. - 102., 22., 204., 12., INK, 225);
                ui.fill(ui.w / 2. - 100., 24., 200. * share, 8., CYAN)
            }
            p.shoot |= shot || control == Some(Control::Shot);
            if control == Some(Control::Resume) {
                p.resume(&mut input);
            }
            let elapsed = p.play_elapsed();
            // (The time is counted in any case; only its being kept can fail.)
            if let Err(e) = p.playtime.update(&mut settings, &root, elapsed.as_secs()) {
                eprintln!("zeus2: the time played is not kept: {e:#}");
            }
            let restart = control == Some(Control::Restart) || rebuilt;
            let reason = if settings.player().expired() {
                "time_limit"
            } else if restart {
                "restart"
            } else if switching || control == Some(Control::Quit) {
                "quit"
            } else if bench.seconds.is_some_and(|s| elapsed.as_secs_f64() >= s) {
                "seconds"
            } else {
                "game_exit"
            };
            if reason != "game_exit" && p.end.is_none() {
                p.end = Some(reason);
                p.draining = true;
                p.ending.get_or_insert_with(Instant::now);
            }
            // Finish any outstanding reply, then request only completion
            // turns.
            stop |= p.draining && p.pending.is_none() && p.stats.startup.is_none();
            // A game asleep inside its frame, waiting for input or for a
            // peer, has no reply to give: paused or not, it is not waited
            // for. Stopping the session wakes it and tells it to close.
            stop |= p.ending.is_some_and(|at| at.elapsed() > END_WAIT) && p.pending.is_some_and(|asked| asked.elapsed() > END_WAIT);
            let reason = p.end.unwrap_or(reason);
            let restart = reason == "restart";
            if stop {
                // Submit the final picture before releasing its shared image.
                let tick = Instant::now();
                present(&mut ui, sound.as_mut())?;
                p.stats.presented(tick, p.play_elapsed(), ui.shown.is_some());
                let finished = player.take().unwrap();
                ui.forget();
                let driver = finished.stats.driver.clone();
                let (hash, path, title) = (finished.session.digest.clone(), finished.path.clone(), finished.session.manifest.title.clone());
                // A normal close still delivers pagehide and waits for saves.
                if let Err(e) = finished.finish(&mut settings, &root, &ui, &bench, report, reason) {
                    fault.get_or_insert_with(|| format!("{e:#}"));
                }
                let failed = fault.is_some();
                if let Some(message) = fault {
                    if cart.is_some() && watch.is_none() && measured { anyhow::bail!(message) }
                    report["error"] = message.clone().into();
                    report["end_reason"] = "failure".into();
                    stopped = Some(Stopped::new(&root, message, &path, Some(&hash), &title, driver.as_deref(), true))
                }
                input.silence();
                if let Some(output) = &sound {
                    output.clear_game();
                }
                if reason == "time_limit" && !failed {
                    // Why the game closed, for whoever was playing it.
                    menu.message = strings[&settings.locale]["timeUp"].clone();
                }
                if reason == "window_close" || reason == "seconds" && !failed {
                    return Ok(false);
                }
                if restart && !failed && !settings.player().expired() {
                    opening = Some(Opening::new(&path, watch.is_none().then_some(hash.as_str()), false, &title))
                } else if stopped.is_none() && watch.is_some() && control != Some(Control::Quit) {
                    // It closed itself: the next build starts it again.
                    stopped = Some(Stopped::new(&root, String::new(), &path, None, &title, None, true))
                } else if cart.is_some() && stopped.is_none() {
                    return Ok(false);
                }
                departing = None;
                refresh = Instant::now();
                return Ok(true);
            }
        } else if let Some(o) = &mut opening {
            // Hold the inspected snapshot, so the user's choice applies to
            // exactly the version that will receive the previous saves.
            let mut ready = if synced || test_display {
                o.session.try_recv().ok()
            } else {
                Some(Err(anyhow::anyhow!("{}", strings[&settings.locale]["fifoRequired"])))
            };
            if (cart.is_some() || finder) && !crate::replay::playing()
                && !bench.dev_saves && !bench.watch && o.expected.is_none()
                && let Some(Ok(s)) = &ready
                && settings.player().can_play(&s.manifest)
                && settings.player().changed(&s.manifest.id, &s.digest)
            {
                o.approval = ready.take().and_then(Result::ok);
            }
            if let Some(s) = &o.approval && ready.is_none() {
                let t = &strings[&settings.locale];
                let (x, bottom) = ((ui.w - 640.) / 2., ui.h - 24.);
                ui.backdrop(true);
                ui.panel_box(x - 20., 24., 680., bottom - 24.);
                o.nav.begin(&mut ui, keys, x, 44., 640., bottom - 18.);
                o.nav.label(&mut ui, s.manifest.localized(&settings.locale).0, 26., CYAN);
                o.nav.label(&mut ui, &t["saveTrust"], 17., AMBER);
                let fresh = o.nav.press(&mut ui, &t["fresh"]);
                let share = o.nav.press(&mut ui, &t["shareSaves"]);
                let cancel = o.nav.press(&mut ui, &t["cancel"]) || keys.on(draw::BACK);
                o.nav.end(&mut ui);
                if cancel { return Ok(false); }
                if fresh || share {
                    o.share = share;
                    ready = o.approval.take().map(Ok);
                }
            } else {
                o.bar.weigh(&settings.launches, o.expected.as_deref(), &o.launching);
                splash(&mut ui, o.bar.fraction(&o.launching, false, Instant::now()));
            }
            if let Some(session) = ready {
                let mut o = opening.take().unwrap();
                input.enter_game();
                match session
                    .and_then(|s| start(s, &o.path, o.expected.as_deref(), o.share, &mut settings, &root, &mut ui, &bench, false))
                {
                    Ok(mut p) => {
                        p.stats.collect = bench.collect;
                        // The bar goes on from where the opening left it.
                        p.bar = std::mem::take(&mut o.bar);
                        p.bar.weigh(&settings.launches, Some(&p.session.digest), &p.session.launching);
                        player = Some(p);
                    }
                    Err(e) if cart.is_none() || watch.is_some() || !measured => {
                        let message = format!("{e:#}");
                        *report = serde_json::json!({"end_reason":"failure", "error":message});
                        stopped = Some(Stopped::new(&root, message, &o.path, o.expected.as_deref(), &o.title, None, false))
                    }
                    Err(e) => return Err(e),
                }
            }
        } else if let Some(s) = &mut stopped {
            // Why the game stopped, and a way to try it again.
            let (t, x, bottom) = (&strings[&settings.locale], (ui.w - 640.) / 2., ui.h - 24.);
            ui.backdrop(true);
            ui.panel_box(x - 20., 24., 680., bottom - 24.);
            s.nav.begin(&mut ui, keys, x, 44., 640., bottom - 18.);
            s.nav.label(&mut ui, &s.title, 28., CYAN);
            s.nav.label(&mut ui, &t[if s.started { "stopped" } else { "launchError" }], 18., WHITE);
            let again = s.nav.press(&mut ui, &t["restart"]);
            let back = s.nav.press(&mut ui, &t["back"]) || keys.on(draw::BACK);
            s.nav.label(&mut ui, &s.message, 14., AMBER);
            s.nav.end(&mut ui);
            if again || rebuilt {
                opening = Some(Opening::new(&s.path, s.digest.as_deref().filter(|_| watch.is_none()), false, &s.title))
            } else if back && cart.is_some() {
                // The run of one cartridge still ends as a failure.
                return if watch.is_some() || s.message.is_empty() { Ok(false) } else { Err(Seen(std::mem::take(&mut s.message)).into()) };
            }
            if again || back || rebuilt {
                stopped = None
            }
        } else {
            settings.active().reset_day();
            if let Some((d, scan)) = scanning.as_ref().and_then(|rx| rx.try_recv().ok()) {
                scanning = None;
                let items = scan.items;
                problems = scan.problems;
                if d != drives || library.iter().map(|g| (&g.path, &g.digest)).ne(items.iter().map(|g| (&g.path, &g.digest))) {
                    preview.clear(sound.as_ref());
                    menu.settle()
                }
                (drives, library) = (d, items);
                refresh = Instant::now() + Duration::from_secs(10);
            }
            if refresh <= Instant::now() && scanning.is_none() {
                let (tx, rx) = crossbeam_channel::bounded(1);
                scanning = Some(rx);
                let (mut dirs, previous, root) = (roots.clone(), library.clone(), root.clone());
                #[cfg(target_os = "macos")]
                let backup_folders = files.backups.clone();
                #[cfg(not(target_os = "macos"))]
                let backup_folders = Vec::new();
                std::thread::spawn(move || {
                    let disks = if finder { backup_folders } else { library::removable() };
                    if !finder { dirs.extend(disks.iter().cloned()); }
                    let scan = library::scan(&dirs, previous);
                    if let Err(e) = library::remember(&root, &scan.items) {
                        eprintln!("zeus2: the shelf is not remembered: {e:#}")
                    }
                    let _ = tx.send((disks, scan));
                });
            }
            input.events();
            let available = (synced || test_display) && (focused || script.is_some());
            if !available {
                menu.disarm();
                preview.clear(sound.as_ref());
            }
            activity |= fresh != 0 || keys.0 != 0 || ui.click.is_some() || ui.hover.is_some() || !ui.typed.is_empty();
            let wake = preview.draw(
                &mut ui,
                &mut input,
                sound.as_ref(),
                &mut settings,
                &root,
                &bench,
                menu.browsing(),
                activity && !swallow,
            );
            let held = || {
                bits != 0
                    || !fingers.is_empty()
                    || pump.keyboard_state().pressed_scancodes().next().is_some()
                    || pump.mouse_state().left()
            };
            if wake || swallow {
                shot = false;
                settings.console.mode = c.mode;
                // Consume the entire gesture, including the eventual finger-up.
                swallow = held();
                keys = Keys::default();
                ui.click = None;
                ui.hover = None;
                ui.wheel.2 = 0.;
                ui.swipe = 0.;
                ui.typed.clear();
                pointed = None;
            }
            ui.can_watch = available && preview.available();
            let shelf = menu::Library {
                root: &root, drives: &drives, items: &library, pads: &pads, scanning: scanning.is_some(),
                roots: &roots, problems: &problems, gamepad_hints, prompts,
            };
            let action = if ui.opacity > 0. { menu.draw(&mut ui, &mut settings, &strings, shelf, keys) } else { None };
            if let Some(start) = boot {
                let elapsed = start.elapsed().as_secs_f32();
                if elapsed >= 1.1 || activity || action.is_some() || !menu.browsing() {
                    boot = None;
                } else {
                    let alpha = if c.reduce_motion { 255 } else {
                        ((1.1 - elapsed).min(0.25) * 1020.) as u8
                    };
                    ui.shade(0., 0., ui.w, ui.h, if c.contrast { (0, 0, 0) } else { INK }, alpha);
                    emblem(&mut ui, alpha);
                }
            }
            if available && !matches!(action, Some(Action::Launch(..))) {
                let item = menu.preview().and_then(|i| library.get(i));
                preview.select(item, &settings, sound.as_ref(), matches!(action, Some(Action::Watch)));
            }
            match action {
                Some(Action::Exit) => return Ok(false),
                Some(Action::Rescan) => {
                    library::retry();
                    refresh = Instant::now()
                }
                Some(Action::Launch(i, share)) => {
                    let item = library.get(i).context("missing game")?;
                    let fade = ui.live && menu.browsing() && !c.reduce_motion;
                    menu.reset();
                    match preview.play(item, share, &mut settings, &root, &bench, &mut input, sound.as_ref()) {
                        Ok(pair) => {
                            (player, opening) = pair;
                            departing = (fade && player.is_some()).then(Instant::now);
                        }
                        Err(e) => {
                            preview.clear(sound.as_ref());
                            menu.message = format!("{} ({e:#})", strings[&settings.locale]["launchError"]);
                        }
                    }
                }
                // A held Up repeats. Its release is part of entering Spectate.
                Some(Action::Watch) => swallow = held(),
                None => {}
            }
        }
        if texting != menu.typing() {
            texting = !texting;
            let text = video.text_input();
            if texting { text.start(ui.canvas.window()) } else { text.stop(ui.canvas.window()) }
        }
        // A paused game can edit the active layout too.
        if c != settings.console
            || player.as_ref().is_none_or(|p| p.paused.is_some()) && saved != serde_json::to_string(&settings)?
        {
            // A full disk is said, and is no reason to end a game being played.
            if let Some(p) = &mut player { p.playtime.drain(); }
            if let Err(e) = settings.save(&root) {
                eprintln!("zeus2: the settings are not kept: {e:#}");
                menu.message = format!("{} ({e:#})", strings[&settings.locale]["settingsFailed"]);
            }
            saved = serde_json::to_string(&settings)?;
        }
        // The pointer is the game's only while the game has the screen.
        // (And the console's own only while a mouse is being used.)
        let used = pointed.is_some_and(|at| at.elapsed() < Duration::from_secs(4));
        sdl.mouse().show_cursor(used && !preview.hidden() && !player.as_ref().is_some_and(|p| p.paused.is_none()));
        let lock = focused && player.as_ref().is_some_and(|p| !p.preview && p.pointer_lock && p.paused.is_none());
        let mut locked = sdl.mouse().relative_mouse_mode(ui.canvas.window());
        if lock != locked {
            sdl.mouse().set_relative_mouse_mode(ui.canvas.window(), lock);
            locked = sdl.mouse().relative_mouse_mode(ui.canvas.window());
        }
        if let Some(p) = &mut player { p.locked = locked && lock; }
        if let Some(p) = &mut player
            && p.lock_id != 0
        {
            p.commands.lock(std::mem::take(&mut p.lock_id), locked && lock);
        }
        if player.is_none()
            && !preview.hidden()
            && let Some((_, text)) = notice.as_ref().filter(|(at, _)| at.elapsed() < NOTE)
        {
            ui.toast(text);
        }
        // With no game on, F12 saves the console's own screen.
        if shot && player.is_none() {
            let dir = root.join("screenshots");
            let path = dir.join(format!(
                "zeus-{}.png",
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis())
            ));
            if let Err(e) =
                std::fs::create_dir_all(&dir).map_err(anyhow::Error::from).and_then(|()| captures.request(&ui, path))
            {
                menu.message = format!("{} ({e:#})", strings[&settings.locale]["shotFailed"]);
            }
        }
        if let Some(path) = snap {
            std::fs::create_dir_all(path.parent().unwrap())?;
            captures.request(&ui, path)?
        }
        let tick = Instant::now();
        present(&mut ui, sound.as_mut())?;
        preview.release(&mut ui);
        if let Some(p) = &mut player {
            p.stats.presented(tick, p.play_elapsed(), ui.shown.is_some())
        }
        if !waited {
            std::thread::sleep(Duration::from_millis(if player.is_none() { 8 } else { 1 }))
        }
        Ok(true)
    });
    // A closed window and a failing display both give the game a final turn.
    preview.clear(sound.as_ref());
    preview.release(&mut ui);
    let finish = player.take().map(|p| p.finish(&mut settings, &root, &ui, &bench, report, "quit"));
    input.silence();
    drop(desktop);
    menu.finish_saves();
    let screenshots = captures.finish(&ui, run.is_ok());
    run?;
    finish.transpose()?;
    screenshots?;
    settings.save(&root)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fifo_swapchain_targets_respect_surface_limits() {
        // SAFETY: pure calculation from the patched SDL renderer. A zero
        // maximum means there is no upper limit.
        let images = |double, min, max| unsafe { Zeus_SDLImageCount(double, min, max) };
        assert_eq!(images(false, 2, 0), 3);
        assert_eq!(images(true, 2, 0), 2);
        assert_eq!(images(false, 1, 2), 2);
        assert_eq!(images(true, 3, 4), 3);
        assert_eq!(images(false, 4, 0), 4);
    }

    #[test]
    fn only_our_own_reports_rotate() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let keep = ["notes.txt", "123456.txt", "zeus2-00000000000000000001.txt", "my-game.log"];
        for name in keep {
            std::fs::write(dir.path().join(name), "player notes")?;
        }
        for n in 0..8 {
            save_report(dir.path(), &n.to_string())?;
        }
        assert_eq!(std::fs::read_dir(dir.path())?.count(), keep.len() + 5);
        for name in keep {
            assert_eq!(std::fs::read_to_string(dir.path().join(name))?, "player notes");
        }
        Ok(())
    }
    #[test]
    fn mono_keeps_both_channels_and_does_not_double_the_volume() {
        let mut audio = [1., 0., 0., -1., 1., -1., 1., 1.].map(f32::to_le_bytes).concat();
        mix_mono(&mut audio);
        assert_eq!(audio, [0.5, 0.5, -0.5, -0.5, 0., 0., 1., 1.].map(f32::to_le_bytes).concat());
    }
    #[test]
    fn game_queue_waits_only_for_leading_silence() {
        let mut audio = [0f32, -0., f32::NAN, f32::INFINITY].map(f32::to_le_bytes).concat();
        limit(&mut audio);
        assert!(preroll(false, &audio));
        assert!(!preroll(true, &audio));
        // No amplitude threshold, and no trimming a partial first batch.
        audio[12..].copy_from_slice(&f32::MIN_POSITIVE.to_le_bytes());
        assert!(!preroll(false, &audio));
        assert!(!preroll(true, &audio));
    }
    #[test]
    fn sound_is_finite_and_within_full_scale() {
        let mut audio = [0.25, -3., 7., f32::NAN, f32::INFINITY, f32::NEG_INFINITY].map(f32::to_le_bytes).concat();
        limit(&mut audio);
        assert_eq!(audio, [0.25, -1., 1., 0., 0., 0.].map(f32::to_le_bytes).concat());
    }
    #[test]
    fn both_picture_counters_use_the_same_warmup_boundary() {
        let mut stats = Stats { collect: true, ..Stats::default() };
        let end = Duration::from_secs_f64(WARMUP);
        for (arrival, submit) in [
            (Duration::ZERO, Duration::ZERO),
            (end - Duration::from_millis(1), end),
            (end + Duration::from_millis(1), end + Duration::from_millis(2)),
        ] {
            stats.received(arrival, [1, 2, 3]);
            stats.presented(Instant::now(), submit, true);
        }
        assert_eq!(stats.received, 1);
        assert_eq!(stats.series[0].len(), 1);
        assert_eq!(stats.submitted, 3);
        assert_eq!(stats.shared, 3);
    }
    #[test]
    fn preview_frames_do_not_inflate_the_shared_picture_count() {
        let mut stats = Stats::default();
        for _ in 0..12 { stats.received(Duration::ZERO, [0; 3]); }
        stats.presented(Instant::now(), Duration::ZERO, true);
        stats.presented(Instant::now(), Duration::ZERO, true);
        stats.received(Duration::ZERO, [0; 3]);
        stats.presented(Instant::now(), Duration::ZERO, false);
        assert_eq!((stats.submitted, stats.shared), (2, 1));
    }
    #[test]
    fn only_requested_reports_keep_frame_samples() {
        let mut stats = Stats::default();
        for second in 0..100 {
            stats.received(Duration::from_secs(second), [1, 2, 3]);
            stats.presented(Instant::now(), Duration::from_secs(second), false);
        }
        assert!(stats.series.iter().all(Vec::is_empty));
        stats.collect = true;
        stats.received(Duration::from_secs(100), [1, 2, 3]);
        stats.presented(Instant::now(), Duration::from_secs(100), false);
        assert_eq!(stats.series[0], [1_000_000]);
    }

    #[test]
    fn a_new_console_takes_the_systems_language() {
        assert_eq!(locale_for("pt", Some("PT"), &LOCALES), Some("pt-BR"));
        assert_eq!(locale_for("es", None, &LOCALES), Some("es-ES"));
        assert_eq!(locale_for("zh", Some("CN"), &LOCALES), Some("zh-Hans"));
        assert_eq!(locale_for("zh", Some("TW"), &LOCALES), None);
        // Whatever the system's language, there is a line to say, and it is not its key.
        assert!(said("alreadyRunning").contains("Zeus 2") && said("nothing") == "nothing");
        assert_eq!(locale_for("it", Some("IT"), &LOCALES), None);
        assert_eq!(locale_for("ja", None, &LOCALES[..3]), None);
    }
    #[test]
    fn locale_parity() {
        let strings: Strings = serde_json::from_str(include_str!("../assets/locales.json")).unwrap();
        for (locale, _) in LOCALES {
            assert!(strings[locale].keys().eq(strings["en"].keys()))
        }
    }
    #[test]
    fn stick_is_dpad() {
        let mut pads = vec![0u8; 4 * input::GAMEPAD_BYTES];
        pads[112 + 16] = 1;
        pads[input::GAMEPAD_BYTES + 88..input::GAMEPAD_BYTES + 96].copy_from_slice(&(-1f64).to_le_bytes());
        assert_eq!(held(&pads), 1 << 1 | 1 << 12);
    }
}
