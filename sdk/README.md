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

`sdk/examples` has more: `spin` (a triangle), `texture`, `input`, `save` (progress kept between runs), `tone` (sound), `orbit` (3D sound, for headphones), `compress`, and `stress` (shadows, many pipelines, a pipeline list).

## The interfaces

Each is a W3C or WHATWG interface under its own names, so its documentation is the web's (MDN). Where JavaScript has a promise or an object, C has a return value or a structure.

| Header | What |
|---|---|
| `<web.h>` | The frame loop, time, language, the log; `fetch` of the cartridge's files; saves (Origin Private File System); Compression Streams; gamepads and rumble; pointer, key, wheel and text events; pointer lock |
| `<webgpu/webgpu.h>` | WebGPU, as the standard C header has it. Shaders are SPIR-V (`WGPUShaderSourceSPIRV`) |
| `<webaudio.h>` | Web Audio: one context at 48 kHz, stereo, with AudioWorklet and decoding of FLAC, Ogg Vorbis and Ogg Opus |

The C library is wasi-libc: `malloc`, `printf`, `pthread` and the rest are there. A game has no files but its own (through `fetchArrayBuffer`) and its saves, no network, and no clock but `performanceNow` and the C library's.

### Lifecycle and saves

- **The game is told before it stops.** Save on `EVENT_PAGEHIDE`. The player allows two seconds for one final event dispatch on orderly exit, including `windowClose()`, restart, a time limit and watch reload. A timeout or trap fails the run. Checkpoint during play as well. A crash or power loss can prevent shutdown events. Use `EVENT_VISIBILITYCHANGE` and `documentHidden()` for pause and resume. The SDK suspends animation callbacks while hidden.
- **Saves are whole files.** `createWritable(path, data, size)` writes one, `getFile` reads one. A file in a folder needs the folder first: `getDirectoryHandle("slots")`, then `createWritable("slots/1", ...)`. Each game and player have 64 MiB and 4,096 entries. Check the return value. An oversized write returns false so you can retry a smaller checkpoint.
- **Each named save is independently compressed and checked.** The 64 MiB quota counts logical bytes. Write plain data directly. The broker verifies the requested file before returning any bytes, even for a size query. A missing name returns -1. If the file recorded in the catalog is missing or damaged, the game stops. Other slots are checked separately.
- **Start, Select and Guide belong to the console first.** Guide, Start with Select, and Start held for a second open the console's menu. A game sees Start (`buttons[9]`) and Select (`buttons[8]`) as pressed for one frame when the button is let go, never as held. Do not put an action on holding either, or on Guide.
- **The manifest's texts are short and plain.** A title has at most 100 characters and a description 2,000, with up to 16 content notes of 40; none may contain control characters or characters that change the direction of text.
- **Threads** are pthreads. Each is another instance of the program on the same memory.
- **What goes wrong is logged.** `printf`, `consoleLog`, WebGPU errors that no error scope caught and refused calls go to the player's standard error. A game that calls `exit` with a status, returns one from `main`, or traps, is reported to the player as stopped.

### Compression Streams

`COMPRESSION_FORMAT_ZSTD` requires the standard Zstd content checksum on every frame, including empty frames. This is the low 32 bits of XXH64 with seed zero. Zeus writes frames of up to 1 MiB of input and reads concatenated frames with a maximum window and decoded size of 8 MiB each. Larger inputs must be split across frames. Skippable frames have no checksum and are rejected.

`streamRead` releases bytes from a Zstd frame only after its checksum verifies. When it returns zero on an open stream, continue writing and draining. Close the writer when input ends and drain the reader through the end. The same rules apply to `compressArrayBuffer` and `decompressArrayBuffer`.

A missing or incorrect Zstd checksum, a gzip header or trailer checksum mismatch, a gzip length mismatch or a zlib Adler-32 mismatch stops the game even if it ignores the API result. Raw DEFLATE has no checksum. Ordinary malformed input still returns a stream error or a null buffer.

## Cartridge profile

Version 3 replaces the old ZIP container with independent Zstd frames. The worker verifies the directory, manifest, WASM, shaders, pipelines, textures and all other files before starting the game. A later `fetchRange` of a large file decompresses only the requested blocks that are absent from the cache. SHA-256 of the packed cartridge still identifies a build for save isolation.

The first decoded bytes are `ZCART3\r\n`, the directory JSON length as a little-endian `u32`, then a UTF-8 JSON array of `[path, decoded_byte_count]` pairs with `manifest.json` first. File contents follow in directory order. The directory and each file start a new frame. Each frame decodes to exactly 1 MiB except the last frame of each object. Empty files have one checked empty frame. The limits are 65,536 files, 80 MiB of directory JSON, 64 KiB of manifest and 8 GiB each for the packed cartridge and total decoded file data.

Compile for `wasm32-wasip1-threads`. The SDK enables shared memory, SIMD, bulk memory and pthreads. Pointers, handles, table indexes and `size_t` are 32 bits. The integer type `i64` remains available for arithmetic and large file offsets. Set `ZEUS_MAX_MEMORY` in bytes to override the 2 GiB SDK default. A single linear memory has a 4 GiB address space and must fit the host budget.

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

Use a positive finite `--fixed-step MS` with a headless frame count. Frame and scripted device timestamps become 0, MS, 2 × MS and so on. Wall clocks, threads and GPU scheduling still vary. Use `--seconds N` separately for wall-clock tests. The time budget begins when initialization finishes, even for an audio-only game.

Headless stdout contains one JSON report. Logs and rumble diagnostics go to stderr. A trap, timeout or failed shutdown produces a nonzero exit status. Check `errors`, `undeclared_pipelines`, `presented`, first and last image hashes, `audio_frames` and `audio_peak` as appropriate. Zero pictures can be valid for sound or compute.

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
