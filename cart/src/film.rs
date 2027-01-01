//! SDK-only conversion. FFmpeg is never invoked by the console.
use anyhow::{Context, Result, bail, ensure};
use std::{path::Path, process::Command};

fn probe(path: &str) -> Result<Vec<serde_json::Value>> {
    let result = Command::new("ffprobe")
        .args(["-v", "error", "-show_streams", "-of", "json", "-i", path])
        .output()
        .context("install ffprobe on PATH")?;
    ensure!(result.status.success(), "cannot probe {path}");
    let info: serde_json::Value = serde_json::from_slice(&result.stdout)?;
    Ok(info["streams"].as_array().context("missing tracks")?.clone())
}
fn track(spec: &str) -> Result<(&str, &str)> {
    let (language, path) = spec.split_once('=').context("expected language=file")?;
    ensure!(
        !path.is_empty()
            && (2..=32).contains(&language.len())
            && language.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'),
        "invalid language or filename"
    );
    Ok((language, path))
}
pub fn run(args: &[&str]) -> Result<()> {
    let [src, "-o", dest, tail @ ..] = args else {
        bail!("{}", super::USAGE)
    };
    let mut tail = tail;
    let mut audio = vec![];
    let mut subs = vec![];
    let mut copy = false;
    while !tail.is_empty() {
        match tail {
            ["--audio", spec, rest @ ..] => {
                audio.push(track(spec)?);
                tail = rest
            }
            ["--subtitles", spec, rest @ ..] => {
                subs.push(track(spec)?);
                tail = rest
            }
            ["--copy-video", rest @ ..] => {
                copy = true;
                tail = rest
            }
            _ => bail!("{}", super::USAGE),
        }
    }
    ensure!(audio.len() + subs.len() <= 63, "too many tracks");
    let webm = dest.ends_with(".webm");
    ensure!(webm || dest.ends_with(".mkv"), "use .mkv or .webm");
    ensure!(!Path::new(dest).exists(), "output already exists");
    let streams = probe(src)?;
    let video = streams
        .iter()
        .find(|t| t["codec_type"] == "video")
        .context("no video")?;
    ensure!(
        video["color_transfer"] != "smpte2084" && video["color_transfer"] != "arib-std-b67",
        "convert HDR to SDR before packaging"
    );
    let mut ff = Command::new("ffmpeg");
    ff.args(["-v", "error", "-nostdin", "-n", "-i", src]);
    for (_, path) in audio.iter().chain(&subs) {
        ff.args(["-i", path]);
    }
    ff.args(["-map", "0:v:0"]);
    if audio.is_empty() {
        ff.args(["-map", "0:a:0?"]);
    }
    for i in 0..audio.len() {
        ff.args(["-map", &format!("{}:a:0", i + 1)]);
    }
    for i in 0..subs.len() {
        ff.args(["-map", &format!("{}:s:0", audio.len() + 1 + i)]);
    }
    for (kind, tracks) in [("a", &audio), ("s", &subs)] {
        for (i, (lang, _)) in tracks.iter().enumerate() {
            ff.args([&format!("-metadata:s:{kind}:{i}"), &format!("language={lang}")]);
        }
    }
    if copy {
        ensure!(
            video["codec_name"] == "av1" && video["pix_fmt"] == "yuv420p",
            "--copy-video requires tiled 8-bit AV1 4:2:0"
        );
        let trace = Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-nostdin",
                "-i",
                src,
                "-map",
                "0:v:0",
                "-frames:v",
                "1",
                "-c",
                "copy",
                "-bsf:v",
                "trace_headers",
                "-f",
                "null",
                "-",
            ])
            .output()?;
        ensure!(
            trace.status.success()
                && String::from_utf8_lossy(&trace.stderr)
                    .lines()
                    .any(|l| (l.contains("tile_cols_log2") || l.contains("tile_rows_log2"))
                        && l.trim_end().ends_with("= 1")),
            "could not confirm multiple AV1 tiles, omit --copy-video to re-encode"
        );
        ff.args(["-c:v", "copy"]);
    } else {
        ff.args([
            "-c:v",
            "libaom-av1",
            "-cpu-used",
            "6",
            "-crf",
            "30",
            "-b:v",
            "0",
            "-tiles",
            "2x1",
            "-g",
            "60",
            "-pix_fmt",
            "yuv420p",
            "-row-mt",
            "1",
            "-threads",
            "8",
        ]);
    }
    ff.args([
        "-c:a",
        "libopus",
        "-ar",
        "48000",
        "-ac",
        "2",
        "-c:s",
        if webm { "webvtt" } else { "srt" },
        dest,
    ]);
    ensure!(
        ff.status().context("install FFmpeg on PATH")?.success(),
        "movie conversion failed"
    );
    let tracks = probe(dest)?;
    ensure!(
        tracks
            .iter()
            .any(|t| t["codec_name"] == "av1" && t["pix_fmt"] == "yuv420p")
            && tracks.iter().filter(|t| t["codec_type"] == "audio").count() >= audio.len()
            && tracks.iter().filter(|t| t["codec_type"] == "subtitle").count() == subs.len(),
        "movie track validation failed"
    );
    println!("{} tracks in {dest}", tracks.len());
    Ok(())
}
