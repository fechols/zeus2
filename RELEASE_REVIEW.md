# Zeus 2 release review

## 0.3.0 release

January 1, 2027. The [v0.3 downloads](https://github.com/fechols/zeus2/releases/tag/v0.3) cover Windows x64, Linux x64 and Raspberry Pi 5 ARM64. The candidate at [`95ebb03`](https://github.com/fechols/zeus2/commit/95ebb03c89dd6a8e581abc881fc9c944f55fe52d) used the size-optimized, sandboxed V8 libraries. The build verified their SHA-256 digests and the compiler settings. See the [paired measurements](MEASUREMENTS.md#v03-player-tests).

| Target | Packed bytes | Checks |
| --- | ---: | --- |
| Windows x64 | 22,741,504 | RTX 5080 with driver 621.47. The 15-rank Chopper 2 check passed flight, controls and the v0.2.1 save upgrade. All six native and JavaScript display pairs ran without missed inputs or audio underruns. |
| Linux x64 | 22,992,072 | Ubuntu 22.04 under WSL with Mesa software Vulkan. Examples, usability, audio, developer checks, both guest widths, high memory, Rapier, large JavaScript heaps and packaged SDK tests passed. |
| Raspberry Pi 5 | 21,580,508 | Cortex-A76 cross-build from Ubuntu 22.04. The 2 GB board passed memory, four-rank Turbo, corruption, isolation and Chopper 2 compatibility checks on Debian 13 with Wayland and HDMI audio. |

Windows and Linux each passed 232 workspace tests with three ignored. The [extended Linux workflow](https://github.com/fechols/zeus2/actions/runs/53165998758) ran the high-address and large-heap cases on the candidate. Its `linux-widths-95ebb03c89dd6a8e581abc881fc9c944f55fe52d` artifact contains the width, physics and JavaScript logs. Both generated Rust bindings matched. The SDK included both support libraries and the VS Code extension. On Windows and Linux we extracted the archives into paths with spaces, built and validated C, C++23, Rust and JavaScript starters and played each for 20 frames. Both source workspaces resolved with `cargo metadata --locked --offline`.

VS Code hit a source breakpoint and read and wrote memory above 4 GiB in the packed Windows player. A separate DAP client verified a write watchpoint there. LLDB hit a C breakpoint and detached. JavaScript inspection, debugger and pause overlap, isolated replay saves, audio streaming and multilingual movie tests passed. The native movie check reads its pass marker from the full console stream because a symbolized profile can fill the report's 2 KiB log tail.

Windows and Pi passed the display tests with shared pictures and copy mode, including double and triple buffering. The pause menu now has a controller layout row between Aspect and Quit. The display script wraps past that row and verifies the selected aspect after relaunch. On the Pi, Mesa again logged a file-open error with an empty path in four Flight comparisons and three display checks. All four renders matched their expected pairs and the display assertions passed.

All 56 prepacked cartridges had identical SHA-256 digests on the three systems. Windows and Pi passed the hardware collections with the original Chopper 2 v0.2.2 cartridge and v0.2.1 player. The four Pi flights ran for 15 minutes each. Presentation averaged 59.85 FPS on v0.3, and the first picture took 1.74 seconds longer on average than v0.2.1. The first audio underrun in each candidate run was close to the first picture. No thermal or power flags appeared.

**Coverage limits.** This release accepts WSL and hosted software Vulkan tests for Linux x64. Native Linux x64 display, graphics and audio remain open. The three-target hardware verification command still requires native Linux evidence. Physical four-pad assignment, motion, vibration, touch and listening for device-specific audio glitches remain hands-on checks. Apple silicon has no download in this release.

The real-time Chopper 2 test timed out on WSL. In separate diagnostics with a 105-second frame timeout, v0.3 produced six changing pictures and nonzero audio on both four and 15 ranks. The previous release presented seven and six pictures respectively. Both players logged late audio. With a clean v0.2.1 Windows save, the v0.3 Linux player honored the disabled radio setting. Software rendering was too slow to check the saved frame rate or the full control sequence. These runs do not count as hardware parity evidence.

The dated development reviews below describe earlier builds and the procedures used to test them.

## Developer tools and replay

January 1, 2027. Windows x64 review of the working tree based on `0c8b974`. The workspace run passed 232 tests with three ignored. The regular and Turbo audio checks passed. The following findings have fixes and regression coverage.

- **Replay saves.** A changed build could display the library's save-sharing prompt during replay. The launcher now skips it. Only library previews have a backing catalog for publication. The [replay tests](src/replay.rs) reject both takeover modes, and the [cartridge test](tools/check-developer.py) verifies that normal progress survives both empty and snapshot replays.
- **Device state.** Live rumble and pointer-lock results could accumulate during replay. The player uses the recorded acknowledgements and preserves pointer lock and dimensions when the GPU needs an extra display turn.
- **Profile output.** Automatic symbol files and hard links are included in output collision checks. A failed export reports failure and preserves the previous profile. Console-only profiling skips stack export.
- **Audio.** Full or ended streams previously polled every 5 ms. Workers now wait for a refill, seek, loop, restart or close. The [movie test](tests/developer/movie.js) checks the 16-stream limit, slot reuse and playback after reaching the end.

The debugger check exercises loopback binding for all three protocols and confirms that profiling and frame logging alone create no listener. The cartridge worker continues to receive pipes. The GPU tests check allocation headroom with shared RAM and resources retained by texture views.

Run these checks from the checkout with the player and packer in `ZEUS_BIN`. The editor test uses a temporary profile and needs sufficient memory for a wasm64 allocation above 4 GiB.

```sh
cargo test --locked --profile checks --workspace --features zeus-cart/tool
python tools/check-developer.py --native --inspector --vscode "/path/to/Code"
python tools/check-audio.py
```

The packed Windows player passed the developer checks with a wasm64 C movie, the JS inspector and VS Code. The editor hit a C breakpoint and read and wrote memory at `0x100000008`. LLDB also reached a source breakpoint and detached. The [pause test](tools/check-developer.py) attaches to Spin, opens and closes the pause menu during a debugger stop, then replays the recording. With SDL's dummy display, the previous player moved game time backward by 892 ms and produced an invalid recording. The reviewed build kept timestamps monotonic and replayed successfully. To repeat this test, add `--pause-cart target/games/spin.zcart` to the developer checks after building the example.

### Windows Stress comparison

[The benchmark](tools/benchmark.py) ran the same 250-cube 1280 × 720 cartridge with developer flags off on an RTX 5080, driver 621.47. Each packed executable had one warmup and five measured runs of 240 headless frames at a fixed 16 ms step. Launch order alternated. The first and final image hashes matched across runs.

| Build | Packed bytes | Startup | Elapsed | Frame p50 | Frame p95 |
| --- | ---: | ---: | ---: | ---: | ---: |
| December 31, before review | 22,738,944 | 306 ms | 820 ms | 1.805 ms | 1.984 ms |
| January 1, after review | 22,741,504 | 307 ms | 820 ms | 1.810 ms | 2.014 ms |

Values are medians. Both builds include all five features. These runs measure the review fixes only. Linux, macOS, Pi 5 and physical four-controller verification of this change remain open.

## V8 integration status

December 31, 2026. The desktop checks cover the integrated source at `49dce43`, including Three.js and Rapier. The CI updates through `367fd73` were exercised locally. Hosted CI and release sign-off remain open.

- Windows x64 and Linux x64 under WSL each passed 222 workspace tests with three ignored. The [packed Windows player](MEASUREMENTS.md#native-rapier-on-windows) passed the unmodified Chopper 2 v0.2.2 flight, controls and v0.2.1 save upgrade on an RTX 5080 with 15 ranks.
- Linux software Vulkan passed the dual-width C, C++ and Rust checks, the Rapier matrix, both high-address Turbo cases and the JavaScript suite including large heaps. Both Rust binding files matched regeneration. Chromium and Windows V8 agreed on 39 Three.js types and the editable glTF scene. Native render comparisons and the regular and Turbo audio checks passed on Windows.
- The [Pi measurements](MEASUREMENTS.md#chopper-2-on-the-2-gb-pi-5) predate integration. The three-minute pair was interrupted before completion. Run the current packed Pi player through the short compatibility and memory checks and the sustained comparison below. Verify picture and sound on the device. Hardware Linux x64 and the wider release checks are still required.

## Linux guest widths and memory

Before release, run [CI](.github/workflows/ci.yml) manually on the candidate ref and record the workflow URL, commit and `linux-widths-<sha>` artifact. Check the actual revision in the run. A push or pull request covers both ABIs, including Rapier, and the ordinary JavaScript suite. The scheduled and manual jobs also require both high-address Turbo checks and the large JavaScript heap suite to finish. Insufficient runner RAM is a failed qualification. Use a larger runner and repeat it.

To reproduce the extra checks on x64 Linux with [both SDK toolchains](sdk/README.md#native-wasm64) and the checks binaries, run the following. Add `--software-gpu` for Mesa software Vulkan.

~~~sh
export ZEUS_BIN=target/checks
python3 tools/check-widths.py --widths 32 64 --high
python3 tools/check-js.py --large-heap
~~~

## V8 migration and shipped wasm32 cartridges

Keep backward compatibility as a release requirement. Run the packed candidate on each target with the original [Chopper 2 v0.2.2 cartridge](https://github.com/fechols/chopper2/releases/tag/v0.2.2) and the [Zeus 2 v0.2.1 player](https://github.com/fechols/zeus2/releases/tag/v0.2.1). Use an idle machine with hardware Vulkan and run one player at a time on the 2 GB Pi.

```sh
python3 tools/check-chopper2.py path/to/candidate/zeus2 path/to/v0.2.1/zeus2 path/to/Chopper2-v0.2.2.zcart
```

The check pins the published cartridge SHA-256 and checks the digest reported by each player. It exercises Turbo, moving pictures, terrain, audio, simulation, flight modes and input. The previous release saves preferences and the candidate reloads them in an isolated, ordinary player profile. The cartridge and both players stay outside the source tree.

December 31, 2026. The check passed on Windows x64 (RTX 5080, BC7, 15 ranks) and Raspberry Pi 5 (2 GB, V3D, ASTC 4×4, four ranks). The Windows player also passed the game's smoke and rank tests at 1, 2, 3, 4, 8 and 15 ranks. Fullscreen flight ran at 1920×1080 on the Pi. At 12.9 minutes a live sample reported 59.74 FPS, 119.48 Hz controls, 27 input gaps and 32 missed PCM frames. Investigate these losses during sustained play before sign-off. Under WSL with llvmpipe, both players finished 45 fixed steps and both timed out during real-time flight. Real-time verification on a hardware-accelerated Linux x64 desktop remains open.

The [December 31 sustained results](MEASUREMENTS.md#chopper-2-on-the-2-gb-pi-5) cover the V8 branch before the Three.js and Rapier merge. One revised run completed after the startup silence change. Keep release sign-off open until the integrated player passes the shipped cartridge, memory and sustained checks below. Review the remaining queue event near the first picture and investigate any repeated losses during play.

### Sustained fullscreen comparison on a 2 GB Pi 5

Use the packed v0.2.1 and candidate players on the same Pi, the original v0.2.2 cartridge, a 1920×1080 display at about 60 Hz and the same active audio output. Stop other games and leave controls untouched. Keep the usual power governor and cooling. Record the OS, graphics and audio stack and any background load. Avoid profiling or taking screenshots during timed runs. Keep the original demo profile separate.

Build the memory cartridges on a development machine and copy `target/pi-memory` and the scripts `tools/{check-chopper2.py,check-pi-flight.py,check-pi-memory.py,pi_telemetry.py}` to the Pi. Keep the four Python files together.

~~~sh
python3 tools/check-pi-memory.py pack target/pi-memory --cart target/checks/zeus-cart
~~~

In the desktop session on the Pi, set `old`, `new` and `cart` to the three paths. Use fresh output directories for every comparison. Allow about an hour for the flights.

~~~sh
python3 check-pi-flight.py flights --previous "$old" --player "$new" --cart "$cart"
python3 check-chopper2.py "$new" "$old" "$cart"
python3 check-pi-memory.py run pi-memory --player "$new" --out memory
~~~

For quick feedback use `--quick` on the flight command and a separate output directory. This records one 180-second flight per player. Pass the same flag for offline analysis. The shorter run catches startup faults and common losses. Keep the four longer runs for release sign-off.

The four 900-second runs alternate v0.2.1 and the candidate. Use `--run 1` through `--run 4` to collect separately in that order. Run `python3 check-pi-flight.py flights` to reanalyse the logs and reports without replaying the game. If a flight is interrupted, preserve its logs and collect four consecutive complete flights. Odd numbers always select v0.2.1. For example, after an interrupted first run, collect `--run 2` through `--run 5` and analyse with `--first-run 2`. Keep `comparison.json`, each flight's report, log, metadata and telemetry, and the memory reports. Exclude profile data. The script checks completeness, hashes, player order, hardware path and counter continuity. Its `review` list flags worse group measurements for investigation. A completed recording alone does not qualify a release.

Compare both pairs and the totals. Check control, world, flight and rendering rates, presented FPS, frame intervals, input gaps, missed PCM frames and device underruns. Inspect the affected five-second windows for recurring losses even when totals improve. Investigate startup stalls, background pressure, swapping and throttling. Require performance at least as good as the old player and block visible or audible regressions. Fix confirmed player regressions and repeat the affected checks before sign-off. Watch and listen on the actual device. Restore the original demo after testing.

The Pi memory test keeps ordinary arrays live across every requested rank, verifies their contents and records separate peaks for the player and worker. It also checks safe rejection of an over-budget shared buffer, a successful small allocation and a clean relaunch. Run the multi-gigabyte address tests and the two-rank 640 MiB heap test on the larger Linux host.

## JavaScript parity

**Hardware verification remains open.** The player now includes the [Three.js r188 subset](sdk/three.md). The [inventory](sdk/js/api.json) tracks the 3D bindings and flags native calls missing from the shared reference. The [Three.js player sizes and headless results](MEASUREMENTS.md#threejs-r188-on-v8) cover the combined build. The earlier V8 measurements below predate the 3D integration. Include the Orrery and Automaton pairs in the next full hardware run and verify the signed macOS build before release.

Shipping requires equivalent game-facing behavior across the SDK languages, existing cartridge compatibility, real-time smoke tests on all three targets and publication of paired measurements. Resolve behavior differences and crashes before signing off. Review timings, input misses and sound dropouts per workload. There is no fixed percentage target for JavaScript speed.

The [current results](MEASUREMENTS.md#javascript-and-wasm-on-v8) include Windows and Pi 5 runs with hardware Vulkan and normal presentation, plus WSL software Vulkan. The Windows and Pi players passed the original Chopper 2 check. Six archived wasm32 examples also matched their saved Windows results. Windows and the Pi 5 completed the automated release suite with matching SHA-256 hashes for all 28 test cartridges. The WSL software Vulkan run used the same files. Mesa logged a file-open error with an empty path during the Pi Flight comparisons. All four renders succeeded and matched their expected pair. The Pi took about 90 seconds to stop the earlier demo via the remote app manager before testing. Native Linux x64 hardware and manual device checks remain open.

### Prepare one set of cartridges

Use a checkout with the SDK toolchain, Python 3.10 or newer, FFmpeg, `zeus2` and `zeus-cart`. Set `ZEUS_BIN` to the directory with both tools. The following commands use the checks build and hardware Vulkan.

~~~sh
export ZEUS_BIN=target/checks
python3 tools/js-api.py --check
npm ci --prefix tests/three --ignore-scripts
node tests/three/node_modules/playwright/cli.js install chromium --only-shell
python3 tools/check-three.py
python3 tools/check-three-js.py
sh tools/check-examples.sh
python3 sdk/js/examples.py --out target/games
python3 tools/check-js.py --export target/parity-tests
python3 tools/check-js-examples.py --games target/games
~~~

Review [the API inventory](sdk/js/api.json), the declarations and the exercises whenever a native API changes. The inventory checks symbol lists and module exports. Confirm equivalent behavior with executable tests and the physical controls. Review keyboard labels and text input, controller motion and feedback, window changes, speaker output and spatial audio on supported devices.

### Run on each target

Copy the same two cartridge directories and `tools/check-js-release.py`, `tools/check-js-target.py` and `tools/check-chopper2.py` to native Windows x64, native Linux x64 and a Pi 5. Use a normal desktop session with the display and audio enabled, a packed player and the matching previous release. Run the command with local paths on each system.

~~~sh
python3 tools/check-js-release.py evidence --collect --player path/to/zeus2 --previous path/to/v0.2.1/zeus2 --chopper path/to/Chopper2-v0.2.2.zcart --tests target/parity-tests --games target/games
~~~

Collection runs the API checks, nine C or C++ and JavaScript pairs, fixed-step Flight comparisons, four real-time pairs and the compatibility check above. Gather `windows.json`, `linux.json` and `pi.json` in one directory. From the matching source checkout, run `python3 tools/check-js-release.py evidence`, review all discrepancies and publish the hardware measurements alongside the release. Retain the reports with the corresponding player builds.

## 0.2.1 release

December 29, 2026. Prepared for the `v0.2.1` tag: one fix, for the fullscreen picture after the display changes on a Wayland desktop. The checks below ran on builds of `0407ee0`: Windows natively, Linux x64 and the Pi 5 cross-build from a clean clone under WSL (Ubuntu 22.04). The release commit after it changes documentation and one help text only.

| Target | Packed player | Evidence |
| --- | ---: | --- |
| Windows x64 | 6,898,176 bytes | 258 tests passed, three ignored. The UPX, example, usability, packaged SDK language and player checks passed on an RTX 5080. |
| Linux x64 | 6,522,188 bytes | 257 tests passed, three ignored. The UPX, example, usability, packaged SDK language and player checks and `cargo deny --locked check` passed under WSL with software Vulkan. |
| Raspberry Pi 5 | 5,903,296 bytes | On the 2 GB board, with the player from the download: the player check passed with all examples, four-rank Turbo and the corruption and isolation checks. The display check passed on Wayland with `--require-shared`. |

On Windows the live rebuild at the end of the usability check missed its 9 seconds while the WSL tests were using every core, and passed when run again by itself.

The fix was tried on the Pi, on a 4K display under labwc. Spin ran with `--fullscreen`, which put the display at 1920x1080, and `wlr-randr` then set the output back to 3840x2160, as a monitor that is plugged in does. With the 0.2.1 player the output was at 1920x1080 again 0.3 seconds later and stayed there. With the 0.2.0 player it stayed at 3840x2160. Both gave the desktop its own mode back on leaving. No monitor was unplugged for this.

The downloads were unpacked into a folder with spaces in its name on Windows and under WSL, and the checksums matched. On both, the SDK download's packer, found in `bin/PLATFORM` on `PATH`, created C, C++23 and Rust starters. They were built with the download's SDK, packed, validated and played for 20 headless frames by the released player with zero reported errors. Under WSL `cargo metadata --locked --offline` resolved in the extracted source archive. The source archive was made on Windows from a clone without line-ending conversion. The ARM64 packer of the download was started on the Pi and not used to build a game. The hands-on checks listed below remain open.

## 0.2.0 release

December 28, 2026. Prepared for the `v0.2` tag: the SVG Vector Graphics Co-Processor, the Sprite Co-Processor and PixiJS's API for C++23 and Rust. The checks below ran on builds of `ec4e9d1`: Windows natively, Linux x64 and the Pi 5 cross-build from a clean clone under WSL (Ubuntu 22.04). The release commit after it changes documentation and one help text only.

| Target | Packed player | Evidence |
| --- | ---: | --- |
| Windows x64 | 6,898,688 bytes | 258 tests passed, three ignored. The UPX, example, usability, packaged SDK language and player checks passed on an RTX 5080. |
| Linux x64 | 6,521,836 bytes | 257 tests passed, three ignored. The UPX, example, usability, language and player checks and `cargo deny --locked check` passed under WSL with software Vulkan. |
| Raspberry Pi 5 | 5,902,848 bytes | **Not run on the board.** The build was cross-compiled and packed, and UPX verified its round trip. See below. |

**The Pi 5 player of this release has not run on a Pi.** A build of the same vector and sprite code, made earlier the same day from the branch before it was rebased, ran Drops and Sprites on the 2 GB board for the [measurements](MEASUREMENTS.md#sprite-co-processor-and-the-pixijs-layer). That build lacked `6f188ad`, the fix for writes of no bytes in Zap's memory code. The player check, the display check and the ARM64 packer were not run for 0.2.0. Run `python3 tools/check-player.py ./zeus2 path/to/carts` and `python3 tools/check-display.py ./zeus2 path/to/carts/spin.zcart` on the board with this release's player.

The example and player checks now include Ionwake (`vectors`), Drops (`pixi`), Sprites and a behaviour test of the PixiJS layer in C++ and Rust (`tests/pixi`).

The downloads were unpacked into a folder with spaces in its name on Windows and under WSL, and the checksums matched. On both, the SDK download's packer, found in `bin/PLATFORM` on `PATH`, created C, C++23 and Rust starters. They and the Sprites and Drops examples in C++ and Rust were built with the download's SDK, packed, validated and played for 20 headless frames by the released player with zero reported errors. On Windows `zeus-cart vector` compiled Ionwake's seven drawings and the example played. Under WSL `cargo metadata --locked --offline` resolved in the extracted source archive, which has Unix line endings. The source archive was made on Windows from a clone without line-ending conversion, since `tools/package-source.py` needs a newer Git than Ubuntu 22.04's 2.34. The hands-on checks listed below remain open.

## 0.1.0 release

December 28, 2026. Prepared for the `v0.1` tag, the first public release. The checks below ran on builds of `f3ea88a`: Windows natively, Linux x64 and the Pi 5 cross-build from a clean clone under WSL (Ubuntu 22.04). The release commit after it changes documentation only.

| Target | Packed player | Evidence |
| --- | ---: | --- |
| Windows x64 | 6,638,080 bytes | 250 tests passed, three ignored. The UPX, example, usability, packaged SDK language and player checks passed on an RTX 5080. |
| Linux x64 | 6,266,156 bytes | 249 tests passed, three ignored. The UPX, example, usability and player checks and `cargo deny --locked check` passed under WSL with software Vulkan. |
| Raspberry Pi 5 | 5,673,620 bytes | On the 2 GB board the player check passed with all examples, four-rank Turbo and the corruption and isolation checks. The display check passed on Wayland, with shared images on every default submission. The ARM64 packer validated all 15 cartridges and created a starter. |

The SDK download was unpacked into a folder with spaces in its name on Windows and under WSL. Its packer, found in `bin/PLATFORM`, created C, C++23 and Rust starters that were built with the download's SDK, packed, validated and played for 20 headless frames by the released player. `sdk/dev.sh` and `zeus-cart dev` started the player from `PATH`. Under WSL the checksums matched and `cargo metadata --locked --offline` resolved in the extracted source archive. The packaged language check did not run under WSL, and the Pi packer was not used to build a game. The hands-on checks listed below remain open.

## Async preparation and event waits

December 27, 2026. Local verification against `ae13021` with the asynchronous extensions. No tag or public release was made. See the [per-operation timings and whole runs](MEASUREMENTS.md#async-gpu-and-web-audio-preparation).

| Area | Evidence |
| --- | --- |
| Compatibility | The new import is optional. A Texture cartridge built with the preceding SDK rendered 20 of 20 headless frames with zero reported errors. Standard WebGPU entry points still use their original signatures. |
| Workspace | Windows x64 ran 208 tests successfully with three ignored. Added coverage includes snapshotting padded partial mip uploads across layers, GPU readback after handle release, resize quota and busy errors, deferred installation, rank ownership, cancellation, and audio reservations and transitions. |
| SDK | Source and packaged C, C++23 and Rust games passed the language checks. Two decoder ranks exercised capacity, frame ownership, abandoned waits, reset and flush EOF. A resizing Rust game observed cancellation and completed its chained pagehide save. A real window exposed a race when a queued allocation held the broker connection. An explicit shutdown signal fixed it. Ten consecutive Windows launches alternated shared and forced-copy modes and completed their saves. The C and Rust windowed shutdown regressions passed on Windows, WSL and the Pi. |
| Player | The packed player checks passed on Windows, Linux under WSL and the Pi, including scripted controls and four-rank Turbo. Windows audio, video and GPU readback checks also passed. The display suite exercised triple and double FIFO, preview takeover, resizing, pause, screenshots and forced copies. Every default-transport submission used shared images. |
| Performance | Packed players ran seven paired workloads on Windows x64, WSL x64 with software Vulkan, and a physical Pi 5. Each platform completed headless, shared and forced-copy runs. The Pi shared-window p95 interval fell from 33.45 to 24.79 ms. |

Keep the extensions opt-in. Submission and completion have different costs. Input misses varied across runs. In the final shared-window runs WSL missed four ticks with asynchronous preparation and one with synchronous calls. The Pi missed one and two respectively. Earlier asynchronous runs missed 39 ticks on WSL and 11 on the Pi. Repeat on an idle system with a continuous audio graph, log input and audio deadlines during each resize, and verify native Linux graphics, physical motion sensors, haptics, focus changes and audible output before release. The timed workload tears down the context after each trial, so its underrun counts include intentional gaps. Separate six-second Tone runs used dummy audio and also showed some underruns.

## Async SDK readiness

December 26, 2026. Internal builds from `f0af48f`, following the SDK checkpoint at `dd6ae31`. No version change, tag or public distribution. Each platform qualifies independently. The [measurements](MEASUREMENTS.md#async-sdk-readiness) include the tested hardware and run lengths.

| Target | Evidence from this review | Remaining hands-on checks |
| --- | --- | --- |
| Windows x64 | 180 tests passed, three ignored. Packed player, process isolation, all three packaged SDKs, hot reload, examples, audio, video, usability and windowed presentation passed on an RTX 5080. | Physical controls, touch, listening and removable media |
| Linux x64 | 180 tests passed, three ignored. Ubuntu 22.04 under WSL with software Vulkan passed the packaged SDK, process isolation, examples, audio, video and scripted usability checks. | Native Linux GPU and desktop, display changes and physical devices |
| Raspberry Pi 5 | 179 compiled tests and the isolation harness passed on the 2 GB board. The packed player ran the example suite and all three Windows-built game starters. C++ and Rust first and last frame hashes matched. The connected pad was recognized and its rumble request completed. | Verify the vibration and buttons by hand, listen for audio issues, check touch and removable media. Investigate missed input ticks under load. |

The Pi test count excludes desktop documentation tests. The three ignored desktop tests are a timing probe and two documentation examples. The CI workflow builds and packs each starter on both desktop hosts. Linux also runs the game SDK tests and verifies the Rust bindings. These steps were exercised locally. The hosted workflow still needs its first run.

### Evidence for the reliability fixes

- A Rust task waiting on device loss no longer consumes the shutdown window. Both checkpoint examples reopened the previous save, chained writes completed and a rejected final write failed the session. A separate interruption test reopened the previous catalog and removed an unpublished blob.
- Real ARM64 hardware passed scalar, SIMD and lane-store boundary tests before and after growing Wasm memory. A trapping store left all 16 bytes at the end of memory unchanged.
- The Vulkan renderer selects FIFO on initial creation and every resize. The display test checks consecutive picture numbers, both transports, pause, resizing, PNG integrity and final headless readback. The dummy SDL driver remains available for automated UI tests.
- A five-minute simulated audio clock injected a stall every second. Old worklet output was discarded and each later quantum kept its deadline. The second 60-second Pi Stress run reported zero audio underruns. This counter cannot establish audible quality.
- The unit and scripted checks covered locale keys, accessibility settings, keyboard dismissal, exit confirmation, save corruption, undo and simulated missing or changed backup media. For manual checks use expendable data. Remove the test drive during both backup and restore, restart, and verify the previous healthy data or its undo. Check Japanese and Chinese composition with native input methods and have native speakers review the new display warning.

### Build checks

The player import, font, dependency, decoder, UPX round-trip and licence checks ran on all three targets. The notices list 220, 209 and 208 player packages on Windows, Linux and Pi respectively, and 32 packer packages on each. The local `cargo deny --locked check` passed. `cargo audit` reported one maintenance warning for `ttf-parser 0.25.1`, still brought in by the font renderer. Continue tracking [RUSTSEC-2026-0192](https://rustsec.org/advisories/RUSTSEC-2026-0192.html).

Run the [build and test commands](README.md#building) on each desktop. For a Pi cross-build, run the ARM64 test executables on the board. Supply the matching source and set `CARGO_MANIFEST_DIR` to the corresponding audio or gpu-abi crate for the generated-file tests. Set `CARGO_BIN_EXE_zeus2` to the ARM64 player for the library-lock test. Run `python3 tools/check-player.py path/to/zeus2 path/to/games` and `python3 tools/check-display.py path/to/zeus2 path/to/games/spin.zcart` on the board.

---

## Earlier review at 56ada05

December 26, 2026 · 0.1.0 · `codex/release-review` integrated with `master` at `56ada05`

All three targets passed that round of automated checks. The ARM64 store and audio worklet follow-ups are covered in the current review above. The packed Pi 5 release ran on 2 GB hardware with V3D acceleration. The [build sizes and Stress measurements](MEASUREMENTS.md#release-review-december-26-2026) include the hardware results.

## What changed

| Priority | Finding and impact | Change and regression coverage |
| --- | --- | --- |
| High | A failed undo copy could leave a player with deleted or replaced progress. New builds could retain permission to share saves even after preservation failed. | Verify the replacement first. Preserve the current set before publishing a change or approval. Restore the previous undo index on publication failure. Tests cover a busy undo store, invalid sources, a failed publish, restart and one-shot undo. |
| High | Blocking every failed copy would also prevent restoring a good backup over damaged local data. | A separate Cancel-first confirmation permits a full, verified restore only after confirming local damage again. An I/O error or failed preservation of healthy data stops the operation. Tests cover broken catalogs, broken files, a missing source and a healthy destination. |
| High | A drive could disappear or its backup could change while the confirmation was open. Exiting could cut off a background copy. | Recheck the mounted path, catalog size and modification time before copying. Join pending work on exit. A simulated drive change and the scripted Cancel → Delete → Undo sequence exercise these paths. |
| High | Developer and headless sessions could overwrite another session's settings or play-time counters. | All writers acquire the library lock before loading settings. Tests cover four launch modes, the error that triggers the translated alert and opening the library again after release. Concurrent runs need distinct `--data` folders on storage that supports locking. |
| High | Report rotation could delete unrelated notes. Shelf cleanup could delete an unrelated PNG. | Keep the five newest reports identified by Zeus filenames and headers. Limit thumbnail cleanup to digest filenames. Tests keep player-created files in both directories. Remembered covers now share the live scan's 32 MiB budget. |
| Medium | Some exits skipped confirmation. A controller's Start button could fail to accept text in a game. | All in-app exits default to Cancel. Back cancels. A window close skips the prompt. A short Start tap accepts once, while holds and chords remain pause gestures. Tests cover the shelf, pointer, Settings and controller state transitions. |
| Medium | Coverless games repeated the title, and a search or tab change could leave the first result out of view. | Generate a stable pixel-art cartridge from the game ID, with a high-contrast variant. Reset scroll with the selection. Review captures include both contrast modes and all nine locales. |
| Medium | Running `sdk/dev.sh` from the packaged SDK looked inside a second `target/release` folder. | Discover both adjacent tools while respecting explicit paths. A live rebuild test uses spaces in both kit and project names, breaks compilation and resumes after an edit. |
| Medium | The packer notices omitted 15 third-party packages. Three player dependencies omitted their licence files from the downloaded crates. | Resolve the same features as the build and use the [pinned upstream notices](tools/notices.py) for the three exact versions. CI checks both lists, packer-only dependencies and missing texts. |

## Evidence

| Local check | Windows x64 | Ubuntu 22.04 x64 under WSL | Pi 5 ARM64 |
| --- | --- | --- | --- |
| Workspace tests | 150 passed, 3 ignored | 150 passed, 3 ignored | 150 passed, 3 ignored |
| Process isolation, including the packed harness | Passed | Passed | Passed |
| Linked imports, dependency and font checks, UPX integrity and byte-for-byte unpack | Passed | Passed | Passed in local cross-build |
| All nine SDK examples and the console fixture | Passed | Passed | Passed with Pi builds of the games |
| Scripted usability, exit and live rebuild checks | Passed | Passed | Passed |
| Player / packer third-party package counts | 195 / 32 | 184 / 32 | 183 / 32 |

The ignored tests are an audio timing probe and two documentation examples. The example checks cover worker shutdown, time limits, cartridge and save checksums, GPU output, audio signal, simulated input and save isolation. The new menu check compares restored bytes and reopens the game to verify its play count. Layout checks cover nine languages, five scales and four viewport sizes. The archive checks verified both executables, all nine example manifests, SDK files, UPX notices and the restored licence texts.

The Pi ran cross-compiled ARM64 test binaries, including 149 active unit and integration tests and one documentation example. It also rebuilt the games locally with WASI SDK 35 and the packaged packer.

The earlier visual checks and performance measurements used the player at `1429f1e`. The desktop screenshot matrix used SDL's dummy video driver. On the Pi, a separate Wayland run captured the shelf, game options, Settings, exit dialog, pause and resume. Cancel returned to a pixel-identical shelf. The connected pad appeared in Settings. Inputs were scripted.

The [Pi measurements](MEASUREMENTS.md#pi-5-windowed-playback) explain a Mesa error line present on both builds. The worker's primary device probe logged an empty filename before the render device opened successfully. All 12 headless Stress runs used V3D and matched the first and last frame on the Pi.

The dependency audit found zero vulnerability matches among 255 locked packages against 1,691 RustSec advisories at `bc59f0e1` on December 24. It reported one maintenance warning for `ttf-parser 0.25.1` through `fontdue`. [RustSec lists no patched version](https://rustsec.org/advisories/RUSTSEC-2026-0192.html). Track the font renderer's upgrade path. Local `cargo deny --locked check` passed. Clippy reported warnings including large variants, argument counts and fixed-size chunks. The review checks specific protections and does not certify the sandbox.

## Follow-up items recorded at 56ada05

1. **Before ARM64 sign-off**, verify the separately tracked AArch64 multi-byte store fix and its specific regression on the hardware. The existing workspace tests passed on the Pi, including the bounds tests. This branch does not include the separate fix.
2. **Before audio sign-off**, check the separately tracked worklet stall and drift changes. Windowed Stress reported zero audio underruns on the Pi, including a 60-second run. The underrun counter cannot establish long-term synchronization or audible quality.
3. **Before a public build**, check a native x64 Linux GPU, physical controller input, touch gestures, rumble, and drive removal during backup and restore. Matching paths, sizes and timestamps do not uniquely identify media. Simulated changes also cannot model power loss.
4. **For localization QA**, check Japanese and Chinese input with the system keyboard and IME. Their on-screen search keyboards still rely on physical input for those scripts. Review the new damage and drive warnings with native speakers.

## Reproducing desktop checks

After the [release builds](README.md#building), run the following in a POSIX shell. On Linux use `python3` where appropriate. All player checks use temporary data folders.

```sh
cargo test --locked --profile checks --workspace --features zeus-cart/tool
python tools/check-upx.py
sh tools/check-examples.sh
sh tools/check-usability.sh
cargo deny --locked check
cargo audit
```

The dependency commands require the corresponding Cargo tools. The [CI workflow](.github/workflows/ci.yml) also shows how to generate and check each target's notices.
