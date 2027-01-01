# Changes

## 0.3.0

January 1, 2027. [Zeus 2 V0.3](https://github.com/fechols/zeus2/releases/tag/v0.3) brings JavaScript, wasm64 and new development tools to the Windows x64, Linux x64 and Raspberry Pi 5 players. The SDK includes the packer for each platform. Existing wasm32 cartridges and their saves continue to work. See the [release review](RELEASE_REVIEW.md#030-release) for hardware coverage.

- The [debugging guide](sdk/development.md) covers JavaScript inspection, LLDB, the VS Code extension and full-width wasm64 memory inspection over DAP. Only explicit debugger flags open a loopback listener in the launcher. Cartridge workers stay offline.
- Record an input and timing trace with `--record`. Include starting saves only with `--record-saves`. Replay writes go to temporary storage.
- Capture CPU profiles and GPU frame logs, and query GPU memory use from JavaScript, C, C++ or Rust.
- Save a controller layout with each profile. Assign profiles or guests to four ports for the session while the primary profile keeps the saves.
- Stream FLAC, Ogg Vorbis and Ogg Opus. Package AV1 video, alternate audio tracks and subtitles together with `zeus-cart film` for synchronized playback.
- The [Three.js r188 subset](sdk/three.md) adds scene graphs, animation, editable glTF scenes and native rendering. Try the Orrery and Automaton examples.
- Native Rapier 2D and 3D physics runs asynchronously for JS, C, C++ and Rust. The [physics guide](sdk/physics.md) covers stepping, snapshots, queries, contact hooks, controllers, joints and deformables. Try [Twin Gravity](sdk/examples/js-physics/game/main.js).
- V8 replaces Zap in the standalone player. Existing ZCART3 wasm32 cartridges still run. Native wasm64 cartridges use a 64-bit host ABI with threaded C, C++ and Rust SDKs.
- JavaScript cartridges use ES modules, local assets and saves, WebGPU with declared SPIR-V, native drawings, audio and AV1. They can load approved Wasm helpers of either width, pass shared buffers to Workers and run audio processors in isolated worklets.
- Turbo supports JavaScript, wasm32 and wasm64 with a private isolate per rank. The SDK includes a JS starter, Worker and Turbo examples, and setup scripts for the memory64 toolchain.
- The boot and loading screens credit V8 below the Zeus logo. The player stays self-contained. See [player sizes](README.md#player-sizes).

## 0.2.1

December 29, 2026. One fix for fullscreen on a Wayland desktop, as on Raspberry Pi OS. Cartridges and the SDK are as in 0.2.0.

Downloads: a packed player for Windows x64, Linux x64 and Raspberry Pi 5, the SDK with `zeus-cart` for all three, and the player's source.

- Fixed the fullscreen picture after the display changes on a Wayland desktop. Plugging in another monitor resets the desktop to that monitor's own mode, and the picture stayed at it, 4K or stretched. The player now asks for its mode again.

## 0.2.0

December 28, 2026. Vector graphics and sprites: the SVG Vector Graphics Co-Processor, the Sprite Co-Processor and PixiJS's API for C++23 and Rust. Cartridges made for 0.1.0 play unchanged.

Downloads: a packed player for Windows x64, Linux x64 and Raspberry Pi 5, the SDK with `zeus-cart` for all three, and the player's source.

- Fixed writes of no bytes at an address that is not a multiple of 8, which cleared up to 7 bytes of the game's memory. An empty data segment was enough.
- Added the SVG Vector Graphics Co-Processor. A game draws SVG artwork compiled by `zeus-cart vector`, SVG it writes while it plays and immediate lines and paths, with optional phosphor glow and trails, into its own WebGPU encoder. See [Vector graphics](sdk/README.md#vector-graphics), `<zeus_vector.h>`, `zeus::vector` and the Ionwake example.
- The packed player grows by 252,416 bytes on Windows x64 and 222,980 bytes on the Pi 5, about 3.9%. The compiler is `usvg`, `tiny-skia-path` and `lyon_tessellation`. Its shaders are SPIR-V built ahead of time, so the player still has no shader compiler.
- Added PixiJS's API for C++23 (`<pixi.hpp>`) and Rust (`zeus::pixi`): `Application`, `Container`, `Sprite`, `AnimatedSprite`, `TilingSprite`, `NineSliceSprite`, `ParticleContainer`, `Graphics`, `BitmapText`, `RenderTexture`, `Spritesheet`, `Assets` and `Ticker`, under PixiJS 8's names, so that a game written for PixiJS ports line by line. What PixiJS awaits is awaited: `app.init`, `Assets.load` and `Spritesheet.parse`. Images are KTX2 textures. `Text`, filters, masks and pointer events on objects are not there. See [PixiJS](sdk/README.md#pixijs) and the Drops and Sprites examples, each in both languages.
- Added the Sprite Co-Processor beneath it. A vector batch takes lists of textured sprites, drawn among its drawings in the order recorded and in the same pass, with nearest or linear filtering, repeat, and normal, add, multiply and screen blending. `<zeus_sprite.h>` also reads TexturePacker sheets and BMFont fonts, lays out text and builds paths.
- A vector batch with `ZEUS_VECTOR_ALIASED` is drawn with one sample a pixel, straight into its target.
- A C++ coroutine can return `zeus::Future`. Rust has `zeus::keyboard` and `zeus::pointer` to read an event's fields, and `Adapter::device_with_features`.

## 0.1.0

December 28, 2026. The first release: an offline console for Windows, Linux and Raspberry Pi 5 that plays version 3 `.zcart` cartridges (WASM32, SPIR-V 1.6, WebGPU, Web Audio), each in a process of its own.

Downloads: a packed player for Windows x64, Linux x64 and Raspberry Pi 5, the SDK with `zeus-cart` for all three, and the player's source.

### Display, async work and isolation

- Games can choose a render height, opt into wider pictures up to 32:9 and switch among integer, point, bilinear, bicubic and FSR1 scaling. Spin and Stress respond to live aspect changes. The new FXAA example filters the scene before drawing its HUD.
- The display settings and pause menu can simulate narrower or wider monitors. `--display-size WIDTHxHEIGHT` overrides the aspect for one run, including headless tests. Both fullscreen modes keep ultrawide desktops at their current resolution.
- Added opt-in asynchronous GPU uploads, surface configuration and Web Audio preparation. The standard WebGPU functions and existing cartridge imports stay available.
- C++23 and Rust can await animation timestamps, decoded video frames, decoder capacity and audio source completion. Games can reset rumble and listen for sensor, pointer lock and audio state events.
- Suspending an audio context before it first renders notifies its state listeners. The context starts and stops then, but reads as suspended before and after, so the change went unreported.
- A starting game shows the console's mark over a loading bar and no words. The bar covers the whole launch: copying and verifying the cartridge, compiling the program, the GPU device, shaders, pipelines and the game's own loading. Each stage gets the share it took the last time that cartridge was launched. Games can report their own loading with `zeusLoadingProgress`.
- Cartridge isolation now covers library inspection, live previews, play and the console's handling of worker replies.
  - A shader that passes a texture or sampler to a function is still checked against the pipeline's layout. A layout must also show each binding to the stage that uses it, and have room for the shader's immediates.
  - The console creates and clears the shared images. It exports them to the worker and accepts only a generation and slot in return. A game that destroys a surface texture cannot close the console's copy.
  - Games do not run on a software Vulkan driver (lavapipe, SwiftShader) unless Zeus is started with `--software-gpu` or `ZEUS_SOFTWARE_GPU=1`. There a game's shaders run as code in the game's process.
  - The console checks the manifest, bounds messages and tracks frame order. Only the console can authorize a preview to publish its saves.
  - The packer and runtime enforce the same import signatures. Zap uses a guarded compilation profile for games and checks function indices on indirect calls.
- Rust listeners waiting for GPU device loss no longer delay shutdown. Final saves still run through the shared event loop.
- Windowed gameplay requires a Vulkan FIFO swapchain and requests triple buffering by default. Games can set `"buffering": "double"` in the manifest to request lower latency. The menu remains available when the renderer falls back to software.
- AudioWorklet output stays on the audio timeline after a processor stall. The Pi has an extra 8 ms of playback reserve.
- On ARM64, Zeus checks multi-byte stores before writing across the end of Wasm memory.
- Rust joins C and C++ as a game language. The packaged SDK includes Cargo bindings, project creation and hot reload.
- Rebuild games against the new async ABI. C uses `WebPromise`, C++23 adds owning handles and coroutine futures, and Rust uses `Future` and `Arc`. WebGPU keeps `WGPUFuture` and requires async pipeline creation.
- Asset, storage, compression, audio and video work can overlap gameplay. Checkpoints commit in order and the console drains final saves during shutdown.
- Windowed games use display-synchronized FIFO. Display refresh replaces No limit. Headless runs drain asynchronous GPU copies in order.

What changed since the last development build:

### For players

- Every in-app Close command asks first, with Cancel selected. Back cancels. Closing the window from the operating system skips this prompt.
- Removing a player and backing up, restoring, recovering or deleting saves each ask first. A backup or restore names the day of the copy it replaces.
- A wrong PIN says so. A new PIN is 4 to 12 digits and typed twice; after five wrong tries each further try waits, from 30 seconds to an hour.
- With a PIN set, the shelf still lets a player switch to a profile that is no less restricted.
- Button hints name the buttons of the controller in use (Xbox, PlayStation, Nintendo) or the keys.
- "Fullscreen windowed" keeps the desktop's resolution and scales the game to fit. F11 and Alt+Enter switch between a window and whichever fullscreen was used last.
- Delete, restore, recovery and sharing with a new build stop if Zeus cannot keep an undo copy. A verified backup can replace damaged local saves after a separate confirmation.
- Zeus checks for a missing drive or a changed backup before it starts copying. Closing the window waits for a save operation already in progress.
- Games without cover art have individual pixel-art cartridges. Changing tabs or searching starts at the top of the results.
- A game that stops says why. Zeus keeps its last five game reports and leaves other files in the reports folder alone.
- Sound files are FLAC, Vorbis or Opus only.
- A screenshot says where it was saved. When the day's play time ends the shelf says so, and covers stay visible.
- A new console starts in the system's language. Start returns from the pause menu to the game. The mouse pointer hides until the mouse moves. On the on-screen keyboard the left face button erases, Start accepts, and up and down stay in their column.
- A pen taps as a finger does. On a touch screen a finger that moves scrolls the shelf and the lists, and three fingers open the console's menu in a game.
- Settings and the pause menu name the buttons that leave them. F12 saves the shelf's own screen when no game is on.
- Backing up, restoring and deleting saves no longer stop the picture on a slow drive.
- A display that refuses a mode says so, and the console stays in a window.
- The on-screen keyboard has the letters of the console's language besides A to Z: Cyrillic, and the accented letters of German, French, Spanish, Portuguese and Polish.
- What goes wrong with saves, settings, a screenshot or a display mode is said in the player's language.
- The window that says why the console did not start speaks the system's language.
- With high contrast the loading bar's track and the waiting squares are seen.
- The system is asked for typed text only while a field of the console's is open, so its own on-screen keyboard or input method stays away from the shelf.
- Zeus 2 says in a window why it could not start, and on a processor without AVX2 says that instead of crashing.
- Translations: corrected German, Russian, Polish and French strings; "Favourites" and "Recent" tabs.

### Safety

- Sound a game makes is limited before the speakers: the volume and mute settings hold whatever the game outputs.
- Shaders that decorate through SPIR-V decoration groups are refused (their bindings were not checked).
- A pipeline layout whose texture dimension, sample type, multisampling, storage format or sampler kind differs from the shader's is refused.
- The GPU memory budget counts what the driver really holds, so a released texture kept alive by a view is still counted.
- Shared pictures are limited to 4096 pixels a side and to sRGB views of the same format; a submission with one bad command buffer consumes none.
- Windows: the game's job has no access to the clipboard, the display settings, other windows or the session's end, and profiles left by a console that did not end in order are removed at the next start.
- Only one console runs on a library, including headless runs and developer sessions. Setting the clock back does not give a second day of play time.
- A cartridge's title and descriptions are limited in length and may not contain control or direction-changing characters.
- `random_get` fills requests of any length.
- Raspberry Pi: compiled code is flushed from the instruction cache before it runs.

### For developers

- Games can decode 8-bit SDR AV1 up to 4K with `<webcodecs.h>`, copy native planes or upload to WebGPU textures. Every coded frame needs at least two tiles. See the [SDK video guide](sdk/README.md#av1-video) for encoding, the local IVF, WebM and MP4 reader and a playable example.
- The player distribution includes rav1d-safe under AGPL-3.0-only. Include the [matching source and notices](README.md#licence) with releases. The SDK and separate packer retain their MIT grant.
- `tools/build.py --out` packs release players with UPX 5.3.1 on Windows, Linux and Pi 5. Use `--no-upx` for an unpacked copy. The SDK tool stays unpacked.
- `zeus-cart --help` and `--version`; errors name the file; a packed cartridge is readable by everyone on Linux; `.DS_Store`, `Thumbs.db` and `desktop.ini` are not packed.
- `sdk/build.sh` works from a path with spaces, finds the WASI SDK on macOS and arm64 hosts, and says when it is missing.
- `sdk/dev.sh` finds both executables beside the packaged SDK. A failed build keeps the last working game running.
- `zeus2 --version` and `--help`.
- `tools/build.py --out` writes `THIRD-PARTY.txt` for the player. With `--cart` it stages the SDK and `THIRD-PARTY-zeus-cart.txt`, including the packer's optional dependencies.
- Render pipelines with pipeline constants are refused, as compute pipelines were.
- `wgpuTextureGetFormat`, `wgpuTextureGetDimension`, `wgpuTextureGetUsage` and `wgpuBufferGetUsage` answer.
- An AudioParam released by the game and asked for again is a new handle, not the stale one.
- A ninth example, `save`, shows progress kept between runs.
- `web.h` says how many frame callbacks and listeners there can be.
- `cancelAnimationFrame` also cancels a callback of the frame being run that has not run yet. A rumble effect whose duration is negative or not a number is none, where it was undefined.
- A viewport or a sampler's levels of detail that are not finite numbers are refused.
- Zap's manifest states its licence, MIT.
- CI checks the packages for known vulnerabilities and for licences the notices do not cover (`deny.toml`).
- A rejected cartridge is inspected once, not at every scan; the shelf index is written only when it changes.
