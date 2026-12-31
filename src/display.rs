//! Keep the desktop's aspect on the wire. Only the player knows the
//! picture's shape and can fit it without relying on monitor scaling.

use anyhow::{Context, Result, bail};
use sdl3::video::Window;
use serde::Deserialize;
use std::process::Command;

/// Preferred fullscreen size on a matching desktop.
pub const SIZE: (u32, u32) = (1920, 1080);
const RANDR: &str = "wlr-randr";

/// A mode change is safe only when both shapes are known and identical.
fn can_switch((w, h): (u32, u32)) -> bool {
    w != 0 && h != 0 && u64::from(w) * u64::from(SIZE.1) == u64::from(h) * u64::from(SIZE.0)
}

#[test]
fn desktop_aspect() {
    for size in [(1280, 720), SIZE, (2560, 1440), (3840, 2160)] {
        assert!(can_switch(size));
    }
    for size in [(0, 0), (0, 1080), (1080, 1920), (1024, 768), (1920, 1200),
                 (1366, 768), (2560, 1080), (3440, 1440), (3840, 1600), (5120, 1440), (u32::MAX, 1)] {
        assert!(!can_switch(size));
    }
}

/// Recheck a selected exclusive mode when a window moves to a new screen.
pub fn incompatible(window: &Window) -> bool {
    window.display_mode().is_some() && !window.get_display().and_then(|d| d.get_mode())
        .is_ok_and(|m| can_switch((m.w.max(0) as u32, m.h.max(0) as u32)))
}

#[derive(Deserialize)]
struct Output {
    name: String,
    enabled: bool,
    #[serde(default)]
    scale: f64,
    modes: Vec<Mode>,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
struct Mode {
    width: u32,
    height: u32,
    refresh: f64,
    #[serde(default)]
    current: bool,
}

impl Mode {
    fn same(self, other: Self) -> bool {
        (self.width, self.height, self.refresh) == (other.width, other.height, other.refresh)
    }
}

/// The one enabled output, as the compositor has it now.
fn output() -> Result<Output> {
    let result = Command::new(RANDR).arg("--json").output().context(RANDR)?;
    if !result.status.success() {
        bail!("{RANDR}: {}", String::from_utf8_lossy(&result.stderr).trim())
    }
    let mut enabled = serde_json::from_slice::<Vec<Output>>(&result.stdout)?.into_iter().filter(|o| o.enabled);
    match (enabled.next(), enabled.next()) {
        (Some(out), None) => Ok(out),
        _ => bail!("expected one enabled display"),
    }
}

fn set(name: &str, mode: Mode, scale: f64) -> Result<()> {
    let label = format!("{}x{}@{:.3}Hz", mode.width, mode.height, mode.refresh);
    let status = Command::new(RANDR).args(["--output", name, "--mode", &label, "--scale", &scale.to_string()]).status()?;
    if !status.success() {
        bail!("{RANDR} refused {label}")
    }
    Ok(())
}

/// The desktop's mode, put back when this is dropped: by leaving full
/// screen, by the console ending, by an error and by Ctrl-C alike (SDL
/// turns an interrupt into its quit event, so the console ends as usual).
pub struct Desktop {
    name: String,
    mode: Mode,
    scale: f64,
    ours: Mode,
}

impl Desktop {
    /// Whether the display still has the console's mode. Another monitor
    /// plugged in mid-game comes up in a mode of its own.
    pub fn current(&self) -> bool {
        output().is_ok_and(|out| out.name == self.name && out.scale == 1. && out.modes.iter().any(|m| m.current && m.same(self.ours)))
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        // Somebody else may have changed the mode since: then it is theirs.
        let restored = output().and_then(|out| match out.name == self.name && out.modes.iter().any(|m| m.current && m.same(self.ours)) {
            true => set(&self.name, self.mode, self.scale),
            false => Ok(()),
        });
        if let Err(e) = restored {
            eprintln!("zeus2: the display's mode was not restored: {e:#}")
        }
    }
}

/// Whether the compositor is asked for a mode, which it forgets when the
/// display is replaced; one that SDL sets is SDL's to keep.
/// (SDL may choose X11 on a Wayland desktop, where a mode is only emulated.)
pub fn asked(video: &sdl3::VideoSubsystem) -> bool {
    let driver = video.current_video_driver();
    driver == "wayland" || driver == "x11" && std::env::var_os("WAYLAND_DISPLAY").is_some()
}

/// Switch the display to the console's mode. On Wayland a window cannot
/// set a mode, so the compositor is asked (wlr-randr) and the answer says
/// how to undo it; elsewhere SDL sets the mode and restores it itself.
/// Where the display has no such mode the desktop's stays.
pub fn enter(video: &sdl3::VideoSubsystem, window: &mut Window) -> Result<Option<Desktop>> {
    let display = window.get_display()?;
    let desktop = display.get_mode()?;
    if !can_switch((desktop.w.max(0) as u32, desktop.h.max(0) as u32)) {
        return Ok(None);
    }
    if asked(video) {
        let out = output()?;
        let mode = *out.modes.iter().find(|m| m.current).context("no current mode")?;
        if !can_switch((mode.width, mode.height)) {
            return Ok(None);
        }
        let near = |m: &&Mode| (m.refresh - 60.).abs();
        let Some(&ours) = out.modes.iter().filter(|m| (m.width, m.height) == SIZE).min_by(|a, b| near(a).total_cmp(&near(b))) else {
            return Ok(None);
        };
        if ours.same(mode) && out.scale == 1. {
            return Ok(None);
        }
        set(&out.name, ours, 1.)?;
        return Ok(Some(Desktop { name: out.name, mode, scale: out.scale, ours }));
    }
    let hz = desktop.refresh_rate;
    let modes = display.get_fullscreen_modes()?;
    let near = |m: &&sdl3::video::DisplayMode| (m.refresh_rate - hz).abs();
    if let Some(mode) = modes.iter().filter(|m| (m.w as u32, m.h as u32) == SIZE).min_by(|a, b| near(a).total_cmp(&near(b))) {
        window.set_display_mode(*mode)?
    }
    Ok(None)
}
