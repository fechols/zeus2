//! Exercise SDL's actual queue and the shelf's first presentation without
//! opening a desktop window or sending sound to the machine's speakers.
use std::{fs, process::Command};

fn capture(script: &str) -> anyhow::Result<Vec<u8>> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("output.raw");
    // On cross-built test runs the player is staged on the target.
    let player = std::env::var_os("CARGO_BIN_EXE_zeus2").unwrap_or_else(|| env!("CARGO_BIN_EXE_zeus2").into());
    let output = Command::new(player)
        .env("SDL_VIDEO_DRIVER", "dummy")
        .env("SDL_RENDER_DRIVER", "software")
        .env("SDL_AUDIO_DRIVER", "disk")
        .env("SDL_AUDIO_DISK_OUTPUT_FILE", &path)
        .env("SDL_AUDIO_DISK_TIMESCALE", "0.5")
        .arg("--data").arg(dir.path())
        .arg("--games").arg(dir.path())
        .args(["--copy", "--shell-script", script])
        .output()?;
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    Ok(fs::read(path)?)
}

#[test]
fn first_visible_mark_plays_once() -> anyhow::Result<()> {
    // Back on the first frame opens the exit dialog before drawing the Z.
    let dialog = capture("back wait:300")?;
    assert!(!dialog.is_empty() && dialog.iter().all(|&b| b == 0));

    // Dismiss the dialog, let the chime finish, then hide and reveal the Z again.
    let output = capture("back wait:200 back wait:2200 back back wait:500")?;
    let master = zeus_audio::decode_stereo(include_bytes!("../assets/player-two.flac"), 86_400)
        .map_err(anyhow::Error::msg)?;
    let first = |data: &[u8]| data.as_chunks::<8>().0.iter().position(|frame| *frame != [0; 8]).unwrap();
    let start = (first(&output) - first(&master)) * 8;
    let (played, tail) = output[start..].split_at(master.len());
    for (actual, original) in played.as_chunks::<4>().0.iter().zip(master.as_chunks::<4>().0) {
        assert!((f32::from_le_bytes(*actual) - 0.8 * f32::from_le_bytes(*original)).abs() < 1e-6);
    }
    assert!(tail.iter().all(|&b| b == 0));
    Ok(())
}
