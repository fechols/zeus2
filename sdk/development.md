# Debugging and testing a cartridge

These tools are in the regular player. Launch a cartridge directly. Only an explicit debugger flag starts a listener. The launcher binds to `127.0.0.1` and forwards messages to the sandbox over pipes. The game has no sockets. Use a trusted machine since local debugger clients can inspect and change game state. Choose one debugger per run.

## Reproduce a bug

```sh
zeus2 game.zcart --record issue.zinput
zeus2 game.zcart --replay issue.zinput
zeus2 game.zcart --replay issue.zinput --headless --report replay.json
```

Record from launch and finish the session normally. Choose a fresh filename. A recording contains the cartridge ID and digest, initial display and CPU configuration, game-visible input ticks and frame timing. It includes typed game text. Check what you share in a bug report.

* For a new game, use the default. Replay starts with empty temporary saves.
* For a bug that needs existing progress, add `--record-saves` when recording. The recording contains a copy of the starting saves. The original session still saves normally.
* Replay always works in a disposable save set. Even when using a snapshot, replay changes never reach the profile.
* To try a fix, add `--replay-allow-update`. This accepts a changed cartridge digest for the same game ID. Keep the original build for comparisons.

Replay supplies input, timing, ranks and display settings. Omit `--watch`, input overrides and fixed-step options. The player checks the recording and the available rank count. The same input can produce different results when a game uses randomness, races or asynchronous GPU work. Compare the headless report, console output and screenshots.

### Four controllers

Open **Controller layout** in Settings or the pause menu. Choose a controller from 1 through 4, then select a profile or Guest. Automatic uses the primary profile for controller 1 and guests for the others. Each profile keeps a single layout. Guest edits and port assignments last for the session. Saves, play time and family restrictions follow the primary profile.

Map a physical button to a game button or disable it. For overlapping mappings the larger analog value wins. Swap sticks or invert their vertical axes separately. System gestures and menu navigation continue to use the physical controls. Recorded input already includes the game mappings.

## Debug a game

| Game | Command | Client |
| --- | --- | --- |
| JavaScript | `zeus2 game.zcart --inspect-brk` | Chrome DevTools on port 9229 |
| wasm32 or wasm64 | `zeus2 game.zcart --dap --dap-wait` | [Zeus 2 for VS Code](debug/README.md) or a DAP client on port 4711 |
| Wasm with 32-bit addresses | `zeus2 game.zcart --gdb --gdb-wait` | LLDB with the Wasm plugin on port 2159 |

Pass an optional port immediately after `--inspect`, `--inspect-brk`, `--dap` or `--gdb`. To start immediately use `--inspect`, `--dap` or `--gdb` without a wait flag.

**JavaScript.** Add `127.0.0.1:9229` to the targets in `chrome://inspect` or use the `devtoolsFrontendUrl` for a target at `http://127.0.0.1:9229/json/list`. Select the desired isolate and resume after setting breakpoints.

**C and C++.** From a checkout, use a POSIX shell. Set `ZEUS_TARGET=wasm64` for the wide SDK. The debug build saves an unstripped module outside the example's `game` directory.

```sh
sh sdk/build.sh --debug -o game/main.wasm main.c
zeus-cart pack game -o game.zcart
zeus2 game.zcart --dap --dap-wait
```

**Rust.** For a project created by `zeus-cart new --lang rust mygame`, run `zeus-cart build mygame --debug`. Find the cartridge and symbols in `mygame/.zeus/`. Rebuild without `--debug` for release.

Keep `game.debug.wasm` beside `game.zcart` for automatic discovery or pass `--debug-module PATH`. With the shell build script, set `ZEUS_DEBUG_MODULE` to change the output path. Use symbols from the same build. Debug modules can contain source paths and should stay out of the shipped game. For LLDB, load the debug module and run `process connect --plugin wasm connect://127.0.0.1:2159`. Use DAP for addresses at or above 4 GiB.

## Measure a frame

```sh
zeus2 game.zcart --profile --profile-out game.speedscope.json
zeus2 game.zcart --frame-log frames.jsonl
```

`--profile` prints the most frequently sampled guest functions on exit. `--profile-out` also enables profiling and saves sampled stacks for Speedscope. Use a matching debug module for source locations. A short run can produce very few samples.

The frame log contains one JSON object per reported turn. `picture`, `input_sequence` and `time_ms` identify the picture, input and game time. `cpu_us`, `readback_us` and `turn_us` measure rendering, readback and wall time in microseconds. `gpu_us` uses GPU timestamps when available and is null without a measurement. `pipelines_late` counts undeclared pipelines. Timestamp readback can change frame pacing. Measure normal play separately.

### GPU memory

Use `Zeus.gpuMemory()` in JavaScript, `zeusGpuMemory(&info)` with a `ZeusGpuMemory` in C, or `zeus::gpu_memory()` in C++ and Rust. The byte counts are 64-bit integers, exposed as `bigint` in JavaScript.

| Field | Meaning |
| --- | --- |
| `budget` | GPU allocation limit for the game |
| `used` | Charged GPU memory, including retained allocations |
| `available` | Remaining allowance, also constrained by host RAM on a shared adapter |
| `device` | Reported device memory size, or zero when unknown |
| `shared` | Whether GPU allocations share the host memory budget |

Use `available` to choose texture quality and keep headroom. Another rank may allocate before the next call.

## Stream music and play movies

Use `AudioContext.openStream` for FLAC, Ogg Vorbis or Ogg Opus from the cartridge. The audio job reads ranges and decodes into a bounded queue. The source starts disconnected so it can be routed through normal Web Audio effects.

```js
const context = new AudioContext();
const music = await context.openStream("music.ogg");
music.connect(context.destination);
music.loop = true;
music.play();
// Later, pause or call music.seek(seconds). Call music.release() when done.
```

### Package languages together

Keep a single video with alternate audio and timed text in one Matroska file. The SDK command uses local `ffmpeg` and `ffprobe`. The player needs neither tool.

```sh
zeus-cart film intro.mov -o game/intro.mkv \
  --audio en=english.flac --audio es=spanish.flac \
  --subtitles en=english.srt --subtitles es=spanish.srt
```

Supply SDR video. By default the tool encodes tiled 8-bit AV1 and Opus, with SRT text in `.mkv` or WebVTT in `.webm`. Without `--audio` it takes the first audio track when present. `--copy-video` avoids re-encoding a compatible tiled 8-bit AV1 source. The tool checks the first frame's tile layout. Every coded frame must meet the [AV1 requirements](README.md#av1-video).

### Play a movie

Track indices start at zero in the order supplied. This example plays Spanish audio with English subtitles. Render the returned text in the game's own UI.

```js
import { MoviePlayer } from "zeus:av1";

async function playIntro(context, upload, drawText) {
    const movie = await MoviePlayer.open("intro.mkv", context, {
        audioTrack: 1, subtitleTrack: 0
    });
    movie.play();
    function draw() {
        const frame = movie.update();
        if (frame) {
            try { upload(frame); } finally { frame.close(); }
        }
        drawText(movie.subtitle);
        if (movie.ended) movie.close();
        else requestAnimationFrame(draw);
    }
    requestAnimationFrame(draw);
}
```

The audio clock drives frame presentation. Keep the last uploaded texture when `update()` returns null. Pause, seek in seconds, or set `loop` as needed. Inspect `audioTracks` and `subtitleTracks`, use `await movie.selectAudio(index)` to change language and assign `subtitleTrack = -1` to hide text. Close the player when leaving early.

For native games see [av1.h](include/av1.h), [zeus.hpp](include/zeus.hpp) and [Rust media](rust/src/media.rs). In C, wait for `zeusStreamOpen` or `zeusFilmOpen` and take the result with `zeusStreamTake` or `zeusFilmTake`. Call `zeusFilmUpdate` on each display turn, release returned frames, read `zeusFilmSubtitle`, then `zeusFilmClose`. C++ offers `zeus::open_stream` and `zeus::open_film`. Rust exposes `open_stream` and `open_film` on `AudioContext`.
