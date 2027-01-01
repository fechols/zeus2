# Making a game for Zeus 2

Zeus 2 packs a wasm32, wasm64 or JavaScript entry, declared code, SPIR-V 1.6 shaders and game data in one `.zcart` file. V8 is built into the player. The container is still ZCART3. Existing wasm32 games need no new manifest fields.

## What you need

- For a [JavaScript game](js/README.md), use the player and packer alone.
- For a wasm32 Rust game, install Rust with Cargo and run `rustup target add wasm32-wasip1-threads`. The packaged SDK includes the bindings and support archive. A source checkout builds that archive with Python and WASI SDK 35.
- For C17 or C++23, use [wasi-sdk 35](https://github.com/WebAssembly/wasi-sdk/releases), at `$WASI_SDK` (by default `~/opt/wasi-sdk-35.0-x86_64-windows`, `~/opt/wasi-sdk-35.0-arm64-macos` or `~/opt/wasi-sdk-35.0-x86_64-linux`).
- `glslc` and `spirv-val` from the Vulkan SDK to rebuild shader binaries. The starter and examples build without them.
- `zeus-cart` and `zeus2`. On Apple silicon [build both locally](../README.md#apple-silicon-macos) and add `target/release` to your path, or use the macOS developer ZIP. Keep its `zeus2` link beside `Zeus 2 CLI.app` and `zeus-cart`. The SDK download has the packer for each platform in `bin/windows-x64`, `bin/linux-x64` and `bin/pi5-arm64`, next to this `sdk` folder. Put that folder on your `PATH`. The player is a separate download: put `zeus2` on your `PATH` too, or copy it beside `zeus-cart`. In a source checkout, build both as the main README says.

The C and C++ scripts use a POSIX shell such as Git Bash on Windows. The wasm32 Rust workflow runs directly from a terminal. Build the [wasm64 toolchain](#native-wasm64) under Linux or WSL.

## A first picture

The native starters change the background colour each frame. The JavaScript starter draws the lightning bolt with native vector commands. None needs a shader compiler.

| Language | Create a game | Build, run and reload on save |
| --- | --- | --- |
| [JavaScript](js/README.md) | `zeus-cart new --lang js mygame` | `zeus-cart dev mygame` |
| C17 | `zeus-cart new mygame` | `sh sdk/dev.sh mygame` |
| C++23 | `zeus-cart new --lang cpp mygame` | `sh sdk/dev.sh mygame` |
| Rust | `zeus-cart new --lang rust mygame` | `zeus-cart dev mygame` |

The Rust starter is a Cargo project with `src/lib.rs`, `game/manifest.json` and `.cargo/config.toml`. Run `zeus-cart build mygame` for a single build into `mygame/game/main.wasm`. The pack and play commands below work for every language. The generated `Cargo.toml` points to the installed `sdk/rust` directory. Update that path if you move the SDK. Set `ZEUS_SDK` to the SDK directory before creating a project to select a different installation.

```rust
use zeus::{request_frame, Result};

async fn load() -> Result<()> {
    let config = zeus::fetch("manifest.json").await?;
    zeus::log(&format!("{} manifest bytes", config.len()));
    Ok(())
}
extern "C" fn frame(_ms: f64) { request_frame(frame); }
fn play() { request_frame(frame); }
zeus::game!(load, play);
```

Rust exposes the full C ABI in `zeus::sys`, owning GPU and media types in `zeus::gpu` and `zeus::media`, and rank messaging in `zeus::turbo`. `spawn_local` runs a future on the current rank. Keep the `Subscription` from `listen` alive for as long as the listener should run. `Buffer::clone` shares immutable data through an `Arc`.

`sdk/dev.sh` builds and packs the project, starts it with `--watch --dev-saves` and rebuilds whenever you save a file in the project or the SDK. A build that fails leaves the previous cartridge running. It looks for `main.c`, `main.cpp`, `main.cc` or `main.cxx`, passes any further arguments to the compiler (`sh sdk/dev.sh mygame mygame/world.c -g`) and keeps its cartridge and data in `mygame/.zeus`. It needs GNU `find`, which Git Bash includes.

In the SDK download the script uses the `zeus-cart` in `bin/` for your platform, and the `zeus2` beside it or else the one on your `PATH`. `zeus2` and `zeus-cart` together beside the `sdk` folder work as well. In a source checkout the script uses `target/release`. Set `ZEUS_BIN` to choose the folder explicitly. It takes precedence over `$CARGO_TARGET_DIR/release` and the default locations.

The same steps by hand:

```sh
sh sdk/build.sh -o mygame/game/main.wasm mygame/main.c
zeus-cart pack mygame/game -o mygame.zcart
zeus2 mygame.zcart --watch --dev-saves --data mygame/.zeus/data
```

`sdk/build.sh` compiles the console's C library once and reuses it from `target/sdk-cache` until the SDK or the compiler changes. Set `ZEUS_CACHE_DIR` to keep the cache elsewhere.

## The smallest game

This minimal frame loop logs a greeting and leaves drawing to you.

```c
#include <stdio.h>
#include <web.h>

static void frame(double milliseconds) {
    /* Draw here. Ask for the frame after this one. */
    requestAnimationFrame(frame);
}
int main(void) {
    printf("hello\n");
    requestAnimationFrame(frame);
    return 0; /* main sets up and returns; the console calls `frame` */
}
```

`game/manifest.json`:

```json
{"version":3,"id":"org.example.hello","title":"Hello","age":0,"entry":"main.wasm"}
```

```sh
sh sdk/build.sh -o game/main.wasm main.c
zeus-cart pack game -o hello.zcart
zeus2 hello.zcart
```

Try `spin` (a triangle), [FXAA](examples/fxaa) (scene antialiasing before the HUD and all five scalers), `texture`, [video](examples/video) (AV1 playback), `input`, `save` (progress kept between runs), `tone` (sound), `orbit` (3D sound, for headphones), `compress`, `stress` (shadows and a pipeline list) and [Flight](examples/flight) (120 Hz controls and a Turbo renderer) in `sdk/examples`.

## Shelf previews and Spectate

A cartridge can boot in its usual title screen with no changes. The console starts the real sandbox on selection. It sends neutral input, withholds sensors, rumble, pointer lock and the on-screen keyboard, and keeps the game clock running. Spectate changes the mix and removes the console overlay. The simulation continues in both views.

For a custom demo, call `zeusIsAttractMode()` in C or `zeus::is_attract_mode()` in C++ and Rust. This optional `zeus.attract` import is true during shelf previews and Spectate. It is false for direct launches and headless runs. Check it in the frame or input loop. On Play it becomes false in the same instance, so you can release the autopilot, reset a demo score or open your menu without another boot. [Flight](examples/flight/main.c) uses this to bank the plane until the pilot takes over. Cartridges using the import require a player that supports it.

Preview writes and deletions go to a temporary save set subject to the usual quota. The preview can read the current profile’s saves for that build. An unapproved update starts with an empty set. Leaving discards changes without a final `pagehide`. On Play, ordinary cartridges publish their changes together. Cartridges importing the attract signal discard demo changes before live input begins. Keep any demo-only state separate in memory too. If a player chooses to share an earlier build’s saves, Zeus starts a new instance with those saves.

## The interfaces

The three languages share an event loop and Wasm imports. Rebuild games for `web.v2`, including games using the old audio promise type.

### Starting and completing work

Use `webStartup` to request essential assets and graphics resources concurrently. Call `webReady(0)` to enter `main` or `webReady(1)` if loading failed. The console pumps completions while the loading screen stays responsive. Animation time starts after loading. Request optional assets during play. Pointer lock and rumble require a running game.

While a game starts, the console shows its mark over a loading bar. The bar follows the copy and verification of the cartridge, the compilation of the program, the GPU device, the shaders and the recorded pipelines, then the game's own loading until its first picture. Each stage gets the share of the bar that it took the last time the cartridge was launched. Call `zeusLoadingProgress(fraction)` (C++ `zeus::loading_progress`, Rust `zeus::loading_progress`) with a value from 0 to 1 as your loading advances and the bar follows that instead of the clock. It only moves forward and any rank may call it.

C operations return a `WebPromise`. Check `webPromiseGetState` without waiting, or register one optional `webPromiseThen` callback. Call `webPromiseRelease` on the submitting thread when done with your reference. Releasing it leaves the operation and callback alive. The callback receives a borrowed promise and can take an owned result once. A null promise indicates allocation failure. `webProcessEvents` runs automatically before animation callbacks. A thread with its own loop can call it explicitly.

| Result | C accessor |
| --- | --- |
| Fetch, file contents, directory keys, compressed data, frame pixels, fonts, key labels | `webPromiseTakeBuffer` |
| Byte counts, seek timestamp, support check, rumble result | `webPromiseGetNumber` |
| Storage usage and quota | `webPromiseGetEstimate` |
| Audio context, samples, periodic wave | `webPromiseTakeAudioContext`, `webPromiseTakeAudioBuffer`, `webPromiseTakePeriodicWave` |
| Frame from a queued decoder | `webPromiseTakeVideoFrame` |
| Animation time in milliseconds | `webPromiseGetTimestamp` |
| Video reader or packet | `av1TakeReader` or `av1GetChunk` |
| Success or failure | `webPromiseGetError` after settlement |

`webBufferCopy` snapshots game memory. `webBufferRetain` and `webBufferRelease` share immutable storage within the rank. Submit a buffer to another operation and release your reference immediately. `webBufferRead` copies the requested region back to Wasm. Use `WebBufferBuilder` for incremental construction.

Include `<zeus.hpp>` for C++23. Handles release their resources when they leave scope. `zeus::Buffer` shares ownership on copy. `co_await` yields `std::expected<T, WebError>`. A move-only `zeus::Future<T>` also offers `try_get()`, `std::move(f).then(callback)` and `std::move(f).into_std_future()`. The adapter uses `std::promise`. Only call `get()` when ready, since blocking the event loop prevents delivery.

```cpp
#include <zeus.hpp>
static zeus::Task load() {
    auto bytes = co_await zeus::fetch("manifest.json");
    if (bytes) consoleLog("manifest loaded");
    webReady(bytes ? 0 : 1);
}
extern "C" void webStartup() { load(); }
```

WebGPU retains the [asynchronous operations](https://www.w3.org/TR/webgpu/#asynchronous-operations) and C `WGPUFuture` callback modes. Use `wgpuDeviceCreateRenderPipelineAsync` and `wgpuDeviceCreateComputePipelineAsync`. Immediate pipeline entry points have been removed. Adapter, device, pipeline, map and queue callbacks run on later turns. Use `AllowProcessEvents` for automatic dispatch. `WaitAnyOnly` requires an explicit `wgpuInstanceWaitAny`, with timeout zero for a poll.

Windowed modes present pictures in order at the display refresh rate or a lower cap. A full queue delays the next animation turn and can increase input latency. The console continues sampling controls. Headless frame-count and wall-clock runs have no display cap. They collect every submitted picture in order before reporting, without generating extra input ticks for pending readbacks.

### Optional asynchronous preparation

The Zeus extensions use the optional `web.v2.prepare` import. Existing cartridges keep their synchronous entry points and import signatures. A cartridge that uses a new host operation needs a player with that import. Every completion runs on the requesting rank's event loop. Submit independent work together, then wait before using its result.

| C operation | C++23 in `zeus` | Rust |
| --- | --- | --- |
| `webQueueWriteBufferAsync` | `gpu::write_buffer_async` | `queue.write_buffer_async` |
| `webQueueWriteTextureAsync` | `gpu::write_texture_async` | `queue.write_texture_async` |
| `webSurfaceConfigureAsync` | `gpu::configure_async` | `surface.configure_async` |
| `waAudioContextCreateAsync` | `create_audio_context_async` | `AudioContext::new_async` |
| `waBaseAudioContextCreateBufferAsync` | `create_buffer_async` | `context.create_buffer_async` |
| `waBaseAudioContextCreatePeriodicWaveAsync` | `create_periodic_wave_async` | `context.create_periodic_wave_async` |
| `waConvolverNodeSetBufferAsync` | `set_buffer_async` | `node.set_buffer_async` |

**Uploads.** Include `<webgpu_ext.h>`. Pass an immutable `WebBuffer`, for example a fetched KTX2 mip. The call snapshots the descriptors and retains the bytes and destination. You may release your handles after submission. Buffer source and destination offsets are in bytes. For textures, `layout.offset` starts at the beginning of the source. Use the usual block, row, layer and mip rules. Display textures are ineligible. See [Texture](examples/texture/main.c).

The native upload worker processes writes in order. Fulfillment means the write is queued and safe for the next submission. Await the write before a dependent submit or a conflicting synchronous write. Use `wgpuQueueOnSubmittedWorkDone` after submission to wait for GPU execution. Keep small per-frame uniforms on the synchronous path.

**Resizing.** Submit one configuration at a time. Another pending request rejects with `WEB_BUSY`. Continue acquiring, rendering and presenting at the current size. The event loop installs the prepared surface outside an acquire/present pair. Switch depth targets and viewport only on success. With no initial surface, wait before drawing. Both generations count toward the budget, including old pictures still in flight. A budget failure returns `WEB_QUOTA` and keeps the active surface. The platform can fall back from shared images to ordered copies. Synchronous reconfiguration, device loss and shutdown can abort a pending request. See [Stress](examples/stress/main.c).

**Audio.** The audio preparation queue accepts up to 16 jobs per engine, separately from decoding and playback controls. Context creation reserves the one available context. Buffer reservations and retained impulse data count against the 256 MiB sample budget. Periodic wave coefficients are copied before return. An impulse is prepared while its predecessor continues playing. A newer assignment supersedes a pending one. Pass a null buffer to clear it. Closing a context or releasing a target invalidates unfinished preparation with `WEB_ABORTED`. Take each returned handle once and use `waRelease` when done. See [Tone](examples/tone/main.c).

### Waiting for events

- `webNextAnimationFrame()` or `zeus::next_animation_frame()` resumes during the next visible animation turn with its timestamp. Start in `main` or Rust `play`. A wait during `webStartup` rejects because animation starts after `webReady`. Pagehide aborts outstanding waits.
- `waAudioScheduledSourceNodeEnded`, C++ `ended(node)` and Rust `node.ended()` coexist with `waAudioScheduledSourceNodeSetOnEnded`. Keep the source alive through playback. Register a context listener with `waBaseAudioContextSetOnStateChange` and read `waBaseAudioContextGetState` in it. Pass a null callback to unsubscribe.
- `gamepadReset(index)` or `zeus::gamepad_reset(index)` stops vibration. A confirmed reset fulfills with 1. An interrupted effect fulfills with 0. A refused request rejects.
- `EVENT_POINTERLOCKCHANGE` reports the confirmed `event.lock.locked` state to all ranks. A rejected request sends `EVENT_POINTERLOCKERROR` to its requester. `EVENT_SENSORACTIVATE`, `EVENT_SENSORREADING` and `EVENT_SENSORERROR` carry `event.sensor.type`, `reading` and `error`. Only ranks that started that sensor receive notifications. The latest reading is sampled once per game turn. For full 120 Hz history use `readInputTick`. See [Input](examples/input/main.c).
- Passive waits do not hold up final saves. `webPromiseCancelWait` aborts a pending passive wait. Dropping the corresponding C++ or Rust future before delivery cancels that wait. Submitted device work and storage operations continue.

### Headers

| Header | What |
|---|---|
| `<web.h>` | The frame loop, time, language, the log; `fetch` of the cartridge's files; saves (Origin Private File System); Compression Streams; gamepads and rumble; pointer, key, wheel and text events; pointer lock |
| [`<rapier/rapier2d.h>`, `<rapier/rapier3d.h>`, `<rapier.hpp>`](physics.md) | Native Rapier physics, asynchronous batches, snapshots, controllers, deformables and contact hooks |
| `<turbo.h>` | Rank identity, frame pacing and local message passing |
| [`<webgpu_ext.h>`](include/webgpu_ext.h) | Optional `WebPromise` uploads and surface configuration |
| `<webgpu/webgpu.h>` | WebGPU, as the standard C header has it. Shaders are SPIR-V (`WGPUShaderSourceSPIRV`) |
| `<webaudio.h>` | Web Audio: one context at 48 kHz, stereo, with AudioWorklet and asynchronous decoding of FLAC, Ogg Vorbis and Ogg Opus |
| [`<webcodecs.h>`](include/webcodecs.h) | Asynchronous 8-bit AV1 decoding, frame copies and direct WebGPU uploads |
| [`<av1.h>`](include/av1.h) | Read and seek local IVF, WebM, MP4 and fragmented MP4 video |
| [`<zeus_vector.h>`](include/zeus_vector.h) | The SVG Vector Graphics Co-Processor: packed and live SVG drawings and immediate paths in a WebGPU frame |
| [`<zeus_sprite.h>`](include/zeus_sprite.h) | The Sprite Co-Processor: textured sprites in a vector batch, sprite sheets, bitmap fonts and a path builder |
| [`<zeus_three.h>`](include/zeus_three.h) and [`<three.hpp>`](include/three.hpp) | [Three.js r188 subset](three.md) for C, C++23, Rust (`zeus::three`) and JavaScript (`three/webgpu`) |
| [`<pixi.hpp>`](include/pixi.hpp) | [PixiJS's API](#pixijs) for C++23 over both devices. Rust has it as `zeus::pixi` |

The C library is wasi-libc: `malloc`, `printf`, `pthread` and the rest are there. A game has no files but its own (through `fetchArrayBuffer`) and its saves, no network, and no clock but `performanceNow` and the C library's.

### AudioWorklet timing

Zeus processes 128 audio frames per quantum at 48 kHz. Each AudioWorklet node has two quanta (about 5.33 ms) to return its output. A missed deadline produces silence for that quantum. The renderer discards late output so a stall cannot permanently shift later audio. Keep file I/O, allocation and long-running operations out of the processor callback.

### Lifecycle and saves

During play, a Rust task parked on `device.lost().await` can remain registered for the lifetime of the game. On close, only tasks that can run and active operations keep the shutdown loop running. Submit final work from `EVENT_PAGEHIDE` and await the save directly. A task waiting for an unrelated future event may never wake up.

Replace the starter source with [checkpoint.cpp](examples/checkpoint.cpp) or [checkpoint.rs](examples/checkpoint.rs). Run the same cartridge twice to see the count advance. Both examples keep the listener alive through shutdown and report whether the save was committed.

- **Checkpoint during play.** On an orderly exit the game receives `EVENT_PAGEHIDE`. Submit the final checkpoint immediately. The event loop continues pumping chained completions without animation, and the console waits for accepted storage work within its two-second shutdown window. A failed final write or timeout is reported. A crash or power loss can prevent the final event.
- **Whole-file saves commit in submission order.** `createWritable(path, buffer)` fulfills after the broker commits. `getFile(path)` resolves to an owned buffer. Await `getDirectoryHandle("slots")` before writing `"slots/1"`. Each game and player have 64 MiB and 4,096 entries. See [Save](examples/save/main.c).
- **Each file is checked independently.** The quota counts logical bytes. A missing name rejects with `WEB_NOT_FOUND`. A damaged save stops the game to prevent overwriting progress.
- **Pause and resume** use `EVENT_VISIBILITYCHANGE` and `documentHidden()`. Animation callbacks stop while hidden.
- **Start, Select and Guide belong to the console first.** Guide, Start with Select, and Start held for a second open the console's menu. A game sees Start (`buttons[9]`) and Select (`buttons[8]`) as a one-tick pulse on release. Slower gamepad polling retains that tap until the next read. Do not put an action on holding either, or on Guide.
- **The manifest's texts are short and plain.** A title has at most 100 characters and a description 2,000, with up to 16 content notes of 40; none may contain control characters or characters that change the direction of text.
- **Ordinary cartridges** use pthreads. Each is another instance of the program on the same memory. Turbo cartridges use private ranks.
- **What goes wrong is logged.** `printf`, `consoleLog`, WebGPU errors that no error scope caught and refused calls go to the player's standard error. A game that calls `exit` with a status, returns one from `main`, or traps, is reported to the player as stopped.

### Sampling controls at 120 Hz

The console samples controllers, enabled motion sensors and window input every 1/120 second during play. A short stick deflection can start and finish between two pictures. Integrate each sample so its effect survives until the next draw. For an ordinary game, drain the samples in the animation callback.

```c
static InputTick tick;  /* one zero-initialized cursor per reader */
static double heading;

static void frame(double ms) {
    while (readInputTick(&tick)) {
        /* At full deflection turn at 90 degrees per second. */
        heading += tick.gamepads[0].axes[0] * 90.0 / INPUT_HZ;
    }
    draw(heading);
    requestAnimationFrame(frame);
}
```

Each record includes four gamepads, two sensor slots, a millisecond timestamp and `eventCount` events in order. Call `sensorStart` to enable a sensor. Key, mouse, wheel, touch, pen and text events remain available to ordinary listeners too. Use one path per action to avoid counting an event twice. Existing games can still read the latest state with `navigatorGetGamepads` and `sensorRead`.

A dedicated worker can loop on `waitInputTick(&tick)`. It sleeps when caught up or paused and returns false at shutdown. Use a separate record for every reader and keep it between calls. History holds 120 samples and each sample holds up to 512 events. A jump in `sequence` indicates a gap, including a pause or a reader falling behind. Use `timestamp` to measure actual spacing. The OS or device can deliver data late or more slowly than the console samples it. A windowed `--report` includes `input_ticks`, `input_missed` and `input_interval_p95_us`.

### Turbo cartridges

Set `"turbo": true` in the v3 manifest. For C and C++ set `ZEUS_TURBO=1` when compiling. Rust uses `zeus::turbo`. See [JavaScript Turbo](js/README.md#javascript-turbo) for the promise API. To try [Flight](examples/flight), run these commands from the project root with the player and packer on PATH.

```sh
mkdir -p target/flight
cp sdk/examples/flight/game/manifest.json target/flight/
ZEUS_TURBO=1 sh sdk/build.sh -o target/flight/main.wasm sdk/examples/flight/main.c
zeus-cart pack target/flight -o target/flight.zcart
zeus2 target/flight.zcart
```

The player shares the compiled Wasm program. Each native rank runs its own constructors and `main` on a thread pinned to a different available physical core. It prefers faster cores, leaves one core free on hosts with more than four and runs at most 64 ranks. Use `turboRank()` and `turboCount()` from [turbo.h](include/turbo.h) to assign roles. Handle the one-rank case. Every native rank has a private address space of 4 GiB for wasm32 or 16 GiB for wasm64. Pages count against the cart budget as memory grows. A pointer only makes sense in the rank that owns it.

- **Timing.** Rank 0 paces animation by default. Call `turboSetFrameRank(rank)` to select the presenter. The player waits only for that rank's animation turn. Other ranks can keep working through VSync, wait for input or receive the latest animation time when ready. Slow ranks skip intermediate animation callbacks. A fixed-step headless replay advances input with its frame clock, so the presenter should drain available ticks without waiting for a future one. The presenter also gets one animation turn when the game is paused. Keep that turn from blocking on `waitInputTick` or on a rank that sleeps in it: the picture returns only when that turn ends.
- **Devices.** All ranks can use the shared GPU, audio context, input and saves. Coordinate access to the single display surface and audio context. Pass device handles by value. Each rank has its own listener queue. GPU futures and audio completions go to the registering rank. Return from `main` to run listeners and animation callbacks. A long-running loop can read its own input history directly. The SDK can start AudioWorklet and AV1 reader helpers in the creating rank's memory. Other pthread creation in Turbo fails.
- **Messages.** Use `turboTrySend` and `turboTryRecv` with a peer and port for small updates. A successful send copies up to 4096 bytes. `TURBO_AGAIN` means the receiver has no matching message or the destination queue is full. Each rank has 256 queue slots and 256 request slots. For larger transfers use `turboSendRecv` or post `turboIRecv` and `turboISend` and complete the requests before reusing buffers. The header also provides blocking calls, probe, cancellation, wait-any, wait-all, broadcast, scatter, gather, reduce and an explicit barrier. `turboCancel` returns `TURBO_OK` for a request it withdrew and `TURBO_COMPLETED` for one that had already finished, whose buffer is then in use. Agree on participants, ports and ordering. All ranks must participate in a barrier.
- **Exit.** Returning zero from `main` with no registered listeners or animation callbacks retires that rank. A peer can drain buffered messages and then receives `TURBO_CLOSED`. A trap, a nonzero return, `exit` or `windowClose()` ends the cart. On orderly shutdown the console wakes input and message waiters and dispatches `EVENT_PAGEHIDE` to active listeners. Use a single writer for each save file.

### Compression Streams

`COMPRESSION_FORMAT_ZSTD` requires the standard Zstd content checksum on every frame, including empty frames. This is the low 32 bits of XXH64 with seed zero. Zeus writes frames of up to 1 MiB of input and reads concatenated frames with a maximum window and decoded size of 8 MiB each. Larger inputs must be split across frames. Skippable frames have no checksum and are rejected.

`streamRead` releases bytes from a Zstd frame only after its checksum verifies. A read stays pending until data, cancellation, failure or EOF. An empty buffer marks EOF. Check how many bytes each write accepted and submit the remainder. Close the writer when input ends and drain the reader through the end. The same rules apply to `compressArrayBuffer` and `decompressArrayBuffer`.

A missing or incorrect Zstd checksum, a gzip header or trailer checksum mismatch, a gzip length mismatch or a zlib Adler-32 mismatch stops the game even if it ignores the API result. Raw DEFLATE has no checksum. Other malformed input rejects the promise.

### Decoding sound

The [Web Audio decoder](https://www.w3.org/TR/webaudio-1.0/#dom-baseaudiocontext-decodeaudiodata) accepts a complete FLAC, Ogg Vorbis or Ogg Opus file in a shared buffer. An unpinned native worker decodes and resamples to 48 kHz. A fetched file passes directly to the worker.

```c
static void decoded(WebPromise p, void *user) {
    WAAudioBuffer sound = webPromiseTakeAudioBuffer(p);
    if (!sound) { consoleLog("decode failed"); return; }
    /* Use the sound or transfer ownership to game state. */
    waRelease(sound);
}
static void loaded(WebPromise p, void *context) {
    WebBuffer file = webPromiseTakeBuffer(p);
    if (!file) return;
    WebPromise work = waBaseAudioContextDecodeAudioData(context, file);
    webBufferRelease(file);
    if (!webPromiseThen(work, decoded, NULL)) consoleLog("out of memory");
    webPromiseRelease(work);
}
```

C++ uses `co_await zeus::decode(context, bytes)`. Rust uses `context.decode(&bytes).await?`. Suspend, resume and close also return futures. Closing cancels pending decodes with `WEB_ABORTED`. Invalid audio rejects with `WEB_ENCODING`.

The console accepts up to 64 outstanding decodes and 256 MiB of compressed input across the queue. Completed buffers count toward the context's 256 MiB sample limit even before delivery.

### AV1 video

See [streaming audio and synchronized movies](development.md#stream-music-and-play-movies) to package alternate audio and subtitles with AV1, select a language or play long music tracks.

The [video example](examples/video/main.c) plays a WebM file on a WebGPU texture. Pause with Space or the bottom face button. Seek with the left and right arrows or the D-pad. The SDK follows the [WebCodecs VideoDecoder](https://www.w3.org/TR/webcodecs/#videodecoder-interface) model and the [AV1 codec registration](https://www.w3.org/TR/webcodecs-av1-codec-registration/). It supports 8-bit SDR AV1 up to 4096 × 2160, including portrait orientation, monochrome, 4:2:0, 4:2:2 and 4:4:4. Use an 8-bit source throughout. The player rejects 10-bit, 12-bit, PQ and HLG streams and does no HDR tone mapping.

#### Waiting for a frame

Use `wcVideoDecoderCreateQueued`, C++ `zeus::decoder(config)` or Rust `Decoder::new` to consume owned frames from a FIFO. Poll with `wcVideoDecoderNextFrame` or use `wcVideoDecoderNextFrameAsync`. Both consume from the same queue. C++ `next_frame_async(decoder)` and Rust `decoder.next_frame_async()` yield an optional frame. After a successful flush and all preceding frames, an empty result means EOF. In C this is a fulfilled promise with a null frame. Close each taken frame with `wcVideoFrameClose`. Reset and close abort unfinished waits and discard undelivered frames.

The callback-based `wcVideoDecoderCreate` still delivers outputs directly to its callback. Both modes support `wcVideoDecoderDecodeReady` or `decode_ready`. This is an advisory signal that the decode queue is below eight chunks. Check the result of `decode` and retry on `WC_BUSY`. Continue consuming output while feeding a long movie.

#### Encoding for smooth playback

**Zeus requires at least two tiles in every coded AV1 frame.** Use a 2×2 tile grid for HD and larger clips, especially on Raspberry Pi 5. A 2×1 or 1×2 split also works. [AV1 tiles](https://www.cambridge.org/core/journals/apsipa-transactions-on-signal-and-information-processing/article/an-overview-of-coding-tools-in-av1-the-first-video-codec-from-the-alliance-for-open-media/5972E00494363BE37E3439FAE382DB10) let workers decode different regions of a frame in parallel. To produce an 8-bit, four-tile WebM from an SDR source with FFmpeg and libaom, run

```sh
ffmpeg -i input.mp4 -map 0:v:0 -an -c:v libaom-av1 -pix_fmt yuv420p -tiles 2x2 -cpu-used 6 -crf 30 -b:v 0 -g 48 clip.webm
```

`-tiles 2x2` sets the layout in the bitstream. Changing the encoder's thread count alone does not add tiles. The example uses 4:2:0 to save memory and allows at most 48 frames between keyframes for seeking. Try `yuv422p` or `yuv444p` when fine colour detail matters.

In a short 1080p test on a 2 GB Pi 5 with four decoder workers, switching from one tile to four raised decode throughput from 33.5 to 62.1 frames per second. This excludes colour conversion and display. More tiles can increase file size at similar quality and add scheduling overhead. For small clips, compare two and four tiles on the target console while the game is running.

**Checking an asset.** `av1Open` checks the first random access point. The player checks every newly coded frame, including hidden reference frames, before decoding. A single tile returns `WC_TILES_REQUIRED` from the reader or reaches the decoder error callback for submitted chunks. Showing an existing reference frame requires no new tiles. The codec string alone cannot tell `wcVideoDecoderIsConfigSupported` how many tiles the encoder used. Even with `maxDecodeThreads = 1`, the file must be tiled. A picture that fits in a single AV1 superblock cannot be split.

To inspect the first frame, use `ffmpeg -i clip.webm -frames:v 1 -c:v copy -bsf:v trace_headers -f null -`. For a uniformly spaced 2×2 grid, look for `tile_cols_log2` and `tile_rows_log2` both equal to 1. Both zero means the frame has one tile. Re-encode single-tile assets. Remuxing into another container preserves the original tile layout.

#### Reading and decoding

1. Await `av1Open("clip.webm")` and take the result with `av1TakeReader(p, &config)`. Check `av1Status(p)` for a specific error. The reader indexes the first AV1 video track with 64-bit `fetchRange` offsets. Keep it open while using its codec string. Check `wcVideoDecoderIsConfigSupported(&config)` for a hand-built config such as `{.codec = "av01.0.08M.08"}`. Width and height may both be zero.
2. On the rank's main thread, create a decoder with `wcVideoDecoderCreate` and output and error callbacks. Call `wcVideoDecoderConfigure`. Each decoder and frame handle belongs to its creating rank. The SDK dispatches output, errors and coalesced dequeue notifications before animation callbacks. No callback runs on a helper thread.
3. After `av1Read(reader)` fulfills, `av1GetChunk(p, &chunk)` yields a borrowed chunk or false at EOF. Keep one read or seek outstanding per reader. The next read, seek or close invalidates the data. `wcVideoDecoderDecode` copies one [low-overhead AV1 temporal unit](https://www.w3.org/TR/webcodecs-av1-codec-registration/#encodedvideochunk-data) on acceptance. Send a key chunk with a sequence header first. For raw input, use microsecond timestamps and durations, with -1 for unknown duration. On `WC_BUSY`, keep the same chunk and retry later. Use `wcVideoDecoderGetDecodeQueueSize` and `ondequeue` to pace submissions.
4. The output callback owns one frame. Use `wcVideoFrameGetInfo` for timestamp, coded and display dimensions, orientation and colour metadata. Schedule it against the playback clock. Close it with `wcVideoFrameClose`, including skipped frames. `wcVideoFrameClone` shares picture storage. Frame handles survive a decoder reset or close.
5. At EOF, `wcVideoDecoderFlush` completes after earlier outputs. Supply a key chunk to continue. To seek, reset the decoder, release any queued game frames, await `av1Seek(reader, timeUs)` and read the actual timestamp with `webPromiseGetNumber`, configure again and decode from the returned keyframe. Skip output before the target. Reset and close cancel pending flush promises with `WEB_ABORTED`. A fatal asynchronous error closes the decoder before the error callback.

The reader accepts single-file MP4 including movie fragments, WebM with unlaced video blocks and AV1 IVF. It builds an index of at most 1,048,576 samples and keeps one compressed packet at a time. Use an unencrypted video track starting with a keyframe. Multiple sample descriptions, complex edit lists and separate initialization and media files are outside the reader's scope. Play sound separately with Web Audio.

#### Frame storage and WebGPU

Use `wcVideoFrameLayout` for plane offsets and `wcVideoFrameCopyTo(frame, format)` for an asynchronous copy into a shared buffer. `WC_NATIVE` returns tightly packed Y, U, V planes, with Y alone for `WC_I400`. Plane offsets and strides are in bytes. Chroma dimensions round up. `WC_RGBA` returns opaque RGBA8. Matrix coefficients and range come from the stream or configuration, with BT.709 as the default matrix. Identity-matrix 4:4:4 stores G, B, R in plane order. Rotation and flip are metadata for the renderer.

For display, upload straight from the handle without copying pixels through WASM. Create a single-sample 2D texture with `WGPUTextureUsage_CopyDst` and enough space at the destination mip and origin. Use RGBA8Unorm or RGBA8UnormSrgb for colour, or `wcVideoFrameCopyPlaneToTexture` with R8Unorm for an individual native plane.

```c
WGPUTexelCopyTextureInfo to = WGPU_TEXEL_COPY_TEXTURE_INFO_INIT;
to.texture = texture;
WebPromise result = wcVideoFrameCopyToTexture(frame, queue, &to);
wcVideoFrameClose(frame);
webPromiseThen(result, uploaded, NULL);
webPromiseRelease(result);
```

#### CPU and memory limits

The player creates a queue thread only when a game creates a decoder. Up to four native AV1 workers are available across the cartridge, including Turbo ranks. The decoder can overlap two frames. Set `config.optimizeForLatency = true` to keep only one frame in flight while retaining tile parallelism. `config.maxDecodeThreads` is a Zeus hint. Zero selects the automatic limit and 1 through 4 cap the decoder's parallelism. A stream can fall back to its queue thread when cores, workers or memory are scarce.

The cartridge can hold four decoders and 256 frame handles. Each decoder accepts up to eight queued chunks. Individual chunks are limited to 64 MiB and outstanding compressed input to 128 MiB across ranks. Decoder working storage, pictures, worker stacks and temporary copies draw on the game's shared memory allowance. Release frames promptly. Retaining even one frame can keep a decoder's picture reservation alive. Frames a game holds also draw on that reservation, which covers about 20 full 4:4:4 pictures including references and queued output. A decoder that runs out reports `WC_QUOTA_EXCEEDED` through its error callback.

## Native wasm64

The 64-bit target uses WASI Preview 1 threads and memory64 with 64-bit pointers, handles and `size_t`. The player verifies the address width of the imported, bounded shared `env.memory`. The maximum is 16 GiB, subject to the cartridge RAM budget. Wasm32 continues to use a 4 GiB maximum. Turbo requires the full linked maximum for the selected width.

Run the setup from the root of the SDK distribution or this checkout on x86-64 Linux or WSL. Install Git, Python 3, Ninja, CMake, patch and rustup for Rust. The toolchain script builds a separate threaded sysroot from the pinned wasi-libc and LLVM sources. Allow time and disk space for a first build. The Rust script patches a private copy of the matching standard library source and leaves the rustup installation intact.

```sh
bash tools/wasm64-toolchain.sh
bash tools/setup-rust64.sh
export ZEUS_TARGET=wasm64
zeus-cart new --lang cpp wide
sh sdk/build.sh -o wide/game/main.wasm wide/main.cpp
zeus-cart pack wide/game -o wide.zcart
zeus-cart new --lang rust wide_rust
zeus-cart build wide_rust
zeus-cart pack wide_rust/game -o wide_rust.zcart
```

Use `--lang c` and `main.c` for C17. C++23 links against the sysroot's WebAssembly exception runtime. Set `ZEUS_SYSROOT` to use an existing compatible sysroot instead of `~/opt/zeus2-wasm/sysroot64`. C and C++ can also build with Git Bash, WASI SDK 35 for Windows and a copy of that sysroot. Build Rust wasm64 games in Linux or WSL. The generated project uses the pinned nightly, the SDK's custom target, and a standalone WASI reactor linker. The same cartridges play on all three platforms.

Setting `ZEUS_TARGET=wasm64` during project creation writes `"kind": "wasm64"`. For an existing native project, update the manifest and rebuild all objects at the chosen width. For an older Rust project copy the generated `.cargo/wasm64.sh` from a fresh project using the same SDK. Use `unset ZEUS_TARGET` to return to wasm32 builds.

To test both ABIs in a checkout run `python3 tools/check-widths.py` with the check-profile binaries in `target/checks`. The optional `--high` test creates 4 GiB + 64 KiB of linear memory per rank. It exercises host calls with high addresses and checks independent values on two Turbo ranks, both in a native game and through a declared JavaScript wasm64 helper. The two memories must fit together in 80% of host RAM. Use a machine with at least 12 GiB and two available cores for this test. `python3 tools/check-js.py` exercises the JS entry, Worker, audio, video and Turbo paths. Both accept `--software-gpu` for a trusted software Vulkan test host.

## Cartridge profile

Version 3 replaces the old ZIP container with independent Zstd frames. The worker verifies the directory, manifest, declared code, shaders, pipelines, textures and all other files before starting the game. A later `fetchRange` of a large file decompresses only the requested blocks that are absent from the cache. SHA-256 of the packed cartridge still identifies a build for save isolation.

`zeus-cart pack` and `zeus-cart dev` default to libzstd level 1 for fast rebuilds. The packer runs one compressor per available physical core, sharing the work across files and the frames of large files. It buffers a limited number of frames, writes them in order to one temporary cartridge and validates it before replacing the output. Compression and frame checksums are mandatory at every level.

For a smaller release build, try `zeus-cart pack game -o game.zcart --level 22`. Levels 1 through 22 are accepted. Add `--jobs 4` to limit compression to four workers and reduce peak memory use. Changing the worker count preserves the packed bytes. Switching encoders or levels can change the cartridge SHA-256 and therefore its save identity. Use [developer saves](#while-you-work) to share progress across builds.

The first decoded bytes are `ZCART3\r\n`, the directory JSON length as a little-endian `u32`, then a UTF-8 JSON array of `[path, decoded_byte_count]` pairs with `manifest.json` first. File contents follow in directory order. The directory and each file start a new frame. Each frame decodes to exactly 1 MiB except the last frame of each object. Empty files have one checked empty frame. The limits are 65,536 files, 80 MiB of directory JSON, 64 KiB of manifest and 8 GiB each for the packed cartridge and total decoded file data.

The default native target is `wasm32-wasip1-threads`. The SDK enables shared memory, SIMD, bulk memory and pthreads. Pointers, handles, table indexes and `size_t` are 32 bits. The integer type `i64` remains available for arithmetic and large file offsets. The SDK sets a 4 GiB maximum for a linear memory. An ordinary cartridge can set a smaller `ZEUS_MAX_MEMORY` in bytes. Existing binaries keep their linked maxima.

**All cartridges have a single ceiling of 80% of the host's physical RAM.** The console charges initial memory and growth in 64 KiB WASM pages. Ordinary pthreads share one memory. In Turbo, every rank's private pages count against the same total. Shared graphics memory also draws on that allowance. Exceeding the initial budget prevents launch. A growth request over budget fails with the WASM `memory.grow` failure value. Check allocations even below that limit. The worker's process limit includes runtime overhead and the host may have less RAM available.

The packer and worker check import and export signatures. For Wasm, let `ptr` be i32 or i64 according to the memory width. Export `main` with no parameters or parameters `(i32, ptr)` and a void or i32 result. An optional `_initialize` takes no parameters and returns nothing. Without `__web_frame(f64) -> void`, the program finishes after `main`. For pthreads, import shared `env.memory` and export `wasi_thread_start(i32, ptr) -> void`. On systems with integrated graphics, including Pi 5, GPU resources and WASM memory draw from the same allowance.

The player has no network API. Fetch reads from this cartridge only. WASI socket imports are rejected. `queryLocalFonts` returns one common face, Noto Sans Regular. Call `fontDataBlob(0)` for the 569,208-byte TrueType file. Package any additional fonts the game needs, including East Asian outlines, as game assets. The game cannot enumerate installed host fonts.

### How WASI fits

[WASI](https://wasi.dev/) is the WebAssembly System Interface. Zeus implements a subset of Preview 1 so games can use their language runtimes. C and C++ use the WASI SDK toolchain. By default Rust uses the [threaded Preview 1 target](https://doc.rust-lang.org/rustc/platform-support/wasm32-wasip1-threads.html). Both build the same kind of cartridge.

| Interface | Zeus behavior |
| --- | --- |
| `clock_time_get`, `random_get`, `sched_yield`, `proc_exit` | Wall or elapsed time, random bytes, yielding and exit |
| `fd_write` and `fd_fdstat_get` | Standard output and standard error go to the game log |
| Arguments and environment | Empty lists |
| `wasi.thread-spawn` | Shared memory threads in ordinary games. Turbo reserves helpers for media and audio |
| Other accepted `fd_*` and `path_*` imports | Compatibility stubs returning `BADF`. Use async fetch for assets and OPFS for saves |
| `clock_res_get`, `poll_oneoff` and `proc_raise` | Compatibility stubs returning `NOSYS` |
| Sockets and unknown imports | Rejected at pack time |

Port libraries that expect open files by passing a buffer or using their memory-backed reader. Submit long-running work through the game APIs so the event loop keeps delivering input and completions.

## The manifest

| Key | |
|---|---|
| `version` | 3 |
| `id` | Stable ID such as `org.example.game`. Sharing normal saves across builds requires player approval |
| `title`, `description` | Shown on the shelf. `translations` holds others by language: `{"de": {"title": "..."}}` |
| `age` | The youngest player it is for, in years. `content` lists why, in words |
| `kind` | `wasm32` (default), `wasm64` or `js` |
| `entry` | A Wasm module exporting `main`, or the JS entry module |
| `modules` | JS only. Static imports, using cartridge-relative paths |
| `workers` | JS only. Worker entry modules for ordinary cartridges |
| `audioWorklets` | JS only. Audio processor modules |
| `physicsWorklets` | JS only. Synchronous [contact hook modules](physics.md#events-and-contact-worklets) |
| `wasmHelpers` | JS only. Validated wasm32 or wasm64 helpers from this cartridge |
| `turbo` | Optional boolean, defaults to false. Set to true for private ranks |
| `buffering` | Optional. Defaults to `"triple"`. Use `"double"` to request lower display latency |
| `renderHeight` | Optional integer from 1 through 2160. Defaults to the console preset height |
| `maxAspectRatio` | Adapt to the drawable up to this `"width:height"` limit, from `"16:9"` (default) through `"32:9"` |
| `aspectRatio` | Keep a fixed `"width:height"` from `"16:9"` through `"32:9"`. Mutually exclusive with `maxAspectRatio` |
| `scaling` | Optional `"integer"`, `"point"`, `"bilinear"` (default), `"bicubic"` or `"fsr1"` |
| `fsrSharpness` | Optional sharpening gain from 0 through 1, default 0.5. Zero skips the sharpening pass |
| `shaders` | Every `.spv` file in the game: all are built before play |
| `pipelines` | A pipeline list (below) |
| `textures` | Each `.ktx2` file and its kind: `{"picture.ktx2": {"kind": "rgba", "srgb": true}}` |
| `cover` | One of the textures, up to 1024 by 1024, for the shelf |

A key the console does not know is an error, and so is a program, a shader or a `.ktx2` texture in the folder that the manifest does not name. Other files are the game's data, for `fetchArrayBuffer`.

### Picture size and scaling

A pixel art game can fix the height at 360 lines, allow widths up to the shape it has tested and let Zeus enlarge the picture with nearest-neighbour sampling.

```json
{
  "version": 3, "id": "org.example.pixels", "title": "Pixels", "age": 0,
  "entry": "main.wasm",
  "renderHeight": 360,
  "maxAspectRatio": "43:18",
  "scaling": "point"
}
```

Read `windowInnerWidth()` and `windowInnerHeight()` when configuring the surface. Rust has `zeus::picture_size()`. These are game pixels. A cartridge can still choose its own surface dimensions. Zeus displays the entire submitted picture at its actual aspect.

With `maxAspectRatio` the width follows the drawable aspect, clamped between 16:9 and the game's limit, rounded to a whole pixel within that limit. At 360p the example gets 640 × 360 on a 16:9 display and 860 × 360 on both 3440 × 1440 and 5120 × 1440 displays. It gets side bars on the latter. A game tested through 32:9 can use 1280 × 360 there. Use an exact ratio such as `"43:18"` for 3440 × 1440. The label “21:9” covers several different monitor shapes.

For a fixed composition, replace `"maxAspectRatio": "43:18"` with `"aspectRatio": "32:9"`. The suggested picture stays 1280 × 360 on every screen at this render height, including in headless runs. Zeus rounds the fixed width to the nearest pixel. On a 1920 × 1080 output the picture fills 1920 × 540 with 270 black pixels above and below. Conversely, a 16:9 picture on a 3440 × 1440 output fills 2560 × 1440 with 440 black pixels on either side. Integer scaling can leave additional space.

When a new width has held steady for 150 ms, Zeus sends `EVENT_RESIZE`. Read the dimensions again, request `webSurfaceConfigureAsync` and continue drawing at the old size until the request succeeds. Then update the projection, size-dependent textures and HUD layout. See [Spin](examples/spin/main.c), its [surface helper](examples/surface.h) and [Stress](examples/stress/main.c) for a depth buffer example. Rust's `gpu::Screen` configures the initial size and offers `screen.resize().await` for later changes. Pointer and virtual keyboard coordinates follow the picture currently on screen.

The surface limits are 7680 pixels wide, 4096 high and 16,777,216 pixels total, subject to the GPU's texture limit and available memory. A 7680 × 2160 picture fits the pixel budget. Existing v3 games default to the console height, 16:9 and bilinear filtering. Older packers and players reject the new keys and imports.

| Setting | Presentation |
| --- | --- |
| `integer` | Largest whole-number magnification that fits, centered with nearest sampling. A smaller window shrinks the picture to fit with nearest sampling |
| `point` | Nearest sampling at the full fitted size, including fractional scales |
| `bilinear` | Linear interpolation at the full fitted size |
| `bicubic` | Catmull-Rom reconstruction for enlargement |
| `fsr1` | AMD FidelityFX Super Resolution 1, with edge-adaptive spatial upsampling (EASU) followed by optional contrast-adaptive sharpening (RCAS) |

Zeus uses SDL's Vulkan renderer for all five options. The console supplies the bicubic and [FSR1 shaders](../src/shell/shaders). Games ship no upscaling shaders. At 1:1 the picture goes straight to the display. When shrinking, bicubic and FSR1 use bilinear sampling. If a required filter resource cannot be created, Zeus falls back to bilinear and counts the affected frames in `scaling_fallbacks`.

FSR1 goes directly to the fitted size, including 360p to 1080p in one 3× reconstruction. [AMD documents up to 2× per dimension](https://gpuopen.com/fidelityfx-superresolution/). Check quality and frame time at larger ratios. The cost depends on the number of output pixels, especially with sharpening enabled.

To offer a filter control in your game, call `zeusSetScaling(ZEUS_SCALE_BICUBIC)`, `zeus::set_scaling(ZEUS_SCALE_BICUBIC)` in C++ or `zeus::set_scaling(zeus::Scaling::Bicubic)` in Rust. The choice applies to subsequent surface presents. Already submitted frames keep their filter. `ZEUS_SCALE_DEFAULT` or `Scaling::Default` restores the cartridge setting. An invalid mode returns false and leaves the current setting alone. Filter selection belongs to the game.

The scaler sees the finished game picture, including its HUD. For scene-only antialiasing, draw the world into a texture, run FXAA from that texture into the surface, then load the surface in a final HUD pass. The [FXAA example](examples/fxaa) shows the order and gives players both controls. Console overlays are drawn afterward at display resolution.

#### Testing another monitor shape

Use **Aspect ratio** in Settings or the pause menu to switch shapes on a running game. Automatic follows the real drawable. A selected shape fits inside it with black bars. A narrower game cap can add bars inside that simulated display. A command-line override takes precedence for one run and leaves the saved choice intact.

```sh
zeus2 spin.zcart --display-size 5120x1440
zeus2 spin.zcart --fullscreen --display-size 1920x1080
zeus2 spin.zcart --headless --display-size 3440x1440 --frames 60 --screenshot wide.png --report wide.json
```

The simulation changes the available aspect. It does not change the physical monitor mode or emulate another GPU's performance. A headless screenshot contains the original game pixels before presentation. The report gives `display_size`, the actual submitted `picture` and requested `scaling`. Windowed and fullscreen reports also include the real `output`, `effective_scaling` and `scaling_fallbacks`.

### Display buffering

The player requests three images for its Vulkan FIFO swapchain by default. The extra image gives the renderer room to work while a picture waits for the next refresh. A game that prioritizes input latency can add `"buffering": "double"` to `manifest.json` to request two images. Both settings keep frames in order and synchronized to the display.

The player adjusts the request to the display's limits, and the driver can supply extra images. The latency benefit depends on the driver and workload. In a windowed `--report`, `buffering` gives the preference, `swapchain_min_images` the request sent to Vulkan and `swapchain_images` the actual allocation.

The preference applies during play, including fullscreen and `--copy`. The shelf, live previews and Spectate keep the default. Headless runs have no display swapchain. Omit the key for compatibility with earlier v3 players and packers.

## Shaders and the pipeline list

```sh
glslc --target-env=vulkan1.3 --target-spv=spv1.6 -Os -o game/tri.vert.spv tri.vert
spirv-val --target-env vulkan1.3 game/tri.vert.spv
```

Cartridge shaders use little-endian SPIR-V **exactly 1.6** for Vulkan 1.3. `zeus-cart pack`, `zeus-cart validate` and the restricted worker check the declared modules with Khronos SPIRV-Tools and the console's shader profile. Device features and limits still apply. The worker also validates changed binding numbers before passing a module to Vulkan.

### Updating an existing game

1. Set `"version": 3` in `game/manifest.json`. Rebuild the WASM32 program with the current SDK to pick up the shutdown and WebGPU fixes.
2. Compile each shader variant ahead of time. For an older SPIR-V version, recompile from source. Changing only the version word can leave invalid interfaces.
3. Put the resulting files inside `game/` and list them in the manifest, for example `"shaders": ["tri.vert.spv", "tri.frag.spv"]`. Pass the identical bytes to `WGPUShaderSourceSPIRV`. Any undeclared or modified module is rejected on creation.
4. Temporarily remove any old `pipelines` entry and move its file out of the game folder. Run `zeus-cart pack game -o game.zcart` and `zeus-cart validate game.zcart`. Record a fresh pipeline list if needed, then repack. Zeus requires a repack even if only the manifest changed. Older cartridges and save formats are incompatible.

A pipeline takes a driver a moment to build, which is a stutter if it happens in play. Record what the game builds and ship the list, and the console builds them all behind the loading screen:

```sh
zeus2 game.zcart --headless --data target/test --dev-saves --seconds 30 --record-pipelines game/pipelines.bin
```

Then name it in the manifest (`"pipelines": "pipelines.bin"`) and pack again. A pipeline that is not in the list still works, and is counted as `undeclared_pipelines` in a report. Run `sh tools/check-examples.sh record` to rebuild the SDK shaders and pipeline lists or `sh sdk/examples/stress/build.sh record` for the stress variants.

## Textures

The packer accepts UASTC KTX2 source files with plain or Zstd-compressed mipmaps. It checks any source checksums provided and expands supercompressed levels before writing the texture into the checked cartridge. This protects the metadata and every mipmap once. A raw fetch returns the normalized KTX2 bytes, which can differ from your source. The player rejects nested supercompression.

A texture is UASTC in a KTX2 file, one file for every GPU. The console transcodes it to what its GPU reads: `fetchArrayBuffer("picture.ktx2?info")` resolves to a buffer containing a `TextureInfo` with the format, and `"picture.ktx2?level=0&layer=0"` gives that image ready for `wgpuQueueWriteTexture`. `sdk/examples/texture` shows it.

## Vector graphics

```sh
zeus-cart vector art/ship.svg -o game/ship.zvg
```

The SVG Vector Graphics Co-Processor draws SVG artwork, SVG the game writes while it plays and immediate lines and paths. The CPU turns a drawing into triangles once. The GPU then draws them at the target's resolution with 4× MSAA, as instances on the game's own device and in the game's own encoder. Include [`<zeus_vector.h>`](include/zeus_vector.h), or use `zeus::vector` in Rust. Try [Ionwake](examples/vectors/main.c) for three scenes and a benchmark.

The canvas is always 1280 by 720 units over the whole target, with the origin at the top left, y down and angles in clockwise radians. Colours are straight `0xRRGGBBAA` in display space. The device handles premultiplication and sRGB targets.

```c
static ZeusVector ship;

static int setup(void) {
    size_t size;
    void *file = take_asset("ship.zvg", &size); /* fetched with fetchArrayBuffer */
    ship = zeusVectorFromFile(file, size);
    free(file);
    return ship && zeusVectorPrepare(WGPUTextureFormat_RGBA8Unorm) ? 0 : 1;
}

static void frame(double ms) {
    ZeusVectorStyle style = ZEUS_VECTOR_STYLE_INIT;
    style.bloom = 0.8f;
    style.persistence = 0.7f;
    zeusVectorBeginBatch(&style, 0x030922ff);
    zeusVectorDraw(ship, 640, 360, (float)(ms / 1000), 1);
    zeusVectorLine(60, 660, 190, 660, 2, 0x50fff0ff);

    WGPUSurfaceTexture target = WGPU_SURFACE_TEXTURE_INIT;
    wgpuSurfaceGetCurrentTexture(surface, &target);
    WGPUCommandEncoder encoder = wgpuDeviceCreateCommandEncoder(device, NULL);
    if (!zeusVectorEncode(encoder, target.texture))
        fprintf(stderr, "%s\n", zeusVectorError());
    /* Finish, submit and present as for any other frame. */
}
```

**Drawings.** `zeusVectorFromFile` takes a `.zvg` file that `zeus-cart vector` compiled. It is an ordinary file of the cartridge and is immutable once loaded. `zeusVectorFromSVG` takes UTF-8 and a byte length, and copies, parses, triangulates and uploads before it returns. `zeusVectorReplaceSVG` keeps the same handle and leaves the last good drawing in place if the new SVG is refused. Zero or false means failure and `zeusVectorError()` says why. The packer and the console run the same compiler.

**Batches.** `zeusVectorBeginBatch(style, clear)` starts a list on the calling thread. `zeusVectorEncode(encoder, texture)` records it into an encoder with no open pass, and neither submits nor presents. Pass the texture itself: a single-sample 2D render attachment in RGBA8Unorm or BGRA8Unorm, or their sRGB variants. Passes of the game's can come before and after it in the same encoder. With `ZEUS_VECTOR_LOAD` the batch is composited over what the texture holds and the clear colour is ignored. Keep a drawing alive until its batch is encoded. Call `zeusVectorPrepare(format)` while loading so that the device's pipelines are built before the first frame.

**Moving a drawing.** `zeusVectorDraw` rotates and scales about the drawing's origin, then translates. `zeusVectorDrawTransform` takes six floats `a,b,c,d,x,y` that map `(u,v)` to `(a*u + c*v + x, b*u + d*v + y)`, and a tint. A tint of `0xffffffff` keeps the paint. To move one piece, give a group or path an SVG `id`, look its number up once with `zeusVectorFindPart` and call `zeusVectorPart` just before drawing. The override is in the SVG's own coordinates, carries to the part's children and expires after that draw. Look part numbers up again after replacing a drawing. Draw the same drawing several times in a row and the device makes one instanced draw of it, unless the drawing has clip paths, group opacity or part overrides.

**Drawing directly.** `zeusVectorLine`, `Polyline`, `Polygon`, `Circle` and `Bezier` take coordinates. A circle with zero width is filled. For a compound path call `zeusVectorPath()`, then `MoveTo`, `LineTo`, `QuadTo`, `CurveTo` and `Close`, and finish with `zeusVectorFill(colour, evenOdd)` or `zeusVectorStroke(width, colour)`.

| Style field | Range | Effect |
| --- | --- | --- |
| `width` | 0.01–64 | Multiplier for immediate stroke and line widths |
| `intensity` | 0–16 | Brightness |
| `persistence` | 0–1 | Fraction of the previous phosphor image kept per batch |
| `bloom` | 0–8 | Strength of the soft halo |
| `jitter` | 0–16 | Largest displacement of the picture on each axis, in canvas units |
| `seed` | u32 | Change each frame for deterministic jitter |
| `falloff` | 0–16 | Gaussian falloff across direct line segments |

`ZEUS_VECTOR_ALIASED` draws the batch with one sample a pixel, straight into the target. It is for frames that are mostly sprites, and with `ZEUS_VECTOR_LOAD` it needs no intermediate image.

Combine `ZEUS_VECTOR_ADDITIVE`, `ZEUS_VECTOR_LOAD` and `ZEUS_VECTOR_RESET` in `flags` with one colour, `ZEUS_VECTOR_RGB` (the default), `GREEN`, `AMBER` or `WHITE`. Additive mode adds light where lines cross. A cartridge has one phosphor image. Use `RESET` for one batch at a scene cut.

**Artwork.** The format is a subset of [SVG 1.1](https://www.w3.org/TR/SVG11/). Give the document the SVG namespace and a size or a `viewBox`.

- Shapes, paths with arcs and Béziers, fills with nonzero or even-odd winding, strokes with joins, caps and dashes, linear and radial gradients, transforms, opacity, groups, local `use` references and clip paths.
- Convert text to paths. Images, animation, external resources, scripts, filters, patterns, markers, masks and blend modes other than normal are outside the profile. Clipping inside clip geometry is unsupported.
- Curves are flattened when a drawing is compiled. Draw artwork near the largest size it is shown at.
- A source is at most 2 MiB, with up to 32,768 XML nodes at a depth of 64. A drawing has at most 500,000 vertices, 1,500,000 indices, 16,384 parts and 255 gradient stops per paint. Clip and group nesting stops at 32.
- A batch is at most 1 MiB, with up to 65,536 instances, 24 million indices and 16 isolated opacity groups. Each group needs a full-size intermediate image. Geometry and targets count against the cartridge's GPU memory.

Compiling SVG is CPU work on the thread that calls. A drawing that changes every frame costs its whole compilation every frame: see [the measurements](../MEASUREMENTS.md#svg-vector-graphics-co-processor). Reuse compiled drawings for artwork that recurs, draw passing lines directly and rebuild only what needs new geometry. A player older than this device refuses its calls, so `zeusVectorFromSVG` returns zero there.

## Three.js

The console draws 3D scenes through the same Vulkan device as WebGPU. Start with [Orrery in C](examples/orrery/main.c) or [JavaScript](examples/orrery/main.js). Automaton loads a skinned robot, traverses the imported meshes and advances its animation in [JavaScript](examples/automaton/main.js), [C++23](examples/automaton/main.cpp) and [Rust](examples/automaton/main.rs).

Put `.glb` or `.gltf` files and their referenced buffers and images in `game/`. Both `zeus-cart pack` and `zeus-cart validate` check every model. Each original file is stored in checksummed Zstd frames. See the [Three.js guide](three.md) for the renderer, scene graph, model format, materials, lighting and shadow settings. The [shared API list](three.json) tracks the r188 subset.

## PixiJS

[`<pixi.hpp>`](include/pixi.hpp) for C++23 and `zeus::pixi` for Rust are [PixiJS 8](https://pixijs.com/8.x/guides)'s objects under their own names, so that a game written for PixiJS ports line by line. JavaScript cartridges import the console’s [Pixi-style objects](js/README.md#drawing-and-built-in-modules) from the built-in `zeus:pixi` module. The objects keep the scene in the game, and each frame they record one batch for the Sprite Co-Processor and the [vector device](#vector-graphics), which draw it on the GPU. [Drops](examples/pixi/main.cpp) is a PixiJS game ported to both languages, and [Sprites](examples/sprites/main.cpp) uses a sheet, an animation, particles, bitmap text and a render texture.

```js
const app = new Application();
await app.init({ background: 0x1099bb });
const texture = await Assets.load("mote.png");
const mote = app.stage.addChild(new Sprite(texture));
mote.anchor.set(0.5);
mote.position.set(app.screen.width / 2, app.screen.height / 2);
app.ticker.add((ticker) => {
    mote.rotation += 0.1 * ticker.deltaTime;
});
```

```cpp
#include <pixi.hpp>
using namespace pixi;
static Application app;

static Promise<void> game() {
    co_await app.init({.background = 0x1099bb});
    auto texture = co_await Assets::load("mote.ktx2");
    auto mote = app.stage->addChild(new Sprite(texture));
    mote->anchor.set(0.5f);
    mote->position.set(app.screen.width / 2, app.screen.height / 2);
    app.ticker.add([=](Ticker &ticker) {
        mote->rotation += 0.1f * ticker.deltaTime;
    });
}
PIXI_MAIN(game)
```

```rust
use zeus::pixi::*;

async fn game() -> zeus::Result<()> {
    let app = Application::new();
    app.init(ApplicationOptions { background: 0x1099bb, ..Default::default() }).await?;
    let texture = Assets::load("mote.ktx2").await?;
    let mote = app.stage().add_child(Sprite::new(&texture));
    mote.anchor().set(0.5);
    mote.position().set((app.screen().width / 2., app.screen().height / 2.));
    app.ticker().add(move |ticker| {
        mote.set_rotation(mote.rotation() + 0.1 * ticker.delta_time());
    });
    Ok(())
}
zeus::game!(game, zeus::pixi::play);
```

Start from `zeus-cart new --lang cpp` or `--lang rust` and replace the starter's source. `game` is what a PixiJS module does at its top level. It runs while the console shows its loading bar, and play starts when it returns.

**What is asynchronous.** The calls that return a promise in PixiJS return one here: `app.init`, `Assets.load`, `Assets.unload` and `Spritesheet.parse`. Everything else is synchronous, as there. In C++ `co_await` gives the value, and a rejection ends the game with a message, as an exception nobody catches would. Await `std::move(promise).result()` for a `zeus::Result` to handle it. In Rust each is a future of a `zeus::Result`. A ticker's listeners are first called after `game` returns, because the console sends no animation frames while a game loads.

**Objects.** `Application`, `Renderer`, `Ticker`, `Container`, `Sprite`, `AnimatedSprite`, `TilingSprite`, `NineSliceSprite`, `ParticleContainer` and `Particle`, `Graphics`, `BitmapText` and `BitmapFont`, `Texture`, `TextureSource`, `RenderTexture`, `Spritesheet`, `Assets`, `Point`, `Rectangle` and `Matrix`. A container has `position`, `scale`, `pivot`, `skew`, `rotation`, `angle`, `alpha`, `tint`, `visible`, `renderable`, `zIndex`, `sortableChildren`, `blendMode`, `label`, `width` and `height`, the child calls from `addChild` to `getChildByLabel`, and `toGlobal`, `toLocal`, `getBounds` and `getLocalBounds`.

| PixiJS | C++ | Rust |
| --- | --- | --- |
| `new Sprite(texture)` | `new Sprite(texture)` | `Sprite::new(&texture)` |
| `Sprite.from("a.png")` | `Sprite::from("a.png")` | `Sprite::from("a.png")` |
| `stage.addChild(sprite)` | `stage->addChild(sprite)` | `stage.add_child(&sprite)` |
| `sprite.x = 10` | `sprite->x = 10` | `sprite.set_x(10.)` |
| `sprite.rotation += 0.1` | `sprite->rotation += 0.1f` | `sprite.set_rotation(sprite.rotation() + 0.1)` |
| `sprite.width = 64` | `sprite->width = 64` | `sprite.set_width(64.)` |
| `sprite.scale.set(2, 3)` | `sprite->scale.set(2, 3)` | `sprite.scale().set((2., 3.))` |
| `sprite.tint = 0xff8800` | `sprite->tint = 0xff8800` | `sprite.set_tint(0xff8800)` |
| `sprite.blendMode = "add"` | `sprite->blendMode = "add"` | `sprite.set_blend_mode(BlendMode::Add)` |
| `texture.source.scaleMode = "nearest"` | `texture->source->scaleMode = "nearest"` | `source.set_scale_mode(ScaleMode::Nearest)` |
| `new Graphics().rect(0, 0, 9, 9).fill(0xff0000)` | `(new Graphics())->rect(0, 0, 9, 9).fill(0xff0000)` | `Graphics::new().rect(0., 0., 9., 9.).fill(0xff0000)` |
| `g.stroke({ color, width: 2 })` | `g->stroke({.color = color, .width = 2})` | `g.stroke(StrokeStyle { color, width: 2., alpha: 1. })` |
| `await Assets.load("sheet.json")` | `co_await Assets::load<Spritesheet>("sheet.json")` | `Assets::load_spritesheet("sheet.json").await?` |
| `sheet.textures["a.png"]` | `sheet->textures["a.png"]` | `sheet.texture("a.png")` |
| `new AnimatedSprite(sheet.animations.hop)` | `new AnimatedSprite(sheet->animations["hop"])` | `AnimatedSprite::new(&sheet.animation("hop"))` |
| `new BitmapText({ text, style })` | `new BitmapText({.text = text, .style = style})` | `BitmapText::new(text, style)` |
| `RenderTexture.create({ width, height })` | `RenderTexture::create({.width = w, .height = h})` | `RenderTexture::create(w, h)?` |
| `renderer.render({ container, target })` | `renderer.render({.container = c, .target = t})` | `renderer.render_to(&c, &t, true)` |
| `ticker.add(fn)`, `ticker.remove(fn)` | `ticker.add(fn, context)`, `ticker.remove(context)` | `let id = ticker.add(fn)`, `ticker.remove(id)` |

**Who owns an object.** JavaScript collects what nothing refers to. In C++ make objects with `new` and keep them in `auto` or `Ref<T>`, which counts who holds an object and deletes one nobody holds. A parent holds its children. In Rust every object is a handle, and a clone is the same object. A ticker that has started lasts until it is stopped, with what its listeners hold.

**Textures, sheets and fonts.** An image is a [KTX2 texture](#textures) listed under `"textures"` in the manifest, where PixiJS loads a PNG, so `Assets.load("mote.png")` becomes `Assets::load("mote.ktx2")`. Declare it `"srgb": false`: PixiJS blends in display space, and so does the device, which then converts nothing per pixel. On a Pi 5 that is the difference between 5,000 and 8,000 large sprites at 60 FPS: see [the measurements](../MEASUREMENTS.md#sprite-co-processor-and-the-pixijs-layer). Encode with straight (not premultiplied) alpha, for example `basisu -uastc -ktx2 mote.png` or `toktx --t2 --encode uastc mote.ktx2 mote.png`. A sprite sheet is TexturePacker's JSON, hash or array, with trimmed and rotated frames, anchors and animations. A bitmap font is BMFont's `.fnt`, as text or XML, with kerning. Both name their images as PNG files, and the loader reads the `.ktx2` of the same name beside them. Frames of a loaded sheet are also found by name with `Texture::from` and `Sprite::from`.

**What differs from PixiJS.**

- There is no `Text`, `HTMLText`, filter, mask, mesh or `eventMode`. Use `BitmapText` for text. For input, listen with `<web.h>` and ask `toLocal` or `getBounds().contains`.
- `antialias` smooths `Graphics` with four samples a pixel, and costs fill rate on a Pi. Sprites are filtered by their texture and do not need it. It is off unless asked for, as in PixiJS.
- `blendMode` is `normal`, `add`, `multiply` or `screen`, and applies to sprites and text. Shapes are always `normal`.
- A `Graphics` is compiled to triangles when its shapes change, and moved, scaled and tinted for free afterwards. Clearing and redrawing one every frame costs its compilation every frame. Its curves are flattened at the size they were drawn, and fills and strokes are plain colours.
- A `TilingSprite` repeats a whole texture, not a frame of a sheet.
- The picture is the console's suggested size unless `width` and `height` are given, and follows it as it changes. There is no `resolution`, `autoDensity` or `resizeTo`.
- C++ members are reached with `->`, and options are designated initializers in the order they are declared. With `-Wextra` add `-Wno-missing-designated-field-initializers`.
- Rust has setters where JavaScript assigns, `add_child` gives back what it was given, and a point takes one number or a pair: `scale().set(2.)`, `position().set((x, y))`.

**The device underneath.** [`<zeus_sprite.h>`](include/zeus_sprite.h) is the C API that both layers use, for a game with its own scene. Between `zeusVectorBeginBatch` and `zeusVectorEncode`, `zeusSpriteDraw(texture, flags, sprites, count)` records sprites of one texture, each a transform of the unit square, a rectangle of the texture from 0 to 1 and a tint. Sprites and drawings are drawn in the order recorded, in one render pass. The texture is any single-sample 2D texture of the game's with `TextureBinding` usage and a format that can be filtered, other than the target. The same header parses sprite sheets and bitmap fonts, lays out text, cuts nine-slice cells and builds paths into a drawing. A batch holds about 23,800 sprites. The PixiJS layer starts another when one is full, so a scene may hold more.

## Testing with no window

```sh
zeus2 game.zcart --headless --frames 120 --fixed-step 16.666667 --data target/test --dev-saves --screenshot shot.png --report report.json
```

Use a positive finite `--fixed-step MS` with a headless frame count. Frame times advance by MS from zero. Input starts at time zero and advances every 1/120 s. Scripted button changes take effect at their specified frame and hold between changes. A one-second replay including both endpoints gives 121 input samples at 30, 60 or 120 FPS. Without a fixed step, frame-count runs assume 60 pictures per second with two samples per frame after the first. Add `--ranks N` to cap Turbo at 1 to 64 ranks for a headless test. Wall clocks, threads and GPU scheduling still vary. Use `--seconds N` separately for wall-clock tests. The time budget begins when initialization finishes, even for an audio-only game.

The startup section reports the actual rank count in `ranks` and the combined memory ceiling in `ram_budget_bytes`. Headless stdout contains one JSON report. Logs and rumble diagnostics go to stderr. A trap, timeout or failed shutdown produces a nonzero exit status. Check `errors`, `undeclared_pipelines`, `presented`, first and last image hashes, `audio_frames` and `audio_peak` as appropriate. Zero pictures can be valid for sound or compute.

| Headless field | Meaning |
| --- | --- |
| `ready_ms` | Time to completed initialization |
| `startup_ms` | Time to first picture, zero without a picture |
| `play_ms` | Active play time |
| `elapsed_ms` | Total measured time including startup and shutdown |
| `fixed_step_ms` | Requested timestamp interval, otherwise null |
| `log` | The last 2,048 characters the game logged, including the reason for a trap |
| `log_cut` | True if the game logged more than 1 MiB. Standard error stops repeating the log there and `log` still holds its end |

`--input 60:a,90:,120:right+a` plays a controller: A is held from frame 60, nothing from frame 90, right and A from frame 120. A `--seconds` run turns frames as fast as it can, so there the plan follows the clock at 60 frames a second: A is held from one second in. The buttons are `a b x y lb rb select start guide ls rs up down left right`.

## While you work

See [development tools](development.md) for recording and replaying a session, debugging in VS Code or DevTools, profiling frames and checking GPU memory.

```sh
zeus2 game.zcart --watch --data target/test --dev-saves
```

The game starts again each time `zeus-cart pack` writes the file anew. A build that stops with a fault shows why and waits for the next one.

Always pass `--data DIR` in tests to keep your own library separate. `--dev-saves` requires an explicit data directory and a cartridge. It shares progress across builds of the same manifest ID under `DIR/dev-saves/`, independently for each player. It leaves normal saves, approvals and recent games alone. Use this only with projects you trust. Family restrictions and playtime accounting still apply.

Without this option, an unapproved update gets separate saves during headless and watch runs. The next normal launch still asks whether to share earlier progress.

In a window, `--seconds N --report FILE` measures how evenly pictures reach the screen, and counts the times the sound ran dry.
