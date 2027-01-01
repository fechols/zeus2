<p align="center">
  <img src="assets/zeus-logo.png" width="128" height="128" alt="Zeus 2 lightning bolt logo"><br>
  <a href="https://v8.dev/"><img src="assets/v8-logo.svg" width="52" height="52" alt="Powered by V8"></a>
</p>

<h1 align="center">Zeus 2</h1>

<p align="center">
  <strong>Tiny console. Serious power.</strong><br>
  <em>One cartridge. Four controllers. Zero internet required.</em>
</p>

<p align="center">
  <a href="https://github.com/fechols/zeus2/releases/tag/v0.2.1">Download v0.2.1</a> ·
  <a href="#playing">Play</a> ·
  <a href="#building">Build</a> ·
  <a href="#making-a-game">Make a game</a> ·
  <a href="MEASUREMENTS.md">Benchmarks</a>
</p>

Zeus 2 is a **retro game console for Windows, Linux, Raspberry Pi 5 and Apple silicon Macs**. Each game fits in a single `.zcart` file. Copy it to your games folder, grab a controller and pick a game from the shelf.

**Which player do I need?** The v0.2.1 download plays wasm32 games on Windows, Linux and Raspberry Pi 5. [Build from source](#building) for JavaScript, native wasm64, the Three.js scene API or Apple silicon. The [V8 update is in testing](RELEASE_REVIEW.md#javascript-parity).

## 🎮 Built for gaming

- **Local multiplayer for up to four players.** Mix and match controllers in games that support local play.
- **Bring your favourite controller.** SDL3 supports PS4 DualShock 4, PS5 DualSense, Xbox 360, Xbox One, Xbox Series X|S, Nintendo Switch Pro Controllers and Joy-Cons.
- **120 Hz input.** Games can read each controller, motion, keyboard, mouse, touch and pen sample between pictures. A game drawing at 30 FPS can take four control steps per picture.
- **Motion controls and rumble.** Games can use gyroscopes, accelerometers and trigger vibration on compatible hardware.
- **More ways to play.** Keyboard, mouse, touch and pen input are built in.
- **Watch the arcade come to life.** Hover over a cartridge to start it behind the shelf. Choose Spectate to watch its title screen or demo fill the display.
- **Stay in the game.** Open the console menu to pause, restart, take a screenshot or adjust sound and display settings.

## 🖥️ Modern graphics

- Hardware-accelerated **2D and 3D graphics** with programmable shaders for lighting, shadows and visual effects
- Compressed textures and GPU compute shaders
- 360p through 2160p presets, game-defined render heights and ultrawide support up to 32:9
- Integer, point, bilinear, bicubic and AMD FSR1 scaling for games
- Display refresh or a 30, 60 or 120 FPS cap, with ordered presentation
- Windowed, borderless, fullscreen and fullscreen windowed modes with a live frame-time display

## 🔊 High-quality audio

- **48 kHz stereo** with positional 3D sound
- Real-time synthesis, mixing, filters and effects
- Streaming FLAC, Ogg Vorbis and Ogg Opus, plus custom processing with AudioWorklets
- [AV1 movies with synchronized sound, alternate languages and subtitles](sdk/development.md#stream-music-and-play-movies)

## 👨‍👩‍👧‍👦 A console for everyone

- **Up to 16 player profiles**, each with favourites, play history and separate saves
- **64 MiB of save space per game, per profile**, with backup, restore and individual file recovery on removable drives
- PIN-protected family controls with age restrictions and daily limits that count active play
- [Controller layouts](sdk/development.md#four-controllers) per profile and session guests for four controllers
- Console-wide mono sound and a vibration switch for every game
- Adjustable menu size, high contrast, reduced motion and controller stick deadzones
- Nine interface languages, with Japanese and Simplified Chinese available when suitable fonts are installed

## ⚙️ Under the hood

- **V8 runs wasm32, native wasm64 and [JavaScript modules](sdk/js/README.md).** The player keeps the original ABI for [existing wasm32 cartridges](RELEASE_REVIEW.md#v8-migration-and-shipped-wasm32-cartridges). JavaScript games can also load [declared Wasm helpers](sdk/js/README.md#wasm-helpers) of either width from the same cartridge.
- **Multicore games.** C, C++ and Rust support SIMD and pthreads. JavaScript supports [Workers, shared memory and AudioWorklets](sdk/js/README.md#workers-and-audio-processors).
- **[Turbo cartridges](sdk/README.md#turbo-cartridges)** split work across physical cores. Each rank has its own V8 isolate and memory, and all ranks share the cartridge’s 80% host RAM ceiling. [JavaScript Turbo games](sdk/js/README.md#javascript-turbo) use ranks in place of Workers and can still use AudioWorklets.
- **Memory per rank.** Each wasm32 rank can address 4 GiB and each wasm64 rank up to 16 GiB. Ordinary pthreads share one linear memory. The JavaScript entry and each Turbo rank start with a small V8 heap that grows on demand up to [1 GiB per rank](sdk/js/README.md#memory). For binary data larger than 4 GiB, JavaScript can use a typed array over memory exported by a [declared wasm64 helper](sdk/js/README.md#wasm-helpers). [Memory limits and tests](MEASUREMENTS.md#turbo-memory) cover both paths.
- **WebGPU over Vulkan 1.3.** Custom vertex, fragment and compute shaders must be precompiled as **SPIR-V 1.6** and declared in the cartridge.
- **Web Audio, KTX2 textures and compression** are built into the player.
- **[Three.js r188 scenes](sdk/three.md)** for JavaScript, C, C++23 and Rust cartridges. Import `three/webgpu` in JavaScript or use the native SDKs. Build scenes in code or edit meshes, materials and bones in animated `.gltf` and `.glb` files. Try [Orrery](sdk/examples/orrery) and [Automaton](sdk/examples/automaton).
- **[Vector graphics](sdk/README.md#vector-graphics) and [sprites](sdk/README.md#pixijs).** SVG artwork and textured sprites are drawn by the console on the GPU, with a Pixi-style API for C++23, Rust and [JavaScript](sdk/js/README.md#drawing-and-built-in-modules) games.
- **[Tiled AV1 video](sdk/README.md#av1-video)** with asynchronous WebCodecs callbacks, 8-bit SDR up to 4K and direct uploads to WebGPU textures.
- **Sandboxed games.** Each game runs in its own restricted process. The console manages saves and file access.
- **Offline games.** Fetch reads files from the cartridge. Zeus 2 rejects WASI socket imports. Only an explicit debugger flag opens a localhost listener in the launcher.
- [Developer tools](sdk/development.md) include input recording and replay, profiling, GPU memory reporting, DevTools, LLDB and a VS Code debugger for wasm32 and wasm64.
- **Runtime text rendering.** Menus draw glyphs from installed fonts. A compact Noto Sans outline serves as the menu fallback and the shared font for games.

## Player sizes

These players include native Rapier 2D and 3D and sandboxed V8 built with `-Os`. Sizes use decimal MB and exclude the SDK and licence files. See the [December 31 measurements](MEASUREMENTS.md#size-optimized-player-with-rapier) and the [comparison with the previous V8 builds](MEASUREMENTS.md#optimizing-the-distribution-for-size).

| Platform | CPU target | Unpacked player | UPX packed |
| --- | --- | ---: | ---: |
| Windows with integrated developer tools | x86-64-v3 | 64.48 MB | **22.74 MB** |
| Windows, previous build | x86-64-v3 | 62.40 MB | **21.97 MB** |
| Linux | x86-64-v3 | 65.31 MB | **22.23 MB** |
| Raspberry Pi 5 | Cortex-A76, 64-bit Linux | 64.83 MB | **20.86 MB** |

Only the Windows build has been remeasured with the integrated developer tools, replay and streaming media. The Linux and Pi figures are from the preceding build.

Players for these three platforms include SDL3 and need **Vulkan 1.3** for games. Windowed games require synchronized Vulkan presentation (FIFO), including with `--copy`. A software renderer can show the library and settings. For testing games on software Vulkan, such as Mesa’s lavapipe under WSL, opt in with `--software-gpu` or `ZEUS_SOFTWARE_GPU=1`. See [Security](SECURITY.md) for the implications of running game shaders on the CPU.

The Windows and Linux x64 players require an x86-64-v3 processor with AVX2, FMA and BMI2. The standalone Windows executable includes the C runtime. Linux and Pi 5 use the system C and C++ runtimes (`libstdc++.so.6`).

The executable unpacks in memory at launch. V8 needs no separately installed runtime or snapshot file.

<p align="center">
  <strong>No cloud. No subscriptions. Offline games.</strong><br>
  <em>Zeus 2 — Small enough to take anywhere. Powerful enough to build worlds.</em> ⚡
</p>

---

## Playing

For existing wasm32 games, extract the [v0.2.1 player](https://github.com/fechols/zeus2/releases/tag/v0.2.1) for Windows x64, Linux x64 or Raspberry Pi 5. Keep the licence files with the executable. For new cartridge features, use a player built from the same checkout as the SDK. [Apple silicon Macs](#apple-silicon-macos) also require a local build.

Launch Zeus 2 without arguments to browse cartridges in the current folder and beside the executable. If you're running from the [build directory](#building), use `.\zeus2.exe` in PowerShell or `./zeus2` on Linux and macOS.

```sh
zeus2
zeus2 --games path/to/games
zeus2 game.zcart
```

| Action | Controls |
| --- | --- |
| Open the in-game menu | Touch the screen with three fingers, press Guide or Esc, press Start + Select on the same controller, or hold Start for one second |
| Return to the game from its menu | Start, Esc or Guide |
| Preview a cartridge | Hover or tap it, move left or right with the arrow keys or controller, scroll or swipe |
| Spectate | Space, Up or the Spectate button. The shelf also fades after 8 seconds of inactivity with a live picture |
| Return from Spectate | Move the pointer, tap or press a button or key. This first input only wakes the shelf |
| Play | Enter, the primary controller button, Play or a second tap on the selected cartridge |
| Switch shelf tabs | Page Up / Page Down or LB / RB |
| Game details and saves | Down, F2 or Y |
| Search | F3 or X |
| Retry a library scan | F5 or select the retry button |
| Toggle fullscreen | F11 or Alt+Enter |
| Save a screenshot | F12 on the shelf or in a game |
| Close Zeus 2 | Back on the first shelf tab, then confirm |
| On-screen keyboard | The left face button erases and Start accepts |

**Startup sound.** The first time the Z appears after you open Zeus 2, “Player Two” plays once. You can start playing immediately. The sound follows the console’s volume, mute and mono settings.

**Live previews.** Choosing a cartridge starts its sandbox immediately. The game takes its usual time to boot. Opening the library, rescanning it or connecting a drive alone never starts a game. The shelf shows artwork until the first picture arrives. The game runs with neutral controls and 35% of the usual audio level while you browse. Spectate hides the interface and cursor and brings the sound back to the selected volume. Mute still applies. Use **Reduce motion** in Settings for instant transitions.

Press Play to take over the running game, even during startup. Moving to another cartridge discards the preview. Age and time limits apply, and only Play records history, counts playing time or lets a cartridge publish saves. Updated cartridges preview with an empty save set until you decide whether to start fresh or share saves. Sharing restarts the game so it can load the earlier saves.

The hints at the bottom of the shelf name the buttons of the controller last used (Xbox, PlayStation or Nintendo), or the keys. A game without cover art gets a pixel-art cartridge based on its ID. It keeps the same design across updates and language changes.

**Fullscreen** requests 1920 × 1080 only on a desktop with the same aspect ratio. All other desktops keep their current mode, including 16:10, ultrawide and portrait displays. Zeus fits the whole picture and draws black bars on the sides or above and below it. **Fullscreen windowed** always keeps the desktop resolution. F11 and Alt+Enter return to whichever of the two you used last.

**Aspect ratio** in Settings and the pause menu lets you try a different display shape. Automatic follows the window or fullscreen display. Choose 16:9 on an ultrawide monitor, or try 21:9, 32:9, 2560 × 1080, 3440 × 1440 or 3840 × 1600 on a 16:9 screen. The setting is saved. Zeus centers the simulated display, fits the game inside it and fills unused space with black. Menus use the real window. Games can follow the display up to a declared limit or keep a fixed picture, including ultrawide on a 16:9 screen. The default is 16:9.

For a temporary override, run `zeus2 spin.zcart --display-size 3440x1440`. The numbers specify the simulated aspect in any window, fullscreen or headless run. See the [SDK display guide](sdk/README.md#picture-size-and-scaling) for game-specific limits and filters. Try [FXAA](sdk/examples/fxaa) to compare all five filters with F or the top face button.

To exit, press Back on the first shelf tab or choose **Close Zeus**. Select **Close Zeus** in the confirmation dialog to exit. Back cancels. Closing the window from the operating system still exits directly.

If Zeus 2 cannot start, or a game opened directly stops with a fault, the reason is shown on screen.

Controller features vary by model, connection and operating system. The player reads motion data from the first connected controller that supports each requested sensor.

**Mono sound** puts both channels in each speaker. Turn **Vibration** off to silence both ordinary and trigger rumble. Both settings are available in Settings and the pause menu and apply to everyone on the console.

**Family controls.** A PIN of 4 to 12 digits locks the age and daily time limits. It is typed twice when set, and after five wrong tries each further try waits, from 30 seconds up to an hour. With a PIN set, the shelf still lets a player switch to any profile that is no less restricted than the current one. Setting the clock back does not start a new day. These controls are for children using the console, not a barrier against someone who can reach its files: deleting or replacing the data folder, or starting Zeus 2 with another `--data` folder, removes them. Use a separate operating system account if that matters.

Only one Zeus 2 runs on a library at a time, including headless and developer sessions. Use separate `--data` folders to run them in parallel. The data folder must support file locking.

**Updating a game?** If the file changes, Zeus 2 offers new saves, sharing or cancellation. Share only with builds you trust. A game with access to existing saves can replace them. Removing a profile leaves its save files on disk and keeps other players' local saves and removable backups in place.

**Recovering saves**

Each named save file has its own Zstd checksum. Reading a damaged file stops that run. Other slots remain available. Open game details with F2 or Y and select the backup drive. Backing up, restoring and deleting each ask first, and name the day of the copy they would replace: a drive that has been in another console may hold that console's saves of the same game. **Restore saves** replaces the entire set only after every file verifies. If a backup contains a damaged file, confirm **Recover healthy saves** separately. This copies verified files over matching local files and keeps unrelated files and local copies of damaged slots. Recovery needs an intact backup catalog and enough room within the save quota.

Zeus keeps one earlier copy of a game's saves on the console before **Restore saves**, **Recover healthy saves** or **Delete** changes them, and before a new build first shares them. **Bring back previous saves** in game details restores that copy once.

If Zeus cannot keep that copy, it stops the operation. If the local saves are damaged, **Restore saves** offers a separate confirmation to replace them with a verified backup. This replacement cannot be undone.

<details>
<summary>Data folders and language support</summary>

Zeus 2 keeps your library, settings, saves and screenshots in `%APPDATA%\Zeus 2` on Windows, `~/Library/Application Support/Zeus 2` for the macOS CLI or `$XDG_DATA_HOME/Zeus 2` on Linux (default `~/.local/share/Zeus 2`). Use `--data DIR` to keep a separate library. Repeat `--games DIR` to browse multiple folders. The Finder app keeps its own library in its App Sandbox Application Support directory.

Zeus stores profiles and settings in `library.json.zst` and the shelf index in `shelf/list.json.zst`. A damaged settings file stops startup and stays available for recovery. The shelf can be rebuilt from the cartridges. Cached covers use PNG's own checksums. Keep each `.zst` save catalog together with its sibling `.files` folder when moving data by hand.

Zeus 2 does not read the profiles, settings, saves or backups of builds from before its first release. They are left in place.

On Linux, when the temporary folder is kept in memory (as `/tmp` is on Raspberry Pi OS), a cartridge over 256 MiB is copied to `cache` in the data folder to be played, and removed when the game ends.

The launcher supports English, Simplified Chinese, Russian, Spanish, Brazilian Portuguese, German, French, Japanese and Polish. Windows uses Segoe UI and looks for Yu Gothic or MS Gothic for Japanese and Microsoft YaHei or SimSun for Simplified Chinese. Linux looks for DejaVu Sans or Noto Sans, plus Noto Sans CJK, Droid Sans Fallback or WenQuanYi Zen Hei in the standard system directories.

The launcher hides languages that lack a supported font and falls back to English. Games can read the bundled Noto Sans Regular outline and supply their own fonts. Installed host fonts stay private.

</details>

## Troubleshooting

- **"Zeus 2 needs a 64-bit processor with AVX2, FMA and BMI2"** at startup: the computer's processor is older than the players are built for. There is no build for it.
- **No Vulkan 1.3**: update the graphics driver. On a Raspberry Pi 5 use a current Raspberry Pi OS (Mesa 23.3 or later).
- **A game is listed as unreadable**: the shelf says why under the list. Fix or remove the file, then press F5 to look again.
- **Linux reports `namespace isolation: Operation not permitted`.** Games need unprivileged user namespaces. On systems that restrict them through AppArmor, allow them specifically for the `zeus2` executable.
- **Something else**: start `zeus2` from a terminal to read what it reports, and see [SECURITY.md](SECURITY.md) for reporting a vulnerability.

## Making a game

[Native Rapier physics](sdk/physics.md) runs on a separate Rust thread.
C, C++, Rust and JavaScript cartridges can submit batches, run 2D and 3D
worlds at fixed rates, and read the latest poses without waiting. Try
[Twin Gravity](sdk/examples/js-physics/game/main.js) to see both dimensions
running together.

[Build the player and packer](#building) from the same checkout and put `zeus2` and `zeus-cart` on your `PATH`. The [v0.2.1 SDK](https://github.com/fechols/zeus2/releases/tag/v0.2.1) targets the earlier wasm32 player.

To start a [JavaScript game](sdk/js/README.md), run the following commands, then edit `mygame/game/main.js`. The player reloads your changes when you save. You only need the two Zeus tools.

```sh
zeus-cart new --lang js mygame
zeus-cart dev mygame
```

Import `WebGPURenderer` from [`three/webgpu`](sdk/three.md), `Sprite` from [`zeus:pixi`](sdk/js/README.md#drawing-and-built-in-modules) or `AV1Reader` from [`zeus:av1`](sdk/js/README.md#reading-av1-video). The player loads these built-in modules on demand. See the [JavaScript examples](sdk/js/README.md#examples-and-types) and [TypeScript declarations](sdk/js/zeus.d.ts).

For **C17, C++23 or Rust**, install the [SDK prerequisites](sdk/README.md#what-you-need) and choose a [starter](sdk/README.md#a-first-picture). The default target is wasm32. For [native wasm64](sdk/README.md#native-wasm64), set up the threaded toolchain on x86-64 Linux or WSL and set `ZEUS_TARGET=wasm64` before creating and building the project.

| Language | Create a game | Run with live reload |
| --- | --- | --- |
| C17 | `zeus-cart new mygame` | `sh sdk/dev.sh mygame` |
| C++23 | `zeus-cart new --lang cpp mygame` | `sh sdk/dev.sh mygame` |
| Rust | `zeus-cart new --lang rust mygame` | `zeus-cart dev mygame` |

Explore the [example cartridges](sdk/examples). [Spin](sdk/examples/spin) draws a first triangle, [Sprites](sdk/examples/sprites) builds a Pixi-style scene and [Ionwake](sdk/examples/vectors) renders SVG artwork. Try [Tone](sdk/examples/tone) for audio or [Orbit](sdk/examples/orbit) for 3D sound on headphones. [Flight](sdk/examples/flight) separates controls from rendering, and [Stress](sdk/examples/stress) combines 250 spinning cubes, shadows and multithreaded processing.

A version 3 `.zcart` contains one wasm32, wasm64 or JavaScript entry, its declared code, assets and shaders. The packer writes checked Zstd frames for the directory and every file. Zeus checks the entire cartridge before running the game, including files only accessed through `fetchRange`. Every game shader must match a declared SPIR-V 1.6 file byte for byte. The packer and sandboxed worker use the Khronos validator. SDL and wgpu retain their private shaders. See the [migration instructions](sdk/README.md#updating-an-existing-game) for older projects.

Use [developer saves](sdk/README.md#while-you-work) to carry progress across builds and [fixed frame timestamps](sdk/README.md#testing-with-no-window) to compare test runs.

## Building

The player statically links **V8 158.1.0** with pointer compression and the V8 sandbox. The player build scripts prepare it automatically. If you use Cargo directly, first run `python tools/build-v8.py --ensure` from the repository root. Use `python3` on Linux and macOS.

Distribution builds use **`-Os`** for both executables and the code they ship. That includes V8, SDL, Opus, SPIR-V Tools, zstd in the packer, the compiled SDK libraries and the Rust standard library. Windows and Linux x64 target `x86-64-v3`, Raspberry Pi 5 targets `cortex-a76` and Apple silicon targets `apple-m1`. The SDK libraries target WebAssembly. System libraries, toolchains and code generated at runtime by V8 are outside this setting.

`tools/build-v8.py --ensure` checks the archive, matching Rust bindings and build metadata in `target/zeus-v8/158.1.0-os-v1`. It can restore them across worktrees from `~/.cache/zeus2` (`%USERPROFILE%\.cache\zeus2` on Windows). Set `ZEUS_BUILD_CACHE` to move the shared cache. Each target has its own entries keyed by the pinned sources and build settings. The script checks both files by SHA-256 before reuse. The previous `-O2` archives are incompatible with this build.

On a cache miss, the script tries the pinned [`v8-158.1.0-os-v1` release](https://github.com/fechols/zeus2/releases/tag/v8-158.1.0-os-v1). Set `ZEUS_V8_URL` to the directory containing its `.xz` files to use a mirror. If the files are unavailable, it builds from source in a private directory under your home folder. Allow over an hour for a first build. Run `--ensure` for each required target before going offline. The standalone packer has no V8 dependency.

### Apple silicon macOS

The Apple silicon build uses the same verified V8 cache as the other platforms. The [macOS sandbox probe](https://github.com/fechols/zeus2/actions/runs/53059926523/job/164302175475) runs with strict sandbox checks. [Verification of the signed V8 player](RELEASE_REVIEW.md#javascript-parity) is still pending.

Target macOS 27 or later on Apple silicon. Install Xcode 27, Rustup, Python 3 and Homebrew under `/opt/homebrew`. In Xcode, sign in and create an **Apple Development** signing certificate with its private key on this Mac. With several valid identities, set `ZEUS_SIGN_IDENTITY` to the chosen fingerprint from `security find-identity -v -p codesigning`. Run from a native arm64 terminal.

```sh
git submodule update --init --recursive
brew install cmake
rustup toolchain install nightly-2026-11-09 --profile minimal --component rust-src \
    --target wasm32-wasip1-threads --target wasm32-unknown-unknown
sh tools/macos.sh build
target/release/zeus2 path/to/game.zcart
```

Open `target/release/Zeus 2.app` or double-click a `.zcart`. **File → Open Cartridge** and dragging a cartridge onto the window work too. **Add Games Folder** adds a folder to the shelf. **Add Backup Folder** selects a writable destination for the backup and restore controls. **Forget Folders** clears saved grants. Unmounted folders can be restored at the next launch. The terminal tools remain `target/release/zeus2` and `target/release/zeus-cart`. Keep `Zeus 2 CLI.app` beside the launcher. SDL3 uses Cocoa and CoreAudio. Both hosts bundle the Vulkan loader and MoltenVK. Their pinned sources and dependencies are built with `-Os` on first use, then cached. Installed copies can run without Homebrew.

To migrate, close the previous player. In a new Finder library, before playing, choose **File → Import Previous Library**. Select your previous `~/Library/Application Support/Zeus 2` folder (use Shift-Command-G in the panel to enter the path). Zeus checks a staged copy of the settings and saves, including undo sets, and copies screenshots. Reopen the app after it closes, then add the folders containing your games. The source stays intact and the terminal library continues to work independently. Import does not merge profiles.

The [SDK](sdk/README.md#what-you-need) and full checks also use WASI SDK 35 for arm64 macOS. Extract it under `~/opt`, set `WASI_SDK` to its directory or keep it at `target/macos-tools/wasi-sdk-35.0-arm64-macos`. Run the following in an unlocked desktop session. The display tests open windows, switch fullscreen modes and play sound. The test script uses `caffeinate -d` to keep the display awake for the duration of the checks.

```sh
brew install zstd ffmpeg shaderc spirv-tools
sh tools/macos.sh test
target/release/zeus2 --games target/games
```

`test` covers the workspace, process isolation, packed examples, saves, C, C++ and Rust, audio, video, and real display tests requiring shared pictures. A separate test build posts local AppKit keyboard and mouse events to its own window and checks that they reach the cartridge. Use `--copy` on a player invocation to diagnose presentation with pixel copies. Both paths use synchronized Vulkan presentation.

`sh tools/macos.sh audit` checks the signed bundles and their SDK imports. `sh tools/macos.sh package` creates a locally signed, drag-to-Applications DMG and a separate developer ZIP in `target/macos/local/`. See [macOS packaging and compatibility](docs/macos.md) for Developer ID signing, notarization, third-party API warnings and the release checklist.

With the optional Chopper 2 checkout at `../chopper2` or `$CHOPPER2`, run `sh tools/macos.sh chopper` for its additional tests or `sh tools/macos.sh all` for both suites. The script stages the game under `target/macos`, checks the test cartridges, then runs the ordinary 720p game for 82 seconds. Keep the game in the foreground on an unlocked 60 Hz display with room for 1920×1080. The benchmark alone uses `--fullscreen-1080p` to request a centered 1920×1080 drawable on macOS. Regular `--fullscreen` runs follow the same aspect rules with or without a time limit. After a build, `sh tools/macos.sh scenarios` runs only the automated Chopper checks. Use `sh tools/macos.sh startup` to collect five fresh windowed launch profiles from the last staged game. Run `sh tools/macos.sh benchmark` to repeat the measurement with fresh save data. The script prints the path to the JSON and game log. See [M1 measurements](MEASUREMENTS.md#chopper-2-on-apple-m1) for the tested configuration and results.

### Windows, Linux and Raspberry Pi 5

If you have the release source archive, extract it, enter `zeus2/` and skip the Git submodule command. The archive contains both submodules and the Cargo dependency sources. Install the same toolchain and build tools as for a checkout.

Use Python 3.10+, Rust with `rust-src`, CMake and a native C/C++ toolchain. On Windows, use a Visual Studio developer PowerShell with the Windows SDK, clang-cl, Ninja and either dumpbin or llvm-readobj. On Linux, use GCC, binutils, pkg-config and the development files for SDL’s platform backends.

Packaging the SDK with `--cart` requires [WASI SDK 35](sdk/README.md#what-you-need). To include `libzeus64.a`, first [build the wasm64 sysroot](sdk/README.md#native-wasm64) in its default location or point `ZEUS_SYSROOT` at an existing one.

Run these commands from the repository root. The two Khronos directories are Git submodules. The checkout already includes [web-audio-api](vendor/web-audio-api/ZEUS-PATCHES.md). Substitute `python3` for `python` on Linux.

```sh
git submodule update --init vendor/spirv-tools vendor/spirv-headers
rustup toolchain install nightly-2026-11-09 --profile minimal --component rust-src
python tools/build.py --out target/release
python tools/build.py --cart --out target/release
```

If an incremental build cannot link a `Zeus_SDL` function, rebuild the cached SDL library. For example, on Windows run `cargo clean -p sdl3-sys --target-dir target/dist-s --target x86_64-pc-windows-msvc --release` for the default release build or `cargo clean -p sdl3-sys --profile checks` for the tests, then repeat the build.

The Vulkan presentation shaders are checked in as source and SPIR-V. After editing them, run `python tools/build-scaling.py` with `glslc` and `spirv-val` on your path. The FSR1 passes use AMD's [FidelityFX FSR 1.0.2](https://github.com/GPUOpen-Effects/FidelityFX-FSR/releases/tag/v1.0.2) headers under `vendor/ffx-fsr`.

The first build produces the `zeus2` player. The second produces `zeus-cart`, the separate developer tool for packing and validating games. Both use **`-Os`** by default.

Windows, Linux and Pi 5 player builds with `--out` use [UPX 5.3.1](https://github.com/upx/upx/releases/tag/v5.3.1) with `--nrv2d -8 --no-filter`. macOS uses signed app bundles. Windows adds `--exact` to preserve the PE layout. The build checks the linked player, packs a separate copy, runs `upx -t` and verifies that unpacking restores every byte before replacing the staged player. Cargo outputs and `zeus-cart` stay unpacked. Use `--no-upx` with `--out` to stage an unpacked player.

On first use the build downloads the official UPX archive for the **build host**, verifies its SHA-256 and caches the tool in `$CARGO_TARGET_DIR/tools` (default `target/tools`). For a first build offline, extract the official release and set `ZEUS_UPX` to its executable with `LICENSE` and `COPYING` beside it. The build verifies those files on every use. Players need no installed copy of UPX.

<details>
<summary>Raspberry Pi 5, release settings and tests</summary>

Native Pi builds automatically select Cortex-A76. For a Pi 5 cross-build on x64 Linux, prepare the sysroot described in [the cross-build script](tools/build-pi-cross.sh) and run `sh tools/build-pi-cross.sh --out target/dist/pi`.

The pinned nightly rebuilds the Rust standard library with the target CPU and optimization flags. [The build script](tools/build.py) uses one codegen unit, fat LTO, symbol stripping and panic unwinding. It checks direct imports, the embedded outline and the active player dependency tree. The build reports player sizes before and after UPX packing.

For the checks below, build the player and packer in `target/release` as shown above. Install the [SDK prerequisites](sdk/README.md#what-you-need), FFmpeg and Node.js with npm. Node.js runs the Three.js reference tests. JavaScript cartridges run on the player’s own V8 engine. Use a POSIX shell such as Git Bash on Windows.

```sh
export ZEUS_BIN=target/release
rustup target add wasm32-wasip1-threads
cargo test --locked --profile checks --workspace --features zeus-cart/tool
python tools/check-upx.py
sh tools/check-examples.sh
sh tools/check-usability.sh
python tools/check-video.py
python tools/check-audio.py
python tools/check-developer.py --native
python tools/check-languages.py
python tools/check-widths.py --widths 32
python tools/js-api.py --check
python tools/check-js.py
python sdk/js/examples.py
python tools/check-js-examples.py
npm ci --prefix tests/three --ignore-scripts
node tests/three/node_modules/playwright/cli.js install chromium --only-shell
python tools/check-three.py
python tools/check-three-js.py
```

The [Linux CI job](.github/workflows/ci.yml) checks the generated Rust bindings, pthreads, Turbo, Rapier and Three.js property transfers at both guest widths on every push and pull request. To reproduce it on Linux or WSL, install the [wasm64 toolchain](sdk/README.md#native-wasm64) and run `python3 tools/check-widths.py --widths 32 64`.

Nightly and manual CI runs also exercise large memories. On a host with sufficient RAM, add `--high` to the width check to address more than 4 GiB per rank in native wasm64 and JavaScript Turbo games. Add `--large-heap` to `python3 tools/check-js.py` to hold 640 MiB of ordinary arrays in a single game and then in each of two ranks.

The [Three.js checks](sdk/three.md#checking-parity) compare C, C++ and Rust against the pinned r188 package, run the same JavaScript scene in Chromium and Zeus V8, and compare native and JavaScript render samples. Run [the glTF benchmark](MEASUREMENTS.md#direct-gltf-loading) to measure model loading, startup and worker memory on the target machine.

The video check requires FFmpeg. It remuxes the bundled example into IVF and ordinary and fragmented MP4, runs ordinary and Turbo cartridges, checks seeking and single-tile rejection and compares texture readback with CPU copies. Add `--threads 1 4 --tiles 2x2` to measure decoding with libaom test clips. Run again with `--tiles 2x1` for comparison.

By default the console allocates the shared pictures for each game and lends them to its worker. Use `--copy` to keep GPU acceleration while passing frames as pixel data. The windowed `--report` includes `shared_pictures` and `pictures_submitted`. See [Security](SECURITY.md#shared-pictures) for limits and driver assumptions.

Both paths use a FIFO display swapchain with triple buffering by default. Games can [request double buffering](sdk/README.md#display-buffering) for lower latency. The Vulkan report includes `buffering`, `swapchain_min_images` and `swapchain_images` for the preference, requested minimum and actual image count.

[Developer checks](tools/check-developer.py) exercise replay, profiling, frame logs, streaming audio and multilingual AV1 playback. Add `--native` to build the shared movie library's C test for `ZEUS_TARGET`. Add `--wide` on a machine with over 4 GiB free to test source breakpoints, memory reads and writes, and a data breakpoint above the wasm32 address range. With Node.js 22 or newer, add `--inspector` to check JavaScript evaluation and detaching while paused. Use `--vscode "/path/to/Code"` to also run the VS Code extension in an isolated editor profile. Supply the editor executable itself. Add `--pause-cart target/games/spin.zcart` to test the game clock with the debugger and the pause menu active together.

To test physical presentation, run `python tools/check-display.py target/release/zeus2 target/games/spin.zcart` after the example check. Append `.exe` to the player name on Windows. This tests both buffering preferences, ordered submissions, pause, resizing, fullscreen transitions, PNG captures, copy mode and takeover from a live preview. With the companion `resize.zcart` it also checks that closing during a pending resize leaves time to commit the final save in both presentation modes. Add `--require-shared` to require zero-copy presentation on every frame of the default transport. Run `python tools/check-languages.py --packaged` to check the SDK beside the tools. Set `ZEUS_BIN` for a different installation.

Run `python tools/check-async.py` to compare the seven optional GPU and Web Audio operations with their synchronous counterparts. This opens windows as well as running headless. Use `--display headless` for a headless-only run. See the [measurement notes](MEASUREMENTS.md#async-gpu-and-web-audio-preparation) for dependencies and results.

See the [JavaScript parity checks](RELEASE_REVIEW.md#javascript-parity) and [paired measurements](MEASUREMENTS.md#javascript-and-wasm-on-v8) for the V8 release requirements and current hardware coverage.

[CI](.github/workflows/ci.yml) runs workspace tests, checks the JavaScript API inventory and builds the C, C++ and Rust starters on Windows and Linux. Both jobs check the packed player, worker isolation and licence notices. Linux also checks generated Rust bindings and TypeScript declarations, runs the example and API tests with software Vulkan and exercises audio decoding. The Apple silicon job checks compilation against the macOS SDK. Signed app and hardware tests run separately.

The example checks exercise the actual worker, verify graphics and audio output, and use temporary profiles. The usability checks include updating a game, saving during shutdown and reopening the on-screen keyboard. The Python checks use system libzstd as an independent reader and writer. They use `libzstd.so.1` on Linux, Homebrew zstd on macOS or Git for Windows' `mingw64/bin/libzstd.dll`. Set `ZEUS_LIBZSTD` to override the library path. For cross-builds, copy the generated cartridges and both `tools/check-player.py` and `tools/checked_zstd.py` to the target and run `python3 tools/check-player.py ./zeus2 path/to/carts`.

</details>

<details>
<summary>Measuring UPX launch overhead on a Pi 5</summary>

On the Linux cross-build host, prepare copies of one audited player. Use a separate folder for the candidates.

```sh
sh tools/build-pi-cross.sh --no-upx --out target/pi-raw
python3 tools/benchmark-upx.py prepare target/pi-raw/zeus2 target/candidates
sh tools/build-pi-cross.sh --out target/packed
```

Copy `candidates/`, `packed/`, both Python benchmark scripts from `tools/` and the example `stress.zcart` to one directory on the Pi, preserving execute permissions. Run there with an idle CPU and `vcgencmd` available.

```sh
python3 benchmark-upx.py measure candidates pi-upx.json
python3 benchmark.py --s packed/zeus2 --baseline candidates/raw --cart stress.zcart --frames 2 --fixed-step 16.666667 --output pi-launch.json
```

The first command times the interval to the first byte of `--version` output, subtracting the unpacked time in each round. It reports the fastest setting without changing the release configuration. The second checks both frame hashes and records the wall time for the console and worker together. Use `--frames 120` for the longer comparison.

</details>

<details>
<summary>Comparing builds</summary>

Run `tools/build.py` with `--opt s` and `--opt z`. The binaries are in `$CARGO_TARGET_DIR/dist-{s,z}/<target>/release/`, with `target` as the default root. A GCC version without `-Oz` uses `-Os` for C and C++ in the Rust `-Oz` candidate. Use `--opt 2` for the optional Pi performance comparison. The comparison modes reuse the same size-optimized V8 and macOS Vulkan libraries.

Run the benchmark on the target machine. For the Pi commands below, copy the candidates into one directory as `zeus2-s`, `zeus2-z` and `zeus2-2` alongside [benchmark.py](tools/benchmark.py), [checked_zstd.py](tools/checked_zstd.py) and the `stress.zcart` built by the example check.

```sh
python3 benchmark.py --s zeus2-s --z zeus2-z --cart stress.zcart --output size.json --stage zeus2
python3 benchmark.py --s zeus2-s --z zeus2-z --o2 zeus2-2 --cart stress.zcart --output compare.json
python3 benchmark.py --s zeus2-s --z zeus2-z --o2 zeus2-2 --cart stress.zcart --seconds 6 --display-refresh --output window.json
```

To compare two releases built with the same flags, substitute `--baseline path/to/previous-player` for `--z zeus2-z`. Add `--fullscreen` to a display run with `--seconds` to watch the comparison. For asynchronous cartridges such as JavaScript Stress, use `--headless-seconds 5` to count completed pictures over five seconds of play. Some input ticks can pass while a worker is busy without producing a picture.

Each candidate warms up once. Five measured rounds rotate the order. The script selects the lowest median elapsed time for a fixed number of frames or the highest median FPS for timed runs, breaking ties by file size. Only `--stage` copies the winner. Measurements and all five samples are written as JSON. Tests use private temporary settings and saves.

</details>

## Licence

The combined **Zeus 2 player** includes `rav1d-safe` and is distributed under [AGPL-3.0-only](COPYING-AGPL-3.0.txt). See [the player notice](PLAYER-LICENSE.txt) or run `zeus2 --license`. The original Zeus source files retain their [MIT grant](LICENSE). The separate SDK and `zeus-cart` packer remain MIT-licensed. Keep `THIRD-PARTY-zeus-cart.txt` with the packer.

For a download release, stage new source files in Git and use the same checkout for the player and its corresponding source. Run both commands before publishing.

```sh
python tools/build.py --out target/release
python tools/package-source.py --out target/release/zeus2-source.tar.gz
```

[`tools/package-release.py`](tools/package-release.py) then assembles the player archives, the SDK download and their checksums from the three platforms' staged folders.

Keep the staged licences and `THIRD-PARTY.txt` with the executable. Offer the matching `zeus2-source.tar.gz` alongside it at no charge. The archive includes the working contents of Git-indexed files, build scripts, both Khronos submodules and locked dependencies. Regenerate it for any modified build. Packed players include the [UPX stub licence and special exception](https://github.com/upx/upx/blob/v5.3.1/LICENSE).
