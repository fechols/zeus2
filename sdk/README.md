# Making a game for Zeus 2

Zeus 2 packs a wasm32 program, SPIR-V 1.6 shaders and game data in one `.zcart` file. The console compiles the program and prepares its declared shaders before the first frame.

## What you need

- [wasi-sdk 35](https://github.com/WebAssembly/wasi-sdk/releases), at `$WASI_SDK` (by default `~/opt/wasi-sdk-35.0-x86_64-windows` or `~/opt/wasi-sdk-35.0-x86_64-linux`).
- `glslc` and `spirv-val` from the Vulkan SDK to rebuild shader binaries. The starter and examples build without them.
- `zeus-cart` and `zeus2`, built as the main README says.

Run the POSIX shell scripts in Git Bash on Windows.

## A first picture

Create a project that changes the background colour every frame. It uses WebGPU without any shaders.

```sh
zeus-cart new mygame
sh sdk/dev.sh mygame
```

`sdk/dev.sh` builds and packs the project, starts it with `--watch --dev-saves` and rebuilds whenever you save a file in the project or the SDK. A build that fails leaves the previous cartridge running. It looks for `main.c`, `main.cpp`, `main.cc` or `main.cxx`, passes any further arguments to the compiler (`sh sdk/dev.sh mygame mygame/world.c -g`) and keeps its cartridge and data in `mygame/.zeus`. It needs GNU `find`, which Git Bash includes.

Keep `zeus2` and `zeus-cart` together beside the packaged `sdk` folder. In a source checkout the script uses `target/release`. Set `ZEUS_BIN` to choose the folder explicitly. It takes precedence over `$CARGO_TARGET_DIR/release` and both default locations.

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

`sdk/examples` has more: `spin` (a triangle), `texture`, `input`, `save` (progress kept between runs), `tone` (sound), `orbit` (3D sound, for headphones), `compress`, `stress` (shadows, many pipelines, a pipeline list) and [Flight](examples/flight) (120 Hz controls and a Turbo renderer).

## The interfaces

The web interfaces follow W3C or WHATWG naming. Zeus adds an input history and optional Turbo messaging. Where JavaScript has a promise or an object, C has a return value or a structure.

| Header | What |
|---|---|
| `<web.h>` | The frame loop, time, language, the log; `fetch` of the cartridge's files; saves (Origin Private File System); Compression Streams; gamepads and rumble; pointer, key, wheel and text events; pointer lock |
| `<turbo.h>` | Rank identity, frame pacing and local message passing |
| `<webgpu/webgpu.h>` | WebGPU, as the standard C header has it. Shaders are SPIR-V (`WGPUShaderSourceSPIRV`) |
| `<webaudio.h>` | Web Audio: one context at 48 kHz, stereo, with AudioWorklet and decoding of FLAC, Ogg Vorbis and Ogg Opus |

The C library is wasi-libc: `malloc`, `printf`, `pthread` and the rest are there. A game has no files but its own (through `fetchArrayBuffer`) and its saves, no network, and no clock but `performanceNow` and the C library's.

### Lifecycle and saves

- **The game is told before it stops.** Save on `EVENT_PAGEHIDE`. The player allows two seconds for one final event dispatch on orderly exit, including `windowClose()`, restart, a time limit and watch reload. A timeout or trap fails the run. Checkpoint during play as well. A crash or power loss can prevent shutdown events. Use `EVENT_VISIBILITYCHANGE` and `documentHidden()` for pause and resume. The SDK suspends animation callbacks while hidden.
- **Saves are whole files.** `createWritable(path, data, size)` writes one, `getFile` reads one. A file in a folder needs the folder first: `getDirectoryHandle("slots")`, then `createWritable("slots/1", ...)`. Each game and player have 64 MiB and 4,096 entries. Check the return value. An oversized write returns false so you can retry a smaller checkpoint.
- **Each named save is independently compressed and checked.** The 64 MiB quota counts logical bytes. Write plain data directly. The broker verifies the requested file before returning any bytes, even for a size query. A missing name returns -1. If the file recorded in the catalog is missing or damaged, the game stops. Other slots are checked separately.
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

Set `"turbo": true` in the v3 manifest and compile with `ZEUS_TURBO=1`. To try [Flight](examples/flight), run these commands from the project root with the player and packer on PATH.

```sh
mkdir -p target/flight
cp sdk/examples/flight/game/manifest.json target/flight/
ZEUS_TURBO=1 sh sdk/build.sh -o target/flight/main.wasm sdk/examples/flight/main.c
zeus-cart pack target/flight -o target/flight.zcart
zeus2 target/flight.zcart
```

The player compiles the program once. Each rank runs its own constructors and `main` on a thread pinned to a different available physical core. It prefers faster cores, leaves one core free on hosts with more than four and runs at most 64 ranks. Use `turboRank()` and `turboCount()` from [turbo.h](include/turbo.h) to assign roles. Handle the one-rank case. Every rank has a private 4 GiB address space. Pages count against the cart budget as memory grows. A pointer only makes sense in the rank that owns it.

- **Timing.** Rank 0 paces animation by default. Call `turboSetFrameRank(rank)` to select the presenter. The player waits only for that rank's animation turn. Other ranks can keep working through VSync, wait for input or receive the latest animation time when ready. Slow ranks skip intermediate animation callbacks. A fixed-step headless replay advances input with its frame clock, so the presenter should drain available ticks without waiting for a future one. The presenter also gets one animation turn when the game is paused. Keep that turn from blocking on `waitInputTick` or on a rank that sleeps in it: the picture returns only when that turn ends.
- **Devices.** All ranks can use the shared GPU, audio context, input and saves. Coordinate access to the single display surface and audio context. Pass device handles by value. Each rank has its own listener queue. GPU futures and audio completions go to the registering rank. Return from `main` to run listeners and animation callbacks. A long-running loop can read its own input history directly. The SDK can start an AudioWorklet helper in the creating rank's memory. Other pthread creation in Turbo fails.
- **Messages.** Use `turboTrySend` and `turboTryRecv` with a peer and port for small updates. A successful send copies up to 4096 bytes. `TURBO_AGAIN` means the receiver has no matching message or the destination queue is full. Each rank has 256 queue slots and 256 request slots. For larger transfers use `turboSendRecv` or post `turboIRecv` and `turboISend` and complete the requests before reusing buffers. The header also provides blocking calls, probe, cancellation, wait-any, wait-all, broadcast, scatter, gather, reduce and an explicit barrier. `turboCancel` returns `TURBO_OK` for a request it withdrew and `TURBO_COMPLETED` for one that had already finished, whose buffer is then in use. Agree on participants, ports and ordering. All ranks must participate in a barrier.
- **Exit.** Returning zero from `main` with no registered listeners or animation callbacks retires that rank. A peer can drain buffered messages and then receives `TURBO_CLOSED`. A trap, a nonzero return, `exit` or `windowClose()` ends the cart. On orderly shutdown the console wakes input and message waiters and dispatches `EVENT_PAGEHIDE` to active listeners. Use a single writer for each save file.

### Compression Streams

`COMPRESSION_FORMAT_ZSTD` requires the standard Zstd content checksum on every frame, including empty frames. This is the low 32 bits of XXH64 with seed zero. Zeus writes frames of up to 1 MiB of input and reads concatenated frames with a maximum window and decoded size of 8 MiB each. Larger inputs must be split across frames. Skippable frames have no checksum and are rejected.

`streamRead` releases bytes from a Zstd frame only after its checksum verifies. When it returns zero on an open stream, continue writing and draining. Close the writer when input ends and drain the reader through the end. The same rules apply to `compressArrayBuffer` and `decompressArrayBuffer`.

A missing or incorrect Zstd checksum, a gzip header or trailer checksum mismatch, a gzip length mismatch or a zlib Adler-32 mismatch stops the game even if it ignores the API result. Raw DEFLATE has no checksum. Ordinary malformed input still returns a stream error or a null buffer.

## Cartridge profile

Version 3 replaces the old ZIP container with independent Zstd frames. The worker verifies the directory, manifest, WASM, shaders, pipelines, textures and all other files before starting the game. A later `fetchRange` of a large file decompresses only the requested blocks that are absent from the cache. SHA-256 of the packed cartridge still identifies a build for save isolation.

The first decoded bytes are `ZCART3\r\n`, the directory JSON length as a little-endian `u32`, then a UTF-8 JSON array of `[path, decoded_byte_count]` pairs with `manifest.json` first. File contents follow in directory order. The directory and each file start a new frame. Each frame decodes to exactly 1 MiB except the last frame of each object. Empty files have one checked empty frame. The limits are 65,536 files, 80 MiB of directory JSON, 64 KiB of manifest and 8 GiB each for the packed cartridge and total decoded file data.

Compile for `wasm32-wasip1-threads`. The SDK enables shared memory, SIMD, bulk memory and pthreads. Pointers, handles, table indexes and `size_t` are 32 bits. The integer type `i64` remains available for arithmetic and large file offsets. The SDK sets a 4 GiB maximum for a linear memory. An ordinary cartridge can set a smaller `ZEUS_MAX_MEMORY` in bytes. Existing binaries keep their linked maxima.

**All cartridges have a single ceiling of 80% of the host's physical RAM.** The console charges initial memory and growth in 64 KiB WASM pages. Ordinary pthreads share one memory. In Turbo, every rank's private pages count against the same total. Shared graphics memory also draws on that allowance. Exceeding the initial budget prevents launch. A growth request over budget fails with the WASM `memory.grow` failure value. Check allocations even below that limit. The worker's process limit includes runtime overhead and the host may have less RAM available.

The packer and worker check import and export signatures. Export `main` with no parameters or two i32 parameters and a void or i32 result. An optional `_initialize` takes no parameters and returns nothing. Without `__web_frame(f64) -> void`, the program finishes after `main`. For pthreads, import shared `env.memory` and export `wasi_thread_start(i32, i32) -> void`. On systems with integrated graphics, including Pi 5, GPU resources and WASM memory draw from the same allowance.

The player has no network API. Fetch reads from this cartridge only. WASI socket imports are rejected. `queryLocalFonts` returns one common face, Noto Sans Regular. Call `fontDataBlob(0, ...)` for the 569,208-byte TrueType file. Package any additional fonts the game needs, including East Asian outlines, as game assets. The game cannot enumerate installed host fonts.

## The manifest

| Key | |
|---|---|
| `version` | 3 |
| `id` | Stable ID such as `org.example.game`. Sharing normal saves across builds requires player approval |
| `title`, `description` | Shown on the shelf. `translations` holds others by language: `{"de": {"title": "..."}}` |
| `age` | The youngest player it is for, in years. `content` lists why, in words |
| `entry` | The program. It exports `main` |
| `turbo` | Optional boolean, defaults to false. Set to true for private ranks |
| `shaders` | Every `.spv` file in the game: all are built before play |
| `pipelines` | A pipeline list (below) |
| `textures` | Each `.ktx2` file and its kind: `{"picture.ktx2": {"kind": "rgba", "srgb": true}}` |
| `cover` | One of the textures, up to 1024 by 1024, for the shelf |

A key the console does not know is an error, and so is a program, a shader or a `.ktx2` texture in the folder that the manifest does not name. Other files are the game's data, for `fetchArrayBuffer`.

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

A texture is UASTC in a KTX2 file, one file for every GPU. The console transcodes it to what its GPU reads: `fetchArrayBuffer("picture.ktx2?info", ...)` gives a `TextureInfo` with the format, and `"picture.ktx2?level=0&layer=0"` gives that image ready for `wgpuQueueWriteTexture`. `sdk/examples/texture` shows it.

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

`--input 60:a,90:,120:right+a` plays a controller: A is held from frame 60, nothing from frame 90, right and A from frame 120. The buttons are `a b x y lb rb select start guide ls rs up down left right`.

## While you work

```sh
zeus2 game.zcart --watch --data target/test --dev-saves
```

The game starts again each time `zeus-cart pack` writes the file anew. A build that stops with a fault shows why and waits for the next one.

Always pass `--data DIR` in tests to keep your own library separate. `--dev-saves` requires an explicit data directory and a cartridge. It shares progress across builds of the same manifest ID under `DIR/dev-saves/`, independently for each player. It leaves normal saves, approvals and recent games alone. Use this only with projects you trust. Family restrictions and playtime accounting still apply.

Without this option, an unapproved update gets separate saves during headless and watch runs. The next normal launch still asks whether to share earlier progress.

In a window, `--seconds N --report FILE` measures how evenly pictures reach the screen, and counts the times the sound ran dry.
