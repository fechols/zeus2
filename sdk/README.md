# Making a game for Zeus 2

Zeus 2 packs a wasm32 program, SPIR-V 1.6 shaders and game data in one `.zcart` file. The console compiles the program and prepares its declared shaders before the first frame.

## What you need

- [wasi-sdk 35](https://github.com/WebAssembly/wasi-sdk/releases), at `$WASI_SDK` (by default `~/opt/wasi-sdk-35.0-x86_64-windows` or `~/opt/wasi-sdk-35.0-x86_64-linux`).
- `glslc` and `spirv-val` from the Vulkan SDK, if the game draws.
- `zeus-cart` and `zeus2`, built as the main README says.

The scripts are POSIX shell: on Windows they run in Git Bash.

## The smallest game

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
{"version":2,"id":"org.example.hello","title":"Hello","age":0,"entry":"main.wasm"}
```

```sh
sh sdk/build.sh -o game/main.wasm main.c
zeus-cart pack game -o hello.zcart
zeus2 hello.zcart
```

`zeus-cart new mygame` writes that source and manifest into a new folder `mygame`.

`sdk/examples` has more: `spin` (a triangle), `texture`, `input`, `tone` (sound), `compress`, and `stress` (shadows, many pipelines, a pipeline list).

## The interfaces

Each is a W3C or WHATWG interface under its own names, so its documentation is the web's (MDN). Where JavaScript has a promise or an object, C has a return value or a structure.

| Header | What |
|---|---|
| `<web.h>` | The frame loop, time, language, the log; `fetch` of the cartridge's files; saves (Origin Private File System); Compression Streams; gamepads and rumble; pointer, key, wheel and text events; pointer lock |
| `<webgpu/webgpu.h>` | WebGPU, as the standard C header has it. Shaders are SPIR-V (`WGPUShaderSourceSPIRV`) |
| `<webaudio.h>` | Web Audio: one context at 48 kHz, stereo, with AudioWorklet and decoding of the usual formats |

The C library is wasi-libc: `malloc`, `printf`, `pthread` and the rest are there. A game has no files but its own (through `fetchArrayBuffer`) and its saves, no network, and no clock but `performanceNow` and the C library's.

Things worth knowing:

- **The game is told before it stops.** Listen for `EVENT_PAGEHIDE` and save there: the game has two seconds. `EVENT_VISIBILITYCHANGE` says that the player has paused or come back (`documentHidden()`); while paused the game gets no frames.
- **Saves are whole files.** `createWritable(path, data, size)` writes one, `getFile` reads one. A file in a folder needs the folder first: `getDirectoryHandle("slots")`, then `createWritable("slots/1", ...)`. A game and player have 64 MiB and 4,096 entries.
- **Threads** are pthreads. Each is another instance of the program on the same memory.
- **What goes wrong is logged.** `printf`, `consoleLog`, WebGPU errors that no error scope caught and refused calls go to the player's standard error. A game that calls `exit` with a status, returns one from `main`, or traps, is reported to the player as stopped.

## Cartridge profile

Compile for `wasm32-wasip1-threads`. The SDK enables shared memory, SIMD, bulk memory and pthreads. Pointers, handles, table indexes and `size_t` are 32 bits. The integer type `i64` remains available for arithmetic and large file offsets. Set `ZEUS_MAX_MEMORY` in bytes to override the 2 GiB SDK default. A single linear memory has a 4 GiB address space and must fit the host budget.

The player has no network API. Fetch reads from this cartridge only. WASI socket imports are rejected. `queryLocalFonts` returns one common face, Noto Sans Regular. Call `fontDataBlob(0, ...)` for the 569,208-byte TrueType file. Package any additional fonts the game needs, including East Asian outlines, as game assets. The game cannot enumerate installed host fonts.

## The manifest

| Key | |
|---|---|
| `version` | 2 |
| `id` | The game's own name, as `org.example.game`. Saves follow it |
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

Cartridge modules must be little-endian SPIR-V **exactly 1.6**. Use the same format for shader files and `WGPUShaderSourceSPIRV`. WGSL is unavailable to games. `zeus-cart pack` checks the SPIR-V header and validates the module with Naga. Device features and limits still apply. When migrating a game, recompile its shaders from source and regenerate its pipeline list. Editing the version word alone can leave invalid interfaces.

A pipeline takes a driver a moment to build, which is a stutter if it happens in play. Record what the game builds and ship the list, and the console builds them all behind the loading screen:

```sh
zeus2 game.zcart --headless --data target/test --seconds 30 --record-pipelines game/pipelines.bin
```

Then name it in the manifest (`"pipelines": "pipelines.bin"`) and pack again. A pipeline that is not in the list still works, and is counted as `undeclared_pipelines` in a report. Run `sh tools/check-examples.sh record` to rebuild the SDK shaders and pipeline lists or `sh sdk/examples/stress/build.sh record` for the stress variants.

## Textures

A texture is UASTC in a KTX2 file, one file for every GPU. The console transcodes it to what its GPU reads: `fetchArrayBuffer("picture.ktx2?info", ...)` gives a `TextureInfo` with the format, and `"picture.ktx2?level=0&layer=0"` gives that image ready for `wgpuQueueWriteTexture`. `sdk/examples/texture` shows it.

## Testing with no window

```sh
zeus2 game.zcart --headless --frames 120 --data /tmp/data --screenshot shot.png --report report.json
```

The run fails if the game does. The report has the time to the first picture, frame times, the hash of the first and last pictures, `errors` (what the log holds of the game's mistakes) and `undeclared_pipelines`. Always give `--data` in a test, or the run uses your own saves and settings.

`--input 60:a,90:,120:right+a` plays a controller: A is held from frame 60, nothing from frame 90, right and A from frame 120. The buttons are `a b x y lb rb select start guide ls rs up down left right`.

## While you work

```sh
zeus2 game.zcart --watch
```

The game starts again each time `zeus-cart pack` writes the file anew. A build that stops with a fault shows why and waits for the next one.

In a window, `--seconds N --report FILE` measures how evenly pictures reach the screen, and counts the times the sound ran dry.
