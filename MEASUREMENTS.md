# Zeus 2 release measurements

## V0.3 player tests

January 1, 2027. The [release checks](RELEASE_REVIEW.md#030-release) used the same prepacked cartridges for Windows, Linux and Raspberry Pi 5. The 33 functional cartridge hashes matched across all three runs. The table pairs each native SDK example with its JavaScript version. Each column gives **native / JavaScript** for a six-second windowed run. The interval is the 95th percentile between presentations. Counts are per run.

| System | Example | FPS | Interval p95 (ms) | Missed inputs | Audio underruns |
| --- | --- | ---: | ---: | ---: | ---: |
| RTX 5080 | Automaton | 60.09 / 60.07 | 17.12 / 17.26 | 0 / 0 | 0 / 0 |
| RTX 5080 | Orrery | 60.15 / 60.01 | 17.23 / 17.20 | 0 / 0 | 0 / 0 |
| RTX 5080 | Spin | 60.11 / 60.13 | 17.37 / 17.11 | 0 / 0 | 0 / 0 |
| RTX 5080 | Sprites | 60.02 / 60.06 | 17.14 / 17.30 | 0 / 0 | 0 / 0 |
| RTX 5080 | Video | 60.12 / 60.12 | 17.40 / 17.23 | 0 / 0 | 0 / 0 |
| RTX 5080 | Stress | 60.10 / 60.17 | 18.41 / 17.81 | 0 / 0 | 0 / 0 |
| Pi 5 | Automaton | 60.00 / 59.73 | 16.74 / 16.79 | 0 / 1 | 0 / 0 |
| Pi 5 | Orrery | 59.97 / 59.98 | 16.75 / 16.76 | 0 / 2 | 0 / 0 |
| Pi 5 | Spin | 59.98 / 59.98 | 16.76 / 16.76 | 0 / 0 | 0 / 0 |
| Pi 5 | Sprites | 59.98 / 59.99 | 16.75 / 16.83 | 0 / 0 | 0 / 0 |
| Pi 5 | Video | 59.99 / 59.99 | 17.39 / 16.93 | 0 / 0 | 0 / 0 |
| Pi 5 | Stress | 59.75 / 58.03 | 18.92 / 20.63 | 0 / 1 | 0 / 0 |
| WSL software Vulkan | Automaton | 90.25 / 92.00 | 13.30 / 13.28 | 6 / 2 | 0 / 0 |
| WSL software Vulkan | Orrery | 53.66 / 51.80 | 20.64 / 22.18 | 2 / 1 | 0 / 0 |
| WSL software Vulkan | Spin | 187.94 / 184.58 | 6.20 / 6.24 | 0 / 1 | 0 / 0 |
| WSL software Vulkan | Sprites | 18.81 / 18.77 | 60.67 / 62.09 | 42 / 39 | 0 / 0 |
| WSL software Vulkan | Video | 99.83 / 100.35 | 11.69 / 11.54 | 13 / 10 | 0 / 0 |
| WSL software Vulkan | Stress | 13.72 / 12.91 | 78.33 / 85.61 | 29 / 45 | 1 / 0 |

WSL used llvmpipe (Mesa 23.2.1, LLVM 15.0.7). Its displayed rates and misses reflect software rendering and WSLg. The hardware runs used the RTX 5080 on Windows and the Pi 5’s V3D 7.1.10.2 under Wayland.

### Sustained Chopper 2 flights

On the 2 GB Pi 5, the v0.2.1 and v0.3 players alternated for four 900-second fullscreen runs of Chopper 2 v0.2.2. All runs used 1920 × 1080 at 60 Hz, HDMI audio, shared presentation and four Turbo ranks. The cartridge counters below exclude two five-second warm-up windows per run. Player input and audio counters cover the full run.

| Run | FPS | p95 / p99 (ms) | Controls / world / flight (Hz) | Rendering (FPS) | Input gaps | Missed PCM frames | Missed inputs | Underruns | Peak worker (MiB) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 · v0.2.1 | 59.85 | 18.67 / 20.83 | 119.90 / 59.95 / 119.90 | 59.85 | 85 | 192 | 96 | 4 | 881.1 |
| 2 · v0.3 | 59.81 | 16.96 / 19.75 | 119.99 / 60.00 / 119.99 | 59.82 | 5 | 0 | 54 | 1 | 975.7 |
| 3 · v0.2.1 | 59.82 | 19.23 / 21.18 | 119.91 / 59.95 / 119.91 | 59.82 | 82 | 288 | 84 | 1 | 965.3 |
| 4 · v0.3 | 59.90 | 17.74 / 20.52 | 120.00 / 60.00 / 120.00 | 59.90 | 0 | 0 | 58 | 3 | 942.1 |

Across two runs each, presentation averaged 59.84 FPS on v0.2.1 and 59.85 on v0.3. The mean p95 interval fell from 18.95 to 17.35 ms. Host input misses fell from 180 to 112. The cartridge reported 167 input gaps in 354 measured windows on v0.2.1 and five in 353 on v0.3. All five were in the first v0.3 flight, in windows 8, 131 and 134. Missed PCM frames in those windows and the rest of the measured v0.3 flights totaled zero, down from 480. The last flight did miss 64 PCM frames during warm-up.

The first picture took longer on v0.3, averaging 5.96 seconds compared with 4.22. Its longest presentation interval was 75.51 ms, compared with 65.42 ms for v0.2.1. The player reported four audio queue underruns on v0.3 and five on v0.2.1. In each v0.3 run the first underrun came about 0.16 seconds after game audio began, near the first picture. The reports give only the time of the first underrun. These counters cannot establish audible quality.

No throttling flags appeared. The maximum temperature was 76 °C. The worker used up to 126.3 MiB of swap in run 1 and 78.4 MiB in run 4. The separate Pi memory checks passed four ranks of 128 MiB, two ranks of 256 MiB and one rank of 640 MiB with no worker swap. Peak worker memory for those checks was 687.0, 646.7 and 754.8 MiB respectively. An over-budget allocation failed safely, a smaller allocation succeeded and the game relaunched.

## Size-optimized player with Rapier

December 31, 2026. These [integrated builds](https://github.com/fechols/zeus2/commit/17428d5ecc0c27d3d9f7f967d8265a101fcbaabc) include Rapier 0.36.1 for both 2D and 3D, Three.js r188 and sandboxed V8. The player, the separate packer and their bundled dependencies use `-Os` or Rust `opt-level=s`. The build checks the compiler flags and the linked V8 archive. All sizes are in bytes.

| Platform | Linked player | UPX player | zeus-cart | Player Rust libraries | Native compile commands |
| --- | ---: | ---: | ---: | ---: | ---: |
| Windows x64 | 62,396,416 | 21,972,480 | 5,446,144 | 283 | 721 |
| Linux x64 | 65,314,016 | 22,229,056 | 4,068,648 | 280 | 762 |
| Raspberry Pi 5 | 64,830,304 | 20,864,476 | 3,881,584 | 279 | 771 |

Compared with the [earlier Rapier build](#native-rapier-on-windows), the Windows player saved 6,156,800 bytes before packing and 1,313,792 bytes after packing. The [controlled comparison below](#optimizing-the-distribution-for-size) predates the addition of physics and isolates the effect of switching V8.

Windows and Linux each passed 220 workspace tests. The C and C++ physics examples passed with both memory widths and one and two ranks on both desktops. Rust passed on wasm32 on both desktops and wasm64 in WSL. All three targets ran the same 15 cartridges, including the physics worklet tests and the Wasm and JavaScript variants of Spin and Stress. On the Pi, Twin Gravity rendered 240 frames, and the concurrent 2D and 3D test reached tick 240 in both worlds with 256 bodies each.

## Apple silicon V8

On December 31, 2026, two independent Apple silicon builds on [the distribution branch](https://github.com/fechols/zeus2/actions/runs/53057329776/job/164293661680) and [master](https://github.com/fechols/zeus2/actions/runs/53059926523/job/164302175475) initialized a V8 isolate with `--sandbox-prohibit-insecure-mode` and passed the compiler checks for `-Os` and `apple-m1`. The resulting static archives matched byte for byte (131,035,176 bytes, 1,950 arm64 Mach-O objects). The Rust bindings also matched (41,139 bytes). These are build-cache sizes. Signed app and display checks require an Apple development identity and a desktop session.

## Optimizing the distribution for size

December 31, 2026. The two builds used the same Zeus 2 sources at [`82562ec`](https://github.com/fechols/zeus2/commit/82562ec1ca997fc883799df830216bb4881720bd), the same size-optimized Rust and native dependencies, and the same UPX 5.3.1 options. Only V8 changed. The comparison build used the project's previous `-O2` archives. The new build used [sandboxed V8 158.1.0 built with `-Os`](https://github.com/fechols/zeus2/releases/tag/v8-158.1.0-os-v1), including the snapshot generator, compiler, C++ bindings and Rust components. Both configurations have pointer compression and the V8 sandbox enabled. Runtime JIT code is outside these compiler settings.

All sizes are bytes. The separate `zeus-cart` executable has no V8 dependency and stays unpacked. Each UPX round trip reproduced the linked player byte for byte.

| Platform | Linked, old V8 | Linked, new V8 | Packed, old V8 | Packed, new V8 | Packed savings | zeus-cart |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Windows x64 | 63,932,416 | 57,776,640 | 21,672,448 | 20,360,704 | 1,311,744 (6.1%) | 5,427,200 |
| Linux x64 | 67,628,128 | 61,041,888 | 21,854,248 | 20,621,680 | 1,232,568 (5.6%) | 4,049,608 |
| Raspberry Pi 5 | 64,240,480 | 61,291,360 | 20,389,112 | 19,422,108 | 967,004 (4.7%) | 3,861,104 |

Windows and Linux target x86-64-v3. The Pi build was cross-compiled for Cortex-A76 in WSL. The player audits checked 721, 762 and 771 C and C++ commands respectively and the Rust flags for 257, 254 and 253 target libraries, including the rebuilt standard library. The packer audits checked 333, 336 and 335 native compile commands. The wasm64 guest library build used `-Os` on all 2,093 commands.

### Linked code and build cache

The `.text` section holds machine code. We used its virtual size in the Windows PE header and the section sizes from `size -A -d` on the Linux and Pi ELF files, before packing. The two rightmost columns give the sizes of the uncompressed V8 static libraries in the build cache. They include object files and metadata the linker can discard. The cache takes more disk space even though all three players are smaller.

| Platform | Previous .text | New .text | Code saved | Previous V8 archive | New V8 archive |
| --- | ---: | ---: | ---: | ---: | ---: |
| Windows x64 | 42,692,806 | 36,649,222 | 6,043,584 (14.2%) | 250,024,770 | 301,157,774 |
| Linux x64 | 42,239,568 | 35,014,224 | 7,225,344 (17.1%) | 177,053,164 | 194,768,222 |
| Raspberry Pi 5 | 38,536,460 | 34,520,716 | 4,015,744 (10.4%) | 175,819,906 | 201,174,030 |

### Stress playback

Each pair used the same packed Stress cartridge and an empty data directory per build. [The benchmark](tools/benchmark.py) ran one warmup and five measured runs per build, alternating order. Each run used `--headless-seconds 5`. The JavaScript game can wait for its workers without presenting a picture, so the rate counts completed pictures over actual play time. Each sample required audio, a changing image and zero reported errors or undeclared pipelines. The results are medians. Paired values show the old V8 first. Startup measures time to first picture inside the player.

| Test host | Game | Old pictures/s | New pictures/s | Startup ms | Frame p95 ms |
| --- | --- | ---: | ---: | ---: | ---: |
| Windows, RTX 5080 | Wasm | 436.03 | 440.18 | 353 / 347 | 3.19 / 3.13 |
| Windows, RTX 5080 | JavaScript | 263.14 | 258.99 | 394 / 402 | 4.75 / 4.81 |
| WSL, llvmpipe | Wasm | 14.95 | 14.93 | 416 / 408 | 68.22 / 68.10 |
| WSL, llvmpipe | JavaScript | 14.01 | 14.06 | 452 / 458 | 73.31 / 71.78 |
| Pi 5, V3D | Wasm | 96.97 | 97.05 | 158 / 157 | 10.76 / 10.30 |
| Pi 5, V3D | JavaScript | 79.98 | 81.29 | 224 / 225 | 13.82 / 13.80 |

The Windows tests used the hardware Vulkan driver. WSL used Mesa software rendering. The Pi tests ran on a physical 2 GB Raspberry Pi 5. Small differences in these short runs can reflect normal variation.

### Pi 5 code size and fullscreen playback

The Pi player saved **3.83 MiB of code**. The unwind tables (`.eh_frame` and `.eh_frame_hdr`) grew by 1,102,640 bytes. The whole linked file shrank by 2,949,120 bytes. On the test Pi, Linux reported 64 KiB of instruction cache and 512 KiB of L2 per core with 2 MiB of shared L3. The code reduction is 1.91 times the L3 capacity. How much code executes frequently depends on the game.

For a fixed 120 pictures of Wasm Stress, both packed players produced the same first image. The median elapsed time went from 1,397 to 1,387 ms, startup from 159 to 158 ms and frame p95 from 10.92 to 10.70 ms.

For fullscreen playback, both packed players drew at 1280 x 720 on a 1920 x 1080 display. We used `--seconds 12 --fullscreen --display-refresh` with the same warmup and alternating order as above. The player excludes the first two seconds after the first picture from display timing. Pairs show medians with the previous V8 first. Underruns are totals across all five measured runs.

| Game | Previous FPS | New FPS | Picture interval p50 ms | Picture interval p95 ms | Audio underruns |
| --- | ---: | ---: | ---: | ---: | ---: |
| Wasm | 54.60 | 54.80 | 17.35 / 17.30 | 29.27 / 29.26 | 1 / 0 |
| JavaScript | 52.21 | 52.09 | 17.90 / 17.95 | 28.44 / 28.85 | 0 / 0 |

The Pi reported no throttling (`vcgencmd get_throttled` returned `0x0`). Both players logged a Mesa file-open diagnostic with an empty path. The player reports identified V3D 7.1.10.2 with Mesa 26.2.8 and recorded zero game errors and zero undeclared pipelines in every run.

### Pi 5 instruction-cache counters

We repeated the fullscreen comparison using the unpacked players to exclude UPX startup. The Pi's Cortex-A76 counters covered user-space execution in the player and its descendants from launch to exit, including V8, generated code, rendering, and startup. A title card identified each game and build before the measured process started. There was one warmup and five measured runs per game and build, alternating order. All four events ran for the full counting interval. The maximum temperature sampled after a run was 76.0 degrees Celsius, with no throttling reported.

Each entry is a median of per-run values, with the previous V8 first. We read `l1i_cache_refill`, `l1i_cache`, `inst_retired` and `cpu_cycles` via Linux `perf_event_open` using the event numbers in `/sys/bus/event_source/devices/armv8_cortex_a76/events`. Refills per picture use `pictures_submitted` to include the two seconds of play excluded from FPS. All rates cover the whole process tree.

| Game | L1 instruction refills per picture | Change | Refills per 1,000 instructions | Refills / cache accesses | FPS |
| --- | ---: | ---: | ---: | ---: | ---: |
| Wasm | 100,291 / 94,626 | -5.65% | 6.01 / 5.73 | 1.83% / 1.77% | 55.20 / 54.70 |
| JavaScript | 558,374 / 536,282 | -3.96% | 8.70 / 8.39 | 2.97% / 2.89% | 51.94 / 51.62 |

Both games had fewer median refills per picture with the smaller player. The fullscreen FPS differences were below 1%. The baseline Wasm player had one audio underrun in these measured runs. The other runs had none.

## Native Rapier on Windows

December 31, 2026. The Windows x86-64-v3 build based on `82562ec`
included Rapier 0.36.1 for both dimensions, the Three.js r188 subset and V8
158.1.0. It measured **68,553,216 bytes** before UPX and **23,286,272 bytes**
after packing. The V8 integration branch at `49dce43` measured 68,555,264
and 23,287,808 bytes respectively. Both builds used `-Os` for the Rust
player and Rapier and the previous `-O2` V8 archive with vectorization.
See the [size-optimized build](#size-optimized-player-with-rapier) for
the results with `-Os` applied to V8 as well.

The [overlap check](tests/js/physics-overlap/main.js) submits 240 steps
in two worlds with 256 dynamic bodies each. V8 samples the published
frames in a loop before awaiting either ticket. Both simulations should
advance while the JS thread is busy. The number of intermediate frames
a reader observes depends on scheduling. Pack `tests/js/physics-overlap`
with `zeus-cart pack` or run `python tools/check-js.py`.

## Three.js r188 on V8

December 31, 2026. These measurements used the 3D worktree based on `e2b8e55`, before the 1 GiB JavaScript heap change in `d4c8620`. The combined player includes the [39-type Three.js subset](sdk/three.json), native glTF loading, the WASM bindings and the SPIR-V renderer. Release builds used `-Os`. The size check used the project's UPX 5.3.1 settings and verified exact unpacking on all three binaries.

| Player | Before UPX (bytes) | Packed (bytes) |
| --- | ---: | ---: |
| Windows x64 | 63,932,416 | 21,674,496 |
| Linux x64 | 67,628,128 | 21,852,888 |
| Raspberry Pi 5 arm64 | 64,174,944 | 20,389,216 |

The [shared scene](tests/three/shared.js) ran in Chromium with the official r188 package and in the Windows, Linux and Pi players. All 13 groups of samples agreed, including scene traversal, constructor results, imported skinning, material edits and animation matrices. The Windows test also compared JavaScript and C++ at 24 pixel locations on a common adapter. The final C++ Automaton frame at step 68 matched for wasm32 and wasm64.

### JavaScript model loading

[Automaton](sdk/examples/automaton/main.js) ran headless for 100 fixed steps on unpacked players. Each row gives the first load followed by medians of five additional runs on Windows and WSL, or two on the Pi. Load time spans `await loader.loadAsync(...)`, including decoding and building the JavaScript objects. JavaScript uploads geometry and images on first draw. Startup is the player's reported `startup_ms`. Peak is the highest sampled worker working set on Windows or resident high water mark on Linux. The frame columns give the median of each run's p50 and p95.

| Target | Asset | First load (ms) | Warm load (ms) | Startup (ms) | Peak (KiB) | Frame p50 / p95 (us) |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Windows, RTX 5080 | GLB | 5.92 | 7.19 | 747 | 211,604 | 2,005 / 2,868 |
| Windows, RTX 5080 | glTF + BIN | 6.71 | 8.53 | 749 | 212,480 | 2,032 / 2,900 |
| Windows, RTX 5080 | Textured GLB | 56.30 | 56.91 | 889 | 226,468 | 2,169 / 2,838 |
| Linux, WSL llvmpipe | GLB | 64.64 | 63.21 | 1,568 | 164,624 | 12,081 / 18,141 |
| Linux, WSL llvmpipe | glTF + BIN | 59.96 | 56.85 | 1,518 | 166,432 | 11,295 / 16,735 |
| Linux, WSL llvmpipe | Textured GLB | 96.70 | 109.77 | 1,637 | 191,192 | 12,186 / 20,182 |
| Pi 5, V3D | GLB | 11.00 | 12.14 | 552 | 100,576 | 4,916 / 7,261 |
| Pi 5, V3D | glTF + BIN | 11.09 | 10.80 | 531.5 | 100,616 | 4,615.5 / 7,731.5 |
| Pi 5, V3D | Textured GLB | 75.50 | 73.46 | 601 | 118,064 | 4,570 / 7,649.5 |

The GLB and split scenes produced identical final images on each device. The three instrumented cartridges were 4,902, 4,785 and 34,836 bytes respectively. The [textured variant](tests/three/fixtures.py) adds a synthetic 1024 by 1024 PNG. The desktop also ran builds during this round. WSL used software Vulkan. The 2 GB Pi ran another game concurrently, with the benchmark in a separate 216 MiB scope at CPU weight 20. Use an idle machine and hardware Vulkan for release comparisons.

```sh
python3 tools/benchmark-three.py --js --build target/bench-three-js
python3 tools/benchmark-three.py --prebuilt target/bench-three-js --player target/release/zeus2
```

Set `ZEUS_BIN` to the packer directory. On Windows install `psutil`. The Pi run used `--runs 2`, and WSL used `--software-gpu`. See [direct glTF loading](#direct-gltf-loading) for the earlier C++ measurements.

## V8 player sizes

December 31, 2026. We built the players from `d94886c` with the [1 GiB JavaScript heap limit](sdk/js/README.md#memory), the updated V8 boot badge and the threers renderer. These players embed V8 158.1.0 with pointer compression and the V8 sandbox. The default distribution build optimizes Rust and native code for size with fat LTO and a single Rust codegen unit. UPX 5.3.1 packs a separate copy. The build verifies an exact unpacking round trip. Each result is one executable, excluding licence files and the developer packer.

| Platform | Before packing, bytes | Packed, bytes |
| --- | ---: | ---: |
| Windows x86-64-v3 | 63,669,760 | 21,593,600 |
| Linux x86-64-v3 | 67,370,080 | 21,778,236 |
| Pi 5 AArch64 | 63,978,336 | 20,316,484 |

These results used the earlier `-O2` V8 archive on the V8 branch before the Three.js and native Rapier merge. The build now reports unpacked and packed sizes without enforcing the former 69,000,000-byte Windows limit.

~~~sh
python tools/build.py --out target/dist
python tools/build.py --platform pi --out target/dist-pi
~~~

The first command runs on Windows or Linux. The Linux x64 build used WSL. The second command cross-compiles on Linux with the Pi sysroot. The packed Windows and Linux players produced identical boot screenshots using SDL’s dummy display. The Pi cross-build passed the packaging checks. The Windows player also passed [the shipped Chopper 2 v0.2.2 compatibility check](RELEASE_REVIEW.md#v8-migration-and-shipped-wasm32-cartridges).

## Chopper 2 on the 2 GB Pi 5

December 31, 2026. The [fullscreen comparison](RELEASE_REVIEW.md#sustained-fullscreen-comparison-on-a-2-gb-pi-5) used the original Chopper 2 v0.2.2 cartridge (SHA-256 `6ff3ab693c05396249c8eb093ed618cfe10acb0e1692864dc254336c1a6ae1d7`). Four ranks ran on Debian 13, kernel 6.18.65+rpt-rpi-2712, Wayland, V3D 7.1 and Mesa 26.2.8 at 1920×1080 and 59.96 Hz with triple buffering. The governor was `ondemand`. Each 900-second run used a fresh profile. The V8 build was `ef68561`, before the audio fix and the Three.js and Rapier merge.

| Run | First picture, ms | Presented FPS | p95 / p99 interval, ms | Host input misses | Game input gaps | Missed PCM frames | Empty game queues |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 · v0.2.1 | 4,095 | 59.28 | 19.34 / 22.36 | 163 | 160 | 576 | 1 |
| 2 · V8 | 5,888 | 59.81 | 17.06 / 20.16 | 36 | 10 | 0 | 5 |
| 3 · v0.2.1 | 4,162 | 59.79 | 18.91 / 21.27 | 102 | 99 | 256 | 2 |
| 4 · V8 | 5,949 | 59.79 | 17.50 / 20.28 | 42 | 4 | 0 | 14 |

Frame statistics start two seconds after the first picture. Host input and queue counters cover the entire run. Game counters use differences over 177 complete 600-sample windows after two warm-up windows per run. A missed PCM frame comes from the game's own ring buffer. An empty queue means SDL had no game data queued at a refill. The boot chime uses a separate queue.

Across both runs per player, controls averaged 119.86 Hz on v0.2.1 and 119.99 Hz on V8. World updates averaged 59.93 and 60.00 Hz. Presentation averaged 59.54 and 59.80 FPS. V8 took about 1.8 seconds longer to show the first picture. Nine of V8's 14 game input gaps occurred after minute ten, including seven in one window. The 180-second smoke test cannot establish sustained performance.

During the first baseline run, 87 input gaps and 448 missed PCM frames fell in windows 5–9 as worker swap grew from zero to about 150 MiB. Losses recurred in the second baseline run with only 19 MiB peak worker swap. Both V8 workers stayed out of swap. Peak worker RSS ranged from 887 to 953 MiB for v0.2.1 and 967 to 972 MiB for V8. No throttling flags were sampled. The timing suggests memory pressure contributed to the first burst. It does not explain every loss.

Two separate 60-second diagnostic starts logged six and five empty refills. All occurred before the first detectable game signal at 4.16 and 4.21 seconds. The game sent silence during loading. In `d94886c` the player waits to prime the game queue until a full batch contains at least one nonzero sample. It keeps the whole batch and all subsequent silence. Reports distinguish initial silent frames, first game audio and the first later underrun.

One full 15-minute run of `d94886c` averaged 59.88 FPS, with one game input gap, zero missed PCM frames and 20 host input misses. It skipped 190,080 leading silent frames. Game audio started 4,154 ms after readiness and the queue ran dry once at 4,491 ms, just before the first picture. Interrupted runs are excluded. This single run does not establish audio parity. The integrated player still needs the [Pi checks](RELEASE_REVIEW.md#sustained-fullscreen-comparison-on-a-2-gb-pi-5), including a listening check.

## Turbo memory

The packed Windows player at `e2b8e55` ran these headless checks with two Turbo ranks. All ranks share [one cartridge budget](sdk/README.md#turbo-cartridges) of 80% of physical RAM. Each rank has its own address space. The wasm64 ceiling is 16 GiB per linear memory. That build used a 256 MiB V8 heap limit per JavaScript rank. The [current limit](sdk/js/README.md#memory) is 1 GiB. Binary buffers have separate backing storage and still consume memory.

| Test per rank | Result |
| --- | --- |
| Native wasm64 with 4 GiB + 64 KiB of linear memory | Both ranks wrote their own value at offset `0x100000100`, synchronized and read it back. |
| JavaScript with a declared wasm64 helper of the same size | Both ranks checked bytes below and above 4 GiB and at the last byte through a `Uint8Array`. |
| JavaScript with a standalone `ArrayBuffer` or `SharedArrayBuffer` | A single 4 GiB + 64 KiB allocation failed. Keeping five 1 GiB buffers also hit the V8 heap limit. |

The address checks touched a few locations. They do not measure sustained use of 4 GiB of physical RAM per rank. The native probe used a previously built `libzeus64.a` because the merged SDK’s `ZeusThreeProperties` size check blocked a clean wasm64 build.

For an object allocation check, each rank created two containers of 200,000 [`zeus:pixi` sprites](runtime/src/engine/js/pixi.js) with individual labels and transforms. Both ranks kept all 400,000 sprites live through three transform updates. In a separate run, each rank loaded one 400,000-sprite container and the game hit the V8 heap limit while loading another. The sprites used `Texture.EMPTY`. The test covered allocation and updates only. A game also needs space for its assets and other state, especially while loading a new scene.

### JavaScript heap limits

A separate Windows `checks` build varied the V8 maximum while keeping the initial setting at zero. A minimal Turbo cartridge with two ranks reported **1.25 MiB of physical V8 heap per rank** at the first JavaScript checkpoint with each maximum. That measurement excludes the rest of the player. The player now uses the 1 GiB maximum for JavaScript game entries and Turbo ranks. Workers and AudioWorklets retain their 256 MiB limit.

In the same test build, both ranks retained one scene while loading a second, then updated all sprites three times. Each cell describes one run with empty textures and no rendering.

| Sprites per rank across both scenes | 256 MiB | 512 MiB | 1 GiB |
| --- | --- | --- | --- |
| 400,000 + 400,000 | Hit heap limit | Passed | Passed |
| 600,000 + 600,000 | Hit heap limit | Hit heap limit | Passed |

The two-rank worker’s peak working set for 800,000 sprites per rank was 1,102 MiB with the 512 MiB limit and 1,201 MiB with the 1 GiB limit. A higher ceiling allows V8 to grow further under load. These Windows results do not predict frame rates or memory use on the Pi.

The updated packed Windows and Linux players completed both two-rank sprite tests, including 1.2 million live sprites per rank. The [array test](tests/js/heap.js) held 640 MiB of elements in an ordinary JavaScript game and then in each of two simultaneous Turbo ranks on both platforms. Run `python tools/check-js.py --large-heap` to include it in the JavaScript checks. Each player stopped a separate test that tried to keep 1,280 MiB live on a single heap. Both players also passed the two high-address Wasm checks above. The Linux runs used WSL and software Vulkan.

## JavaScript and Wasm on V8

The timing runs below predate the updated boot badge and the integration of Apple silicon and threers. The earlier packed players had these sizes.

| Platform | Before packing, bytes | Packed, bytes |
| --- | ---: | ---: |
| Windows x86-64-v3 | 62,498,816 | 21,178,880 |
| Linux x86-64-v3 | 66,387,040 | 21,375,880 |
| Pi 5 AArch64 | 63,126,368 | 19,929,956 |

The earlier Windows and Linux players ran the JS checks. The earlier Pi 5 build ran the JS starter, SPIR-V, media, Workers, AudioWorklets, declared helpers, four-rank Turbo and native wasm64 cartridges on a 2 GB Pi 5.

December 31, 2026. Each pair below shows **C or C++ compiled to wasm32 / JavaScript**. The examples use the same assets and predeclared shaders. Both cartridges use the packed player on that platform. Each observation covers one six-second run per game. Use these short runs to identify issues for investigation. They do not establish a stable speed ratio or cover every SDK call.

### Real-time presentation

The player excludes two seconds after the first picture from FPS and frame interval measurements. Both hosts ran the windowed player with normal display and audio settings. Windows used an RTX 5080 with 1280×720 window output. The 2 GB Pi 5 used V3D with 576×324 window output. Compare each pair on the same host. Hardware Linux x64 is still outstanding.

| Host | Example | FPS | p95 interval, ms | Audio underruns | Missed input ticks |
| --- | --- | ---: | ---: | ---: | ---: |
| Windows | spin | 60.01 / 60.02 | 17.14 / 17.26 | 0 / 0 | 0 / 0 |
| Windows | sprites | 60.01 / 60.20 | 17.19 / 17.38 | 0 / 0 | 0 / 0 |
| Windows | video | 60.08 / 60.16 | 17.43 / 17.54 | 0 / 0 | 0 / 0 |
| Windows | stress | 60.07 / 60.05 | 17.78 / 18.03 | 0 / 0 | 0 / 0 |
| Pi 5 | spin | 59.99 / 59.98 | 16.74 / 16.80 | 0 / 0 | 0 / 1 |
| Pi 5 | sprites | 59.98 / 59.99 | 16.74 / 16.82 | 0 / 0 | 0 / 0 |
| Pi 5 | video | 59.99 / 59.75 | 17.07 / 16.94 | 0 / 0 | 0 / 2 |
| Pi 5 | stress | 60.00 / 58.27 | 18.14 / 20.80 | 0 / 0 | 0 / 1 |

Stress uses 250 cubes, four compute workers and an audio worklet. The JavaScript version pipelines its worker jobs. Both sides were measured again after this change. In an earlier six-second Pi run, JavaScript Stress missed three input ticks and ran at 58.51 FPS. The table gives the subsequent release check using the same 28 cartridges on both hardware platforms. Check controls and sound on the physical systems before release.

### Headless runs

Each cell gives the player’s **p95 frame time in microseconds** for graphics, or the **audio peak** for the audio-only rows. Headless playback measures work without the desktop display. Flight used two ranks. WSL used llvmpipe with `--software-gpu`. The other two systems used hardware Vulkan.

| Example | Windows | Pi 5 | WSL |
| --- | ---: | ---: | ---: |
| spin | 2122 / 2320 | 4426 / 4473 | 5897 / 6141 |
| texture | 2245 / 2363 | 5020 / 5770 | 20484 / 20408 |
| pixi | 1324 / 1544 | 4940 / 5269 | 11278 / 11631 |
| sprites | 2659 / 3375 | 4943 / 8380 | 48490 / 50695 |
| video | 2239 / 2346 | 4642 / 5802 | 6597 / 6768 |
| flight | 623 / 855 | 1166 / 1440 | 974 / 1069 |
| stress | 3003 / 4491 | 9855 / 13858 | 66112 / 68629 |
| tone (peak) | 0.3000 / 0.3000 | 0.3000 / 0.3000 | 0.3000 / 0.3000 |
| orbit (peak) | 0.5997 / 0.6324 | 0.6008 / 0.6263 | 0.6007 / 0.5617 |

The ten JavaScript checks and nine example pairs used the same 28 cartridges on all three systems. Every test completed. The KTX2 texture example gave identical final image hashes within each pair. After correcting the JavaScript Flight dial’s bank mark rounding, the stationary dial and a scripted turn matched the C image hashes across all three systems at one rank and 31 fixed steps.

The [release review](RELEASE_REVIEW.md#javascript-parity) gives the procedure for collecting fresh hardware results and verifying the original Chopper 2 cartridge.

## Historical results

The following historical measurements cover prior versions. For the retired compiler, its benchmarks and the commands that use it, see [the source before migration](https://github.com/fechols/zeus2/tree/c3cb54d/zap).

## Chopper 2 on Apple M1

### Signed App Sandbox build

December 31, 2026. Local Apple Development release build on top of `77b70e8` on an M1 with 8 GiB RAM, macOS 27.0 and MoltenVK 1.4.2. The signed CLI launched five fresh playback processes in an unlocked desktop session. The runs used a new Zeus profile and existing system caches. The timer measures the first picture submitted by the player. It excludes process startup and window creation.

| Stage | Median |
| --- | ---: |
| Snapshot and verification | 328 ms |
| WASM compilation | 55.6 ms |
| Device setup | 26.3 ms |
| Shader module creation | 11.7 ms |
| Pipeline creation | 16.2 ms |
| Game setup after worker ready | 2,152 ms |
| First picture | **2,290 ms** |
| Including snapshot and verification | **2,646 ms** |

First pictures took 2,409, 2,318, 2,169, 2,172 and 2,290 ms. Each run shared every submitted image. Each row is an independent median. Pipeline time fell from 1,723 ms with the previous discovery policy to 16.2 ms with the warm service identity. In an earlier series with the checks build, three fresh headless processes took 1,736, 15.8 and 15.8 ms to prepare pipelines. These results are consistent with cache reuse. No OS cache was inspected or cleared. To repeat the windowed series after staging Chopper 2, use `sh tools/macos.sh startup`.

#### Fullscreen results on a 3440 × 1440 desktop at 60 Hz

Chopper 2 `c12b574` passed all five automated groups and both 82-second flights on the unlocked M1. Each flight used seven CPU ranks, a fresh profile and CoreAudio. Zeus kept the desktop at 3440 × 1440 in both runs.

| Flight | Scene | Cartridge picture | Fullscreen drawable | First picture | Rendered / presented FPS | p99 interval | Shared / submitted |
| --- | --- | --- | --- | ---: | ---: | ---: | ---: |
| Strict 1080p | 1280 × 720 | 1920 × 1080 | 1920 × 1080 | 2.280 s | 59.97 / 59.97 | 17.01 ms | 4,795 / 4,795 |
| Automatic ultrawide | 1720 × 720 | 2580 × 1080 | 3440 × 1440 | 2.368 s | 59.97 / 59.97 | 17.03 ms | 4,789 / 4,789 |

Both runs sampled 9,845 input ticks with **zero host misses, input gaps, missed PCM frames or audio underruns**. Each measured minute had 7,200 solves at 120 Hz, a 60 Hz world and a lowest five-second render rate of 59.80 FPS. The player estimated two repeated refreshes in each run. There were no undeclared pipelines. All submitted pictures used IOSurface.

`sh tools/macos.sh benchmark` uses the unmodified `check.py measure --fps 60` test. AppKit centered the 1920 × 1080 drawable. The separate ultrawide run used `--fullscreen --seconds 82` and `check.py measure --fps 60 --desktop` with independent checks for fullscreen at 59–61 Hz, a 1720 × 720 scene, a 2580 × 1080 picture, a full 3440 × 1440 viewport, shared images and CoreAudio.

Zeus's own screenshots confirmed that Automatic filled the screen and `--display-size 1920x1080` drew a centered 2560 × 1440 picture with 440 black pixels on each side. A fixed 32:9 Spin cartridge in a 1280 × 720 window produced 180 black rows above and below the picture. All pixels in those bars were black.

The first locked-screen attempt stayed at 1280 × 720 and failed. An unlocked run before moving playtime checkpoints off the input thread recorded two missed ticks and one underrun. A diagnostic build traced two missed ticks to synchronous 10.4 ms and 16.1 ms checkpoints. The release writes snapshots on a background thread, joins the writer before explicit saves and flushes the final playtime on exit.

### Earlier custom sandbox measurements

December 31, 2026. Local arm64 release build from the macOS changes on top of `c3cb54d`, macOS 27.0, 8 GiB RAM, MoltenVK 1.4.2 and CoreAudio. Chopper 2 at `c12b574` ran with seven CPU ranks and its default adaptive detail. The scene rendered at 1280×720, with FXAA and the HUD composited for 1920×1080 output.

### Startup

Letting Metal locate the cache directory cut median time to the first picture by **9.370 s (68.7%)**. That earlier worker policy kept cache contents inaccessible. Each series started with a fresh Zeus profile and reused it across separate windowed player processes. The macOS caches were left in place.

| Median elapsed time | Original policy, 3 runs | Directory discovery, 5 runs |
| --- | ---: | ---: |
| Cartridge snapshot and verification | 0.299 s | 0.292 s |
| Wasm compilation | 0.053 s | 0.053 s |
| GPU device setup | 1.506 s | 0.517 s |
| SPIR-V module setup | 0.012 s | 0.012 s |
| Pipeline creation | 10.113 s | 1.723 s |
| Game setup after worker ready | 1.951 s | 1.985 s |
| First picture (`startup_ms`) | **13.645 s** | **4.275 s** |
| First picture including snapshot and verification | 13.947 s | 4.571 s |

The new `startup_ms` results in order were 4,563, 4,358, 4,272, 4,239 and 4,275 ms. The timer starts after the cartridge opens. The final row adds the launcher's recorded copy and verification stages to each run before taking the median. It excludes player process startup and window creation. Each row is an independent median.

To reproduce, run `target/release/zeus2 path/to/chopper2.zcart --seconds 3.4 --data path/to/test-profile --report path/to/run.json` five times with a new report name each time. Compare `startup_ms`, `ready_ms` and the microsecond counters under `startup`. All five runs had zero undeclared pipelines.

### Fullscreen flight at 60 Hz

Both policies passed two consecutive 82-second flights on the unlocked Mac. The game rendered at 1280×720 and the player presented at 1920×1080 at 60 Hz. With directory discovery, all 9,610 submitted frames used IOSurface. Neither run created any undeclared pipelines during play.

| Policy and run | First picture | Rendered FPS | Presented FPS | Lowest 5 s render FPS | p99 present interval | Shared / submitted | Input misses | Audio underruns |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Original 1 | 13.653 s | 59.98 | 59.97 | 59.80 | 16.85 ms | 4,799 / 4,799 | 0 | 0 |
| Original 2 | 13.615 s | 60.00 | 59.99 | 60.00 | 16.90 ms | 4,807 / 4,807 | 0 | 0 |
| Discovery 1 | 4.684 s | 60.00 | 59.99 | 60.00 | 16.87 ms | 4,804 / 4,804 | 0 | 0 |
| Discovery 2 | 4.219 s | 60.00 | 59.96 | 60.00 | 16.87 ms | 4,806 / 4,806 | 0 | 0 |

The game's unmodified `zeus2/check.py measure` with `--fps 60` measures rendering and simulation for one minute after ten seconds of warmup. Each minute recorded 7,200 flight solves at 120 Hz, a 60 Hz world, zero input gaps and zero missed PCM frames. The player counted 9,845 input ticks per run, including warmup. Its presentation rate counts fresh frames after its own two-second warmup. It estimated two and one repeated refreshes with the original policy, then one and three with discovery.

Two earlier attempts with directory discovery failed while the Mac was locked. macOS refused the fullscreen mode switch and the player reported 1280×720 output. The first attempt had one missed input tick and no audio underruns. The retry overlapped display wake and had 27 missed ticks and two underruns. Neither qualified for the 1080p output comparison. The test script now holds a temporary display wake assertion during the suite.

To reproduce with a sibling Chopper 2 checkout, follow the [macOS build instructions](README.md#apple-silicon-macos) and run `sh tools/macos.sh chopper`, then `sh tools/macos.sh benchmark`. Each run gets a fresh data directory, JSON report and game log.

## Speed of the code Zap generates

December 27, 2026. Working tree on top of `8bf3904`, compared with that commit. Ten CPU-bound kernels in [zap/bench/kernels](https://github.com/fechols/zeus2/blob/c3cb54d/zap/bench/kernels/src/lib.rs) are built once for wasm32 with `+simd128` and once for the host, and [the runner](https://github.com/fechols/zeus2/blob/c3cb54d/zap/examples/bench.rs) times both and requires equal checksums. Each figure is the best of five calls in one process. The host build on x86-64 uses `x86-64-v2`, so both sides have 128-bit SIMD.

```sh
cargo run -p zap --release --example bench
```

**Chopper 2's physics step takes half the time on the Pi 5 and on Windows, and the kernels' geometric mean went from 3.6 to 2.1 times the host compiler's time on the Pi and from 3.8 to 2.1 on Windows.** Compile speed did not change and the native code is 13% smaller on x64 and 30% smaller on AArch64. Zap is still a single-pass compiler that takes one function at a time.

- **Results stay in registers.** An integer or float result waits in a scratch register for the instruction that uses it, and is written to its frame slot only at a call or a block boundary. Before, every result was written to its slot and most were read back. The registers are r9 to r11 and the unused ones of XMM2 to XMM5 on x64, and x3 to x7, x14, x15 and v24 to v31 on AArch64. A result that the next instruction assigns to a register local is computed in that register.
- **Float locals on AArch64.** Up to eight float locals that a function with a loop uses more than once live in d8 to d15, which a call preserves. Before, float locals had registers only in functions of 1 KiB or less.
- **Stores on AArch64.** A store of more than one byte relies on the guard pages as loads do, after reading its last byte so that nothing is written if any of it is out of bounds. Before, each took an explicit bounds check of ten instructions.
- **Width of slot reads.** A scalar was written to its frame slot with an 8-byte store and read back with a 16-byte load by float operations, slot copies and `global.get`/`global.set`. A load wider than the store before it cannot be forwarded and waits for the store to retire. Scalars are now read and copied as 8 bytes, and only `v128` as 16.
- **Operands in place.** x64 arithmetic and comparisons take a register, a slot or a constant as their second operand directly. Float loads and stores go between memory and a float register without passing through an integer register.
- **Smaller fixes.** A compare fuses with the `br_if` after it when other values are still waiting. Up to 16 locals are zeroed inline at function entry. An AArch64 forward conditional branch within 1 MiB is one instruction.

### Chopper 2

Chopper 2 at `597a615`, built against the current SDK. The physics cartridge times its own Rapier steps and exits; the figures are its three reported means in microseconds, and each row is the range over three runs. Both players were built from the same tree but for `zap/`.

| Machine | Rapier scene | Before µs | After µs |
| --- | --- | ---: | ---: |
| Pi 5 | first | 57 to 58 | 29 to 33 |
| Pi 5 | second | 55 to 57 | 28 |
| Pi 5 | third, 600 samples | 117 to 118 | 62 |
| Windows x64 | first | 27 to 28 | 14 |
| Windows x64 | second | 26 | 14 |
| Windows x64 | third, 600 samples | 66 to 69 | 30 to 33 |

- **Whole game, Windows.** 600 fixed-step frames of the full cartridge headless: median frame time went from 11.4 to 11.6 ms to 7.8 to 9.5 ms, and a flight solve from 302 to 197 µs. The whole game was not timed on the Pi.
- **World generation.** "Ready" took 2.2 to 2.6 s on both machines before and after, so it is not limited by the generated code.
- **Same results.** The integration cartridge (`--ranks 1`, 61 fixed-step frames, scripted input) printed identical aircraft samples and rendered an identical final image before and after, on each machine. The physics cartridge's own checks passed on both. The full cartridge's final image differs from run to run with either player, so it was not compared.

### Pi 5 kernels

Physical 2 GB Raspberry Pi 5, idle, no throttling. The runner and the native kernels were built on the Pi with `-Ctarget-cpu=cortex-a76`. Repeat runs agreed within 1% for every kernel but `sieve` and `sort`, which varied by up to 3%.

| Kernel | What it stresses | Before ms | After ms | Change | After ÷ native |
| --- | --- | ---: | ---: | ---: | ---: |
| mix | integer values held across a loop | 195.3 | 64.6 | −67% | 1.23 |
| sieve | byte loads and stores | 621.0 | 496.3 | −20% | 1.85 |
| sort | branches, word loads and stores | 245.3 | 108.7 | −56% | 1.28 |
| hash | hashing and scattered probes | 359.5 | 192.2 | −47% | 2.75 |
| crc | table lookup per byte | 213.0 | 113.3 | −47% | 1.58 |
| matmul | f64 arrays, SIMD | 283.2 | 244.5 | −14% | 1.47 |
| nbody | f32, many live values | 878.7 | 510.2 | −42% | 4.52 |
| saxpy | f32 arrays | 552.1 | 340.0 | −38% | 2.93 |
| interp | one `switch` per bytecode | 718.7 | 428.2 | −40% | 3.40 |
| calls | direct, recursive and indirect calls | 190.1 | 164.8 | −13% | 2.35 |
| Geometric mean of the ratios | | 3.61 | 2.14 | | |

### Windows x64 kernels

Ryzen 9 5900XT. Timings on this machine vary by about 10% from one process to the next even with the measuring thread pinned, so each figure is the best of three processes.

| Kernel | Before ms | After ms | Change | After ÷ native |
| --- | ---: | ---: | ---: | ---: |
| mix | 60.2 | 44.0 | −27% | 1.34 |
| sieve | 193.4 | 160.6 | −17% | 1.81 |
| sort | 74.2 | 47.3 | −36% | 1.09 |
| hash | 106.9 | 83.8 | −22% | 1.99 |
| crc | 55.5 | 52.0 | −6% | 1.27 |
| matmul | 659.9 | 146.5 | −78% | 1.81 |
| nbody | 1232.3 | 278.5 | −77% | 5.15 |
| saxpy | 648.9 | 137.3 | −79% | 3.85 |
| interp | 250.3 | 212.5 | −15% | 3.14 |
| calls | 84.9 | 75.7 | −11% | 1.83 |
| Geometric mean of the ratios | 3.78 | 2.06 | | |

### Compile speed, code size and Stress

Chopper 2's `main.wasm` (9,612 functions, 6,928,899 bytes of function bodies) compiled in 30.5 to 34.4 ms on 16 workers both before and after, 202 to 227 MB/s. Its x64 code went from 26,058,031 to 22,608,644 bytes and its AArch64 code from 27,960,052 to 19,576,220.

Stress ran 240 fixed-step frames headless on Windows with the `checks` profile. The final image hash was identical before and after. Median frame time was 2.1 ms both times: this cartridge is not limited by guest code on this machine.

### Second round: floats, jump tables and the memory base

Later on December 27, 2026, on top of the changes above. "Before" in this part is the state after the first round unless a row says otherwise. Two float kernels in the shape of game code were added first: `vec` (a quaternion turn of 256 points with clamps, an absolute value and a square root) and `aabb` (box overlap tests that branch on float compares).

**Chopper 2's physics step lost another 10% on the Pi 5 and 20% on Windows, and the kernels' geometric mean went from 2.1 to 1.7 times the host compiler's time on both machines.** On Windows the float kernels gained most: `nbody` takes a quarter of the time, `vec` a third and `saxpy` half. Compiling Chopper 2 takes 7% longer for x64 and 15% longer for AArch64 on the PC than at the last commit, and 2 to 5% longer on the Pi itself.

- **Memory base in a register.** rsi on x64 and x8 on AArch64 hold the memory's address, which never changes. Before, every access loaded it from the instance. Windows saves rsi in the prologue and the unwind records describe that; Linux and AArch64 reload it after each call. An access with no offset uses the index in the instruction's own address.
- **Float locals on x64.** On Windows up to ten float and `v128` locals live in XMM6 to XMM15, which a call preserves, saved in the prologue and described in the unwind records. That leaves XMM2 to XMM5 to waiting results. Before, float locals had registers only in functions of 1 KiB or less.
- **Vector and left-over float locals elsewhere.** On AArch64 and Linux x64 the registers that a call does not preserve go to locals whose uses outnumber twice the function's calls, each counted eight times over per enclosing loop. One more pass over the function counts them. This replaces the 1 KiB limit.
- **Float compares.** A float compare fuses with the `br_if` after it, as integer compares do, also through an `i32.eqz`. With a `select` after it, the result goes straight to its register.
- **Float lanes and constants.** `f32x4` and `f64x2` `extract_lane`, `replace_lane` and `splat`, and `v128.load32_zero` and `load64_zero`, stay in vector registers. `abs`, `neg` and `copysign` do on x64. A float zero is one instruction, as are the constants AArch64's `fmov` can encode. A float `select` on an integer condition is one `fcsel` on AArch64.
- **`br_table`.** Four or more targets jump through a table of 32-bit offsets, after a clamp to the default entry with no branch. Fewer keep the compare chain.
- **A local set while its old value waits.** Only that value is copied to a scratch register. Before, every waiting value was written to the frame.

#### Chopper 2, second round

Same cartridge and method as above, three runs each, players interleaved.

| Machine | Rapier scene | Last commit µs | First round µs | Now µs |
| --- | --- | ---: | ---: | ---: |
| Pi 5 | first | 56 to 59 | 31 to 37 | 29 |
| Pi 5 | second | 56 | 27 to 29 | 27 to 28 |
| Pi 5 | third, 600 samples | 117 to 118 | 62 | 55 to 56 |
| Windows x64 | first | 25 | 13 | 11 |
| Windows x64 | second | 25 to 26 | 13 to 14 | 10 to 11 |
| Windows x64 | third, 600 samples | 64 to 66 | 30 to 31 | 25 |

- **Same results.** The physics cartridge's own checks passed on both machines. The integration cartridge printed identical aircraft samples on both machines against the last commit's player. Its final image was identical on Windows. On the Pi it was identical in 4 of 7 runs of the new player and in 3 of 4 runs of the first round's player, which produced one of the same differing images; the last commit's player gave the same image in all 5. The differing runs were the fastest ones, so the final image there depends on timing as well as on the code.
- **Stress.** 240 fixed-step frames on Windows: identical final image, median frame 2.2 ms before and 2.0 ms now.
- **Not timed:** the whole game, on either machine.

#### Kernels, second round

Pi 5 as above, two runs within 1%. The Pi had no `vec` or `aabb` figure before this round.

| Kernel | Before ms | Now ms | Change | Now ÷ native |
| --- | ---: | ---: | ---: | ---: |
| mix | 64.6 | 64.7 | 0% | 1.32 |
| sieve | 496.3 | 458.6 | −8% | 1.75 |
| sort | 108.7 | 93.5 | −14% | 1.20 |
| hash | 192.2 | 153.1 | −20% | 2.16 |
| crc | 113.3 | 92.3 | −19% | 1.29 |
| matmul | 244.5 | 199.2 | −19% | 1.22 |
| nbody | 510.2 | 296.4 | −42% | 2.78 |
| saxpy | 340.0 | 238.7 | −30% | 2.08 |
| vec | | 731.6 | | 1.54 |
| aabb | | 432.0 | | 1.74 |
| interp | 428.2 | 215.3 | −50% | 1.48 |
| calls | 164.8 | 166.6 | +1% | 2.36 |
| Geometric mean of the ratios | 2.14 | 1.68 | | |

Windows x64 as above, best of three processes. "Before" was measured at the start of this round with all twelve kernels.

| Kernel | Before ms | Now ms | Change | Now ÷ native |
| --- | ---: | ---: | ---: | ---: |
| mix | 44.3 | 37.4 | −16% | 1.23 |
| sieve | 173.2 | 126.5 | −27% | 1.85 |
| sort | 47.4 | 43.6 | −8% | 1.03 |
| hash | 83.7 | 65.8 | −21% | 1.58 |
| crc | 51.5 | 45.8 | −11% | 1.15 |
| matmul | 147.0 | 123.4 | −16% | 1.53 |
| nbody | 284.9 | 73.7 | −74% | 1.37 |
| saxpy | 143.3 | 73.7 | −49% | 1.89 |
| vec | 1169.5 | 377.1 | −68% | 2.47 |
| aabb | 218.8 | 133.5 | −39% | 1.51 |
| interp | 222.9 | 282.0 | +27% | 4.06 |
| calls | 77.5 | 77.9 | +1% | 1.89 |
| Geometric mean of the ratios | 2.18 | 1.67 | | |

- **`interp` on Windows is a layout effect.** Its loop is one indirect jump per bytecode, and the same instructions with a few bytes of padding before them ran in 245 to 342 ms. The jump table took it from 428 to 215 ms on the Pi.
- **The counting pass** for the registers a call does not preserve took `nbody` from 350 to 297 ms and `vec` from 820 to 732 ms on the Pi. It made no difference to Chopper 2's physics step there.

#### Compile speed and code size, second round

Chopper 2's physics `main.wasm` (9,434 functions, 6,782,157 bytes of function bodies), 16 workers on the PC, eight runs each interleaved with the last commit's compiler.

| Target | Last commit | Now | Code at last commit | Code now |
| --- | ---: | ---: | ---: | ---: |
| AArch64 | 31.4 to 34.8 ms | 34.8 to 39.3 ms | 27,656,800 bytes | 17,533,144 bytes |
| Windows x64 | 33.2 to 34.7 ms | 35.1 to 38.2 ms | | 18,575,223 bytes |
| Linux x64 | | 37.5 to 39.3 ms | | 20,409,601 bytes |

- **The counting pass** is about 5% of the AArch64 time on the PC (34.6 ms median without it, 36.5 with).
- **On the Pi 5** the player reported 127 ms to compile the cartridge at the last commit and 129 to 133 ms now, over four runs.

#### Tried and dropped

- **A constant pool for x64 float constants** (one load in place of a move through an integer register): no change in any kernel.
- **Float `select` on an integer condition in vector registers on x64:** `vec` went from 370 to 390 ms. The integer form with `cmov` stays.

### Third round: locals in registers everywhere, stores, selects and calls

Later on December 27, 2026, on top of `c94b2c6`, and compared with that commit. A profile of Chopper 2's physics cartridge on the Pi 5 (`perf`, 3 kHz, 4,911 samples in generated code outside two small functions that its worker threads wait in) ordered the work. Its largest shares were building constants (13%), frame slot loads and stores (22% together), integer operations (13%), the call sequence with prologue and epilogue (12%), address arithmetic (7%), branches (6%), store checks (4%) and the `nop` after forward branches (3.5%). Float and vector operations were 4%, and divides 0.1%.

**Chopper 2's physics step lost another 13 to 20% on the Pi 5 and 10 to 20% on Windows. Compile speed did not change, and Chopper 2's native code is 20% smaller on AArch64 and 4% smaller on x64.** The kernels' geometric mean went from 1.68 to 1.56 times the host compiler's time on the Pi and from 1.73 to 1.56 on Windows.

- **Register locals in functions without a loop.** A local used four times or more gets a register there too. Before, only functions with a loop had any. This made the code smaller (6% on AArch64) with no measurable change in speed by itself.
- **One address for several accesses on AArch64.** The address that an integer local in a register points to is kept in x17 for the accesses that follow in the same straight run. A store whose bytes an access before it already reached leaves out the read of its last byte, and an offset up to 4 KiB that is a multiple of the access's width goes into the access. A store through a local was three instructions and is one or two.
- **Calls.** An integer `global.get` or `global.set` (the stack pointer of every Rust function that has a frame) no longer passes through a frame slot. A function's result is written once, where its caller reads it. A successful return skips the test of its own status. The memory's address is not loaded again after a call of compiled code. The last value written before a call goes straight from its register.
- **Compare and `select`.** An integer comparison that only decides a `select` leaves its flags to it: one `csel` or `cmov` where there were a `cset`, a compare and a select. On x64 a float `select(a, b, a < b)` is one `minss` or `maxss`, which gives the same result for NaNs and zeros of either sign, and other float compare and `select` pairs use one `blendvps` with SSE4.1.
- **Constants on AArch64** take the fewest moves (`movz` with a shift or `movn` first). `0x10000` and `-16` were two instructions each.
- **Forward conditional branches on AArch64** are one instruction with no `nop` after it. A function with a branch of more than 1 MiB is compiled a second time with the long form.
- **Vector results on AArch64** are computed in the register of the local they are assigned to. `nbody`'s inner loop went from 31 to 28 instructions.
- **A float written to a frame local with `local.tee` on x64** stays in a register for its next use.

#### Chopper 2, third round

Mean of Chopper 2's own `Rapier3D` step timing in microseconds for its three scenes, players built from each tree, interleaved in one session.

| Machine | Runs | Last commit | Now |
| --- | --- | --- | --- |
| Pi 5 | first three | 29 to 54 / 25 to 27 / 55 to 56 | 23 to 25 / 21 to 23 / 48 to 49 |
| Pi 5 | three more, final tree | 29 to 33 / 29 to 32 / 55 to 57 | 22 to 24 / 21 to 28 / 48 to 61 |
| Windows | three, PC idle | 12 to 13 / 13 to 14 / 29 to 30 | 9 to 11 / 10 to 11 / 23 to 26 |
| Windows | seven, PC in use | 11 to 15 / 12 to 19 / 27 to 32 | 10 to 17 / 9 to 11 / 24 to 25 |

- **Outliers:** one Pi run of the new player gave 28 and 61 for the second and third scene, and two Windows runs gave 22 and 51, and 33. The Windows runs of the idle PC were of the tree before the `local.tee` change, which did not change these figures.
- **Same results:** the physics cartridge's own checks pass on both machines. The integration cartridge prints the same aircraft samples and renders the same final image as the last commit's player on Windows (`82b0642a…`) and on the Pi (`8547cc4f…`, three runs), and Stress renders the same final image on Windows (`7b985d09…`).
- **Compile time** as the player reports it: 128 to 136 ms before and 128 to 136 ms now on the Pi, 54 to 60 ms before and 55 to 59 ms now on Windows.

#### Kernels, third round

Milliseconds for one call, the two compilers run in turn in one session on Windows, and the ratio to the host compiler's time now.

| Kernel | Pi 5 before | Pi 5 now | Change | Ratio | Windows before | Windows now | Change | Ratio |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| mix | 64.7 | 63.2 | −2% | 1.30 | 38.0 | 37.9 | 0% | 1.21 |
| sieve | 458.6 | 458.3 | 0% | 1.75 | 129.9 | 134.5 | +4% | 1.90 |
| sort | 93.5 | 87.3 | −7% | 1.12 | 44.5 | 36.5 | −18% | 0.85 |
| hash | 153.1 | 153.5 | 0% | 2.16 | 67.2 | 67.5 | 0% | 1.59 |
| crc | 92.3 | 92.3 | 0% | 1.29 | 47.0 | 47.0 | 0% | 1.15 |
| matmul | 199.2 | 199.0 | 0% | 1.21 | 127.8 | 126.0 | −1% | 1.53 |
| nbody | 296.4 | 243.9 | −18% | 2.29 | 76.9 | 75.3 | −2% | 1.37 |
| saxpy | 238.7 | 234.0 | −2% | 2.04 | 75.1 | 75.1 | 0% | 1.89 |
| vec | 731.6 | 693.3 | −5% | 1.46 | 383.4 | 257.6 | −33% | 1.66 |
| aabb | 432.0 | 342.8 | −21% | 1.38 | 135.9 | 143.3 | +5% | 1.59 |
| interp | 215.3 | 199.9 | −7% | 1.37 | 288.2 | 244.2 | −15% | 3.43 |
| calls | 166.6 | 135.0 | −19% | 1.91 | 79.1 | 71.1 | −10% | 1.68 |
| Geometric mean of the ratios | 1.68 | 1.56 | | | 1.73 | 1.56 | | |

- **The Pi's "before" column** is the last commit's figure from the second round's session; it was not measured again in this one.
- **`sieve` and `aabb` on Windows** have the same instructions in their loops before and now, at other addresses: these two changes, and `interp`'s, are effects of where the loop lands.
- **The `nop` after branches, the store checks and the kept address** changed no kernel on the Pi by more than the noise. They show in Chopper 2's step and in its code size.

#### Compile speed and code size, third round

Chopper 2's physics `main.wasm`, 16 workers on the PC, six runs each.

| Target | Last commit | Now | Code at last commit | Code now |
| --- | ---: | ---: | ---: | ---: |
| AArch64 | 38.1 to 39.9 ms | 38.1 to 39.4 ms | 17,533,144 bytes | 13,971,768 bytes |
| Windows x64 | 38.2 to 41.6 ms | 39.1 to 40.2 ms | 18,575,223 bytes | 17,740,393 bytes |
| Linux x64 | 40.8 to 42.1 ms | 39.9 to 44.0 ms | 20,409,601 bytes | 19,625,578 bytes |

#### Looked at and left

- **Divide by a constant.** x64 already multiplied by a reciprocal. On AArch64 the reciprocal needs up to four instructions for its constant before the multiply, against a divide of 5 to 12 cycles on the Pi 5's cores, and integer divides are 0.1% of the profile and 904 of Chopper 2's 3.1 million instructions.
- **Relaxing the float rules** (ignoring NaNs and the sign of zero). The instructions where exact Wasm results cost anything are float `eq` and `ne`, `min` and `max` and float to integer conversions, on x64 only: 7,300 of Chopper 2's 3.1 million instructions, each a branch or a few instructions longer. Fast math is a matter for the compiler that builds the game.
- **Arguments and results in registers.** Not done: it changes the calling convention for the host entry, indirect calls, exceptions and thread start. The call sequence, prologue and epilogue were 12% of the Pi profile before this round's changes to them, and `calls` is still 1.7 to 1.9 times native. The profile was not taken again after the changes.

### Fourth round: direct calls, and a check of the register rules

December 27, 2026. Working tree on top of `3914bc0`, compared with that commit. Chopper 2 at `1d6ea75`.

**A call of a known function is now one branch, which makes Chopper 2's AArch64 code 5.4% smaller and the `calls` kernel 5% faster on the Pi 5. Chopper 2's physics step did not change by more than a microsecond.** The same tree adds `Config::canary`, which checks the rules of [code.rs](https://github.com/fechols/zeus2/blob/c3cb54d/zap/src/code.rs) for the registers that hold waiting values while the code runs.

- **Direct calls.** A call of a function known by its number was two loads from the instance's address table and an indirect branch. It is now `bl` or `call rel32`, whose distance `Engine::compile` writes once every function has its place and before the image is sealed. Indirect calls and exports still go through the table. A module whose code is too large for the branch to reach (128 MiB on AArch64, 2 GiB on x64) is compiled a second time with every call through the table; `Config::direct_calls` off does the same.
- **`nop`** no longer writes the waiting values to the frame.

#### Kernels with calls in their loops

Milliseconds, the range over six runs on the Pi and four on Windows, the same build with `bench --table-calls` and without.

| Kernel | Pi 5, table | Pi 5, direct | Windows, table | Windows, direct |
| --- | ---: | ---: | ---: | ---: |
| calls | 134.9 to 138.7 | 128.6 to 129.8 | 71.3 to 74.3 | 68.0 to 72.3 |
| sort | 87.3 to 91.2 | 83.5 to 83.6 | 36.6 to 37.1 | 37.0 to 37.8 |
| hash | 153.8 to 156.3 | 150.8 to 153.0 | 67.2 to 73.2 | 67.4 to 75.2 |
| interp | 199.8 to 200.8 | 203.3 | 243.7 to 248.9 | 249.9 to 255.0 |

- **`interp`** makes no call in its loop: its 2% is where the loop lands, as in the rounds before.
- **The PC was in use** during the Windows runs, so only `calls` shows there.

#### Chopper 2, fourth round

The physics cartridge's three Rapier means in microseconds, players built from `3914bc0` and from this tree, interleaved.

| Machine | Runs | Last commit | Now |
| --- | ---: | --- | --- |
| Pi 5 | 7 | 21 to 23 / 21 to 22 / 47 to 48 | 21 to 22 / 21 to 22 / 47 |
| Windows x64 | 4 | 11 to 24 / 11 to 16 / 31 to 51 | 12 to 14 / 10 to 17 / 30 to 47 |

- **The Windows figures** were taken while another build used the PC, and show no difference beyond that noise.
- **Compile time on the Pi** went from 126 to 142 ms to 132 to 136 ms for this cartridge, about 4 ms more at the median. On the PC it is 42 to 43 ms with either kind of call.
- **Code size**, the whole game's `main.wasm` (9,643 functions, 6,930,064 bytes of bodies):

| Target | Calls through the table | Direct calls |
| --- | ---: | ---: |
| AArch64 | 14,290,036 bytes | 13,521,120 bytes |
| Windows x64 | 18,121,778 bytes | 17,859,693 bytes |
| Linux x64 | 20,020,421 bytes | 19,758,336 bytes |

- **Same results.** The integration cartridge printed identical aircraft samples with both players on both machines, and the same on the Pi as on Windows. On Windows its final image and Stress's are identical too. On the Pi the final image is one of four that all three players measured (`3914bc0`'s among them) produce from run to run, so it shows nothing there.

#### The canary

`Config::canary` marks every scratch register that holds no waiting value, copies each waiting integer and float to its frame slot, and after the next instruction returns a trap of its own if a mark or a value that still waits has changed, or if x17 is not the address `Code::near` says it holds. A test makes `nop` break each rule in turn and requires the trap.

- **What ran under it without a trap:** Zap's tests on Windows, Linux x64 and the Pi (`ZAP_CANARY=1`), the twelve kernels with native checksums on Windows, and Chopper 2's integration and physics cartridges on Windows and the Pi, with identical aircraft samples and the physics cartridge's own checks passing.
- **What it found:** no lowering that breaks a rule. It trapped three times on its own account, and each time the check was at fault: a comparison lowered together with the `select` after it takes that instruction's operands too, and a result written straight to a local's register leaves the address kept for that local stale until the `local.set` that follows, which nothing reads in between (twice, the second time only in Chopper 2 on the Pi).
- **Cost.** Checked code ran the kernels 6.7 times slower on Windows. Chopper 2's code is 162,708,857 bytes for Windows x64 (9.1 times) and 402,330,156 bytes for AArch64 (30 times), where it is then compiled with calls through the table.
- **Final image under the canary.** On Windows the integration cartridge's final image differs from the normal player's and is the same from run to run; the aircraft samples are identical through 1,200 frames. The pictures differ in how much terrain detail has been built, and a frame took 25 ms against 8.5 ms. That the difference is one of timing is likely and was not shown.
- **Limits.** It sees only the instructions that run. It does not check the float registers that hold no waiting value, nor the registers of locals.

### Where a Chopper 2 frame goes on the Pi 5

December 27, 2026. Player built from `3914bc0`, Chopper 2 at `1d6ea75`, the whole game in a window on the Pi's Wayland desktop for 25 seconds, `perf record` at 2,000 Hz over the last 20.

**The game holds 60 Hz with its busiest thread at half a core, and half of all CPU time the player uses is code that Zap generated.** The frame interval was 16.7 ms at the median and 18.8 ms at the 95th percentile, 59.2 frames a second, with two audio underruns in the run.

| Thread | Share of samples | Of which generated code | Player | libc | GPU driver |
| --- | ---: | ---: | ---: | ---: | ---: |
| The four game ranks | 80.4% | 63% | 24% | 8% | 4% |
| Audio streams | 7.0% | 0% | 81% | 19% | 0% |
| Main thread | 6.4% | 0% | 31% | 41% | 18% |
| GPU progress | 2.1% | 0% | 53% | 19% | 21% |
| Everything else | 4.1% | | | | |
| All threads | 100% | 51.1% | 30.4% | 12.3% | 4.8% |

- **By rank:** 0.13, 0.50, 0.18 and 0.09 of a core, of which generated code is 85%, 50%, 71% and 90%. All threads together used 1.1 cores.
- **Inside the generated code**, by the kind of instruction sampled: integer operations 21.6%, constants built in place 13.6%, float and vector operations 9.8%, branches 9.4%, frame slot stores 9.2% and loads 8.2%, memory loads 8.0% and stores 3.2%, the call sequence 7.3%, function entry and exit 4.2%, copies between registers 3.5%, address arithmetic 1.2%, store probes 0.6%, reloads of the memory's address 0.2%. This player still called through the table.
- **Headless is no frame benchmark on the Pi.** 600 fixed-step frames took 13.0 to 13.5 s, bounded by the 34 ms it takes to read each picture back, and a third of all samples were libc's copy in that thread. On Windows the same run has a median frame of 6.8 to 7.1 ms.
- **The headless report** now carries `render_p50_us` and `render_p95_us`, as the windowed one does. With ranks it times the hand-off to the presenter's rank: 4.4 to 4.5 ms on Windows, and 2 to 3 µs on the Pi, which was not looked into.

### The player's share of the render thread: copies

Later on December 27, 2026, working tree on top of `54c8285`. A Pi 5 profile of the whole game with a player that has symbols (2,000 Hz, 25 s in a window) named what Chopper 2's busiest thread does outside generated code.

**Half of that thread's time outside generated code was copying: the game's `memory.copy` and `memory.fill`, and the GPU engine reading buffer uploads out of the game's memory. Message passing between ranks was 0.13% of all samples.**

- **Who copied.** In steady flight the game copied about 2.8 MB a frame in about 5,000 copies. Half of the bytes were the renderer's draw list copying each mesh into the frame's arrays (`DrawList::copy_indexed`), 15% its plain triangles, and the rest mostly the wildlife step, the terrain's sea and the uniform blocks. The GPU engine then read the frame's four arrays out of the game's memory, 64 KB to 2 MB a call.
- **Buffer uploads copy once, not twice.** `wgpuQueueWriteBuffer` and mapped writes now read the game's bytes straight into wgpu's own staging memory (`Guest::fill`, `SharedMemory::read_to`). Before, they were read into a `Vec` and copied again. Texture uploads still copy twice.
- **The helper loops read the memory's base once** and move a word at a time with one aligned side (`SharedMemory::read`, `write`, `fill`, `copy`, `transfer`). All accesses stay 64-bit atomics, as the module's rule asks.
- **A thirteenth kernel, `blocks`,** copies 16 to 2,063 bytes and fills 1 to 128 bytes with `memory.copy` and `memory.fill`: 158 to 150 ms on Windows (native 36 ms), and 316 to 284 ms on the Pi against an earlier build there. It is still 4.2 times native on Windows, so the helper path, not the loop, is most of its cost.
- **Same results:** Chopper 2's integration cartridge gives the same aircraft samples and the same final image with the committed player and this one on Windows. Zap's tests pass on Windows, Linux x64 and the Pi; the GPU engine's and the runtime's pass on Windows.

#### Chopper 2 with its geometry kept on the GPU

Chopper 2 itself was then changed (in its own repository) to keep geometry in GPU buffers and to light the terrain in a vertex shader, which removes most of those copies at the source. CPU time of the render thread's rank over the same 1,500 headless fixed-step frames on the Pi 5, loading included, three interleaved runs (the last row from a later series, in which the two rows above it read 8.2 to 8.6 s and 8.1 to 8.4 s):

| Player | Cartridge | Rank 1 CPU time |
| --- | --- | ---: |
| `54c8285` | as committed (`1d6ea75`) | 11.7 to 14.6 s |
| This tree | as committed | 10.0 to 10.9 s |
| This tree | terrain, sea, scenery, casters and cockpit kept on the GPU | 8.3 to 9.4 s |
| This tree | the same, and the terrain lit on the GPU | 8.1 to 8.3 s |
| This tree | the same, and scenery, units and the cockpit lit on the GPU (`0ad8314`) | 7.2 to 7.5 s |
| This tree | the same, and scenery drawn as instances with the trees bent on the GPU | 7.1 to 7.5 s |
| This tree | the same, and island life lit on the GPU, its far tree crowns kept there | 7.4 s |

The last two rows are within the scatter of the row above them (7.2 to 7.5 s, and 7.2 to 8.1 s in the later series they were measured in). Counters in the render thread say why: the far crowns were about 7,300 of 19,000 vertices built each frame, and building them was cheap. About 410 draws and 50 shadow casts a frame remain, and the player, the GPU driver and libc together are a third of the thread: the number of draws is the next thing to reduce.

- **Windows, 900 headless frames:** frame time at the median went from 6.1 to 6.3 ms to 5.4 to 5.8 ms.
- **The picture:** identical with kept geometry. With the terrain lit on the GPU, 8.6% of the integration picture's pixels differ, nearly all by 1 to 5 levels of 255; the aircraft samples are identical.

#### Chopper 2 with island life as instances and a draw distance that follows frame time

Not committed in Chopper 2 when measured (working tree on `c29e1de`), December 28, 2026, player `zeus2-m1` on the Pi 5.

Render thread CPU over 1,500 headless fixed-step frames, pairs run back to back at the usual draw distance (`CHOPPER_REACH=1`):

| Cartridge | Rank 1 CPU time |
| --- | ---: |
| `c29e1de` | 7.29, 7.30 s |
| Draw state staged once a frame, terrain level of detail cached | 6.84, 6.86 s |
| The same (later series) | 6.94, 6.59, 6.77 s |
| The same, and island life drawn as 64-byte instance records | 6.61, 6.33, 6.41 s |

Lost frames against the GPU time the game measures (the ninth of ten frames in a half-second window), from four visible 115-second runs at 60 Hz, windows after frame 1,500:

| Measured GPU time | Windows | With a lost frame |
| --- | ---: | ---: |
| 7 to 9 ms | 381 | 1% |
| 9 to 10 ms | 141 | 4% |
| 10 to 11 ms | 77 | 14% |
| 11 to 14 ms | 77 | 35% |
| 14 to 16 ms | 9 | 56% |
| Over 16 ms | 4 | 100% |

So the game lets its draw distance grow only while the busier of the render thread and the GPU is under 9.5 ms, and pulls it in over 11.5 ms. With that, and far trees and rocks drawn as instances to the fog (one triangle each beyond 2.5 km), a visible run held Standard detail in 157 of 172 windows and lost 10 frames in 86 seconds; the GPU was mostly at 8 to 9 ms. With limits of 13 and 15 ms the same flight lost 29 frames.

At 30 frames a second (the game's default from here on) lost frames follow the render thread's and the GPU's time together: of 203 windows, none lost a frame under 22 ms of it, 17 of 110 did at 24 to 26 ms and 5 of 17 at 26 to 28 ms. With the distance growing under 21 ms and coming in over 24.5 ms, and the usual detail to start from, a visible run lost no frame in 174 windows after frame 750, at Standard detail throughout and 1.2 to 3.5 times the usual distance (1.74 on average).

- **A fixed dense horizon did not hold.** With three far trees in ten always drawn, Standard detail cost 11.5 to 14 ms of GPU over forest and the game stepped between Standard and Reduced. The density now grows with spare time (15% at the usual distance).
- **Keeping every far tree in GPU memory starved the scenery.** The kept places filled, scenery cells found no room, and the game reported its geometry limit. Each block now keeps only what it draws.

### Remaining costs after those changes

- **Calls (`calls` 1.8 on the Pi, 1.6 to 1.7 on Windows).** Arguments and results travel through the frame. The call itself is one branch since the fourth round.
- **Constants and frame slots in real code.** In Chopper 2 on the Pi, constants built in place are 14% of the time in generated code and frame slot traffic 17% (see the whole-frame profile above).
- **Float loops on the Pi: `nbody` 2.3, `saxpy` 2.0.** Their loops are now close to one instruction for each Wasm instruction. What remains is the host compiler's work on the whole loop: it unrolls and vectorises them, and keeps constants in registers across iterations where Zap builds them again each time.
- **`hash` (2.2 on the Pi).** It makes no calls: its loop builds three 32-bit constants each time round, divides by a constant, and stores through addresses that are computed and not held in a local, so each store keeps its check.
- **`vec` on x64 (1.7).** A float `select` on an integer condition goes through the integer registers, and a function with more than ten float locals keeps the rest in the frame.
- **x64 has four registers for integer locals.** `aabb` and `sieve` keep loop counters and addresses in the frame.
- **`interp` on x64** depends on where the indirect jump lands, as above.

### Registers and bulk memory on Windows x64 and the Pi 5

December 27, 2026. Compared with `812db01` on a Ryzen 9 5900XT running Windows x86-64-v3 and a Raspberry Pi 5 running AArch64 Linux. The game and the kernel suite carry equal weight. A runtime improvement could cost at most 5% in compilation time.

**The geometric mean of the 13 kernel times fell 15.9% on Windows and 8.0% on the Pi.** Compiling Chopper 2 with `--interruptible` stayed inside the budget on both machines. The compiler generated 8.9% less code on Windows and 6.8% less on the Pi.

| Chopper 2 compilation | Before | After | Change |
| --- | ---: | ---: | ---: |
| Windows, main module, 16 workers | 34.0 ms | 33.7 ms | −0.9% |
| Pi 5, physics module, 4 workers | 127.7 ms | 127.8 ms | +0.1% |
| Windows native code | 18,017,953 B | 16,418,062 B | −8.9% |
| Pi 5 native code | 13,228,592 B | 12,330,908 B | −6.8% |

The [runner](https://github.com/fechols/zeus2/blob/c3cb54d/zap/examples/bench.rs) takes the best of five compilations or calls. The table above uses the median of 11 interleaved pairs of processes. The kernel times below are medians of five pairs on Windows and three on the Pi, in milliseconds. Both versions used the same Wasm and matched the native checksums. The native reference uses x86-64-v2 for 128-bit vectors on Windows and Cortex-A76 on the Pi.

| Kernel | Windows before | Windows after | Pi before | Pi after |
| --- | ---: | ---: | ---: | ---: |
| mix | 33.29 | 30.92 | 63.31 | 63.30 |
| sieve | 120.55 | 116.05 | 444.62 | 434.13 |
| sort | 36.20 | 28.64 | 82.04 | 73.28 |
| hash | 67.15 | 54.57 | 152.57 | 138.77 |
| crc | 47.02 | 44.09 | 92.25 | 82.02 |
| matmul | 125.52 | 109.37 | 198.80 | 198.72 |
| nbody | 74.37 | 68.28 | 241.99 | 243.54 |
| saxpy | 75.11 | 69.53 | 233.69 | 194.49 |
| vec | 256.50 | 254.75 | 693.67 | 693.91 |
| aabb | 142.49 | 121.52 | 341.96 | 334.40 |
| interp | 245.76 | 90.30 | 205.65 | 178.66 |
| calls | 68.35 | 65.15 | 128.72 | 125.75 |
| blocks | 147.76 | 130.67 | 301.27 | 209.11 |
| Geometric mean | 90.96 | 76.47 | 197.40 | 181.69 |

Windows now uses RDI for a fifth integer local and records its save in the unwind table. Both x64 targets keep XMM2 through XMM5 available for expressions and use XMM6 through XMM15 for locals. Loads, stores, comparisons and several AVX operations can name the chosen register directly. Integer registers can be zeroed with a short XOR where the flags are dead. The large gain in `interp` depends on code layout. Excluding it, the other twelve kernels took 9.9% less time on Windows and 7.5% less on the Pi.

On AArch64, shifted operands, larger scaled load offsets and zero-test branches save instructions. Store probes still check the final byte where needed. Weighting integer uses by loop depth helped small functions. Applying it to large ones displaced a base address used throughout the unrolled part of `aabb`. That version took 414 ms on the Pi. The compiler now limits that decision to bodies of at most 1,024 bytes.

The copy and fill helpers process four aligned atomic words at a time. For unequal alignments, a forward copy selects a constant shift once and reuses the high source word. The Pi emits `EXTR` for the join. In `blocks`, just 187,334 of 1,500,000 copies have equal alignment. Both addresses are offsets into one array, so changing its base alignment cannot change that fraction. The remaining cost is substantial at 3.7 times native on Windows and 4.5 times on the Pi.

#### Chopper 2

The game ran headless for 900 fixed steps at 60 Hz per process. The Windows player used the `checks` profile and the Pi player used the distribution build without UPX. Each pair ran the same cartridge, alternating which build went first. Frame time is the median of the reported per-run medians. On the Pi, the CPU measurement covers the rank 1 render thread including startup, sampled from Linux thread counters. The physics cartridge ran separately to completion. Its three numbers are medians of the three Rapier scene means over five pairs.

| Measurement | Before | After |
| --- | ---: | ---: |
| Windows frame time, five pairs | 4.783 ms | 4.671 ms |
| Windows physics | 11 / 14 / 28 µs | 10 / 11 / 25 µs |
| Pi 5 frame time, seven pairs | 3.789 ms | 4.079 ms |
| Pi 5 render thread CPU time, seven pairs | 5.21 s | 5.10 s |
| Pi 5 elapsed play time, seven pairs | 15.479 s | 15.970 s |
| Pi 5 physics | 21 / 21 / 46 µs | 21 / 21 / 43 µs |

**Pi 5 frame time regressed by 7.7% in this sample**, even though render thread CPU time fell 2.1%. The optimized player had a higher median frame time in five of seven pairs. Per-run medians ranged from 3.31 to 5.16 ms before and 3.49 to 4.64 ms after. The game changed rendering detail during play and the number of frames presented varied. The experiment does not isolate a cause for the frame time change.

The 61-frame, single-rank integration test used up and right for the first 30 frames. Aircraft samples and the reported output hash matched on Windows and the Pi. Windows images matched exactly. Five of six Pi images were identical. One optimized run differed at 10,354 of 2,073,600 pixels, and an extra baseline run differed at 66,861 pixels. The Pi's final image varied even with the same compiler. The 240-frame stress test matched both the output and image hashes on each machine.

### Loop constants and AArch64 instruction selection

December 28, 2026. Compared with `6c35d4f` on the same Ryzen 9 5900XT and Raspberry Pi 5. The Windows player used the optimized `checks` profile. The Pi player used the distribution build without UPX. Both used the release build of the Zap benchmark.

**The Pi's combined time fell 1.47%. Windows was effectively tied at −0.12%.** Kernel time fell in all five pairs on each machine. Windows game timing was too noisy to claim a speedup. Compiling the main game cost 2.54% more time on the Pi and 1.48% less on Windows, within the 5% limit on both machines.

| Paired time change | Windows | Pi 5 |
| --- | ---: | ---: |
| Windowed game | +0.77% | −0.60% |
| Kernels | −1.01% | −2.33% |
| Equal weighting | −0.12% | −1.47% |

#### Rechecking the Pi frame time

The earlier 7.7% increase in headless frame time did not reproduce at fixed detail. Chopper 2's benchmark build (`7c46a74`, based on `c29e1de`) held Standard detail, 720p and bicubic scaling while keeping the CPU and GPU timing queries. In five pairs of 900 fixed steps from fresh saves, the median frame time went from 8.508 to 8.496 ms between `812db01` and `6c35d4f`. In seven pairs of 30-second windowed flights, the p95 picture interval went from 32.55 to 32.30 ms, the median readback time from 15.764 to 15.784 ms and rank 1 CPU time per fresh picture from 6.130 to 6.155 ms. Both builds shared pictures. The readback timer includes waiting for the GPU. This comparison gave no clear reason to change the player.

A separate Linux `perf` sample of the adaptive game on `6c35d4f` classified about 25,000 samples in generated code on the render thread. Integer constant construction accounted for about 14.5%, frame stores for 7.1% and frame loads for 6.5%. More than a quarter of the constant samples immediately preceded a move to a floating-point register.

Zap now keeps a loop constant in a spare preserved register, at most one per register class. On the Pi, a repeating mask such as `0x8080808080808080` can be an operand of `AND`, and wrapping integer products can use `MADD` or `MSUB`. The loop in `loop_instruction_selection` went from 16 to 7 AArch64 instructions per iteration. Floating-point multiply and add still round separately.

#### Paired comparisons

The [runner](https://github.com/fechols/zeus2/blob/c3cb54d/tools/benchmark-zap.py) alternates which build goes first. Both windowed players used a 1280 × 720 window, a 1920 × 1080 picture and shared presentation. Windows used 15 ranks at 120 Hz and the Pi used four at 60 Hz. The game targets 60 FPS. Rank 1 CPU time per fresh picture is estimated from thread counters sampled every 50 ms. Values in the tables are per-build medians. Percentage changes use the median of ratios within pairs, so they can differ from the ratio of the two medians.

The game score combines p95 picture interval and render CPU time per fresh picture with a geometric mean. The overall score gives equal weight to the game and the geometric mean of all 13 kernels. Lower times are better. The compiler budget is a 5% increase per machine. Physics, headless runs, the adaptive game and the suite without `interp` are separate checks.

Eleven pairs of `bench --compile --interruptible` runs used the same fixed Standard game module and the same physics module on both machines. Each process reports the best of five compilations.

| Module | Before | After | Paired change | Native bytes before | Native bytes after |
| --- | ---: | ---: | ---: | ---: | ---: |
| Windows game, 16 workers | 34.3 ms | 33.5 ms | −1.48% | 16,414,681 | 16,415,799 |
| Windows physics | 34.0 ms | 33.3 ms | −2.98% | 15,940,635 | 15,941,701 |
| Pi 5 game, 4 workers | 131.3 ms | 134.3 ms | +2.54% | 12,690,104 | 12,614,820 |
| Pi 5 physics | 127.6 ms | 130.7 ms | +2.35% | 12,330,908 | 12,258,704 |

Windows render CPU time was noisy. The first seven pairs of 30-second flights gave +6.87%, and a second set of seven gave −0.36%. The repeat also sampled Windows thread cycles per picture, which changed by +0.06%. The table combines all 14 Windows pairs and uses seven Pi pairs. Both Windows sets finished near 60 FPS. At fixed detail the Pi did not sustain 60 FPS.

| Windowed flight | Windows before | Windows after | Pi before | Pi after |
| --- | ---: | ---: | ---: | ---: |
| Fresh pictures/s | 60.02 | 60.02 | 54.47 | 54.30 |
| p50 interval (ms) | 16.663 | 16.658 | 16.699 | 16.708 |
| p95 interval (ms) | 17.573 | 17.702 | 33.216 | 33.241 |
| p99 interval (ms) | 18.474 | 18.627 | 33.511 | 33.427 |
| Render CPU per picture (ms) | 2.507 | 2.641 | 6.143 | 6.090 |
| Median readback (ms) | 0.914 | 1.024 | 16.029 | 15.997 |

The paired p95 interval changed by +0.20% on Windows and +0.05% on the Pi. Render CPU per picture changed by +1.34% on Windows and −1.25% on the Pi. The 14 Windows flights per build had one missed host input tick and no underruns before, then 46 missed ticks and four underruns after. Two flights accounted for 43 of the 46 misses. The measurements do not establish the cause of those stalls.

#### Kernel times in milliseconds

Five pairs ran all 13 kernels on each machine. A separate build occupied most desktop cores during the first kernel series, so the Windows results below use a full rerun. During the repeat and on the Pi, flights and kernel runs that overlapped other detected builds or games were retried. The measured runs used `--no-native`. Both builds also passed all 13 native checksum comparisons on both machines.

| Kernel | Windows before | After | Paired change | Pi before | After | Paired change |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| mix | 30.83 | 30.78 | −0.36% | 63.27 | 61.11 | −3.32% |
| sieve | 115.98 | 116.15 | +0.16% | 434.39 | 432.66 | −0.43% |
| sort | 28.70 | 28.16 | −1.78% | 73.30 | 66.38 | −9.41% |
| hash | 54.65 | 55.12 | +0.92% | 138.84 | 138.91 | +0.03% |
| crc | 43.94 | 44.09 | +0.17% | 82.02 | 82.03 | +0.00% |
| matmul | 109.33 | 109.26 | +0.10% | 198.84 | 198.17 | −0.33% |
| nbody | 68.37 | 68.31 | −0.09% | 243.61 | 236.05 | −3.11% |
| saxpy | 69.40 | 60.77 | −12.49% | 194.85 | 169.63 | −12.91% |
| vec | 254.74 | 257.06 | +1.01% | 694.07 | 694.74 | +0.09% |
| aabb | 121.18 | 121.40 | +0.00% | 334.41 | 334.40 | −0.01% |
| interp | 90.06 | 90.35 | +0.35% | 178.67 | 178.26 | −0.25% |
| calls | 65.40 | 65.63 | +0.36% | 125.30 | 125.54 | +0.19% |
| blocks | 131.00 | 130.82 | +0.10% | 209.78 | 209.88 | +0.01% |
| Geometric mean | 76.94 | 75.82 | −1.01% | 181.74 | 177.48 | −2.33% |
| Excluding interp | 75.60 | 74.67 | −1.12% | 181.99 | 177.41 | −2.50% |

#### Game checks

The three physics scene means over five pairs were 13 / 11 / 26 µs before and 12 / 12 / 27 µs after on Windows. On the Pi they were 20 / 19 / 43 µs in both builds. All runs passed the flight and traffic checks.

In four 61-frame integration runs per build on the Pi, the first image, output hash and four aircraft samples matched across all eight runs. Each build produced three different final images. One final image was common to both builds. The adaptive game changed detail during these runs. Replaying the same input on the fixed Standard cartridge gave identical first and final images.

On Windows, both images, the aircraft samples and the output hash matched in the 61-frame integration run. The fixed Standard replay matched too. The 240-frame stress cartridge produced identical output and image hashes on each machine.

In five pairs of 900 headless steps on the Pi, the median frame time increased from 7.446 to 7.636 ms (+2.55% paired, slower in three pairs). The p95 frame time changed by +0.21% paired. Elapsed play time rose from 23.188 to 23.337 s (+0.60% paired). Median display read time rose from 53.275 to 53.521 ms. These timings include the headless display path.

The same five-pair check on Windows went from 4.698 to 4.756 ms per frame (+0.79% paired, slower in four pairs). The paired p95 rose 3.09%. Each run completed 900 steps, but the number of pictures presented ranged from 460 to 897. This makes elapsed time a poor guide to rendering performance.

The ordinary adaptive cartridge ran for 82 seconds per build. The game's `check.py measure --desktop` checks a minute of flight after ten seconds of warmup.

* On Windows, the baseline presented 59.80 FPS and failed the simulation rate, audio and input checks. It had two underruns, 32 missed PCM frames and 30 missed input ticks. The candidate passed at 60.02 FPS with no misses or underruns. These stalls also occurred on the baseline, so the fixed-quality result alone is inconclusive.
* On the Pi both builds completed 7,200 solves at 119.98 Hz. They presented 59.84 and 59.80 FPS. Both failed the audio and input checks. The baseline had two audio underruns and the candidate three. Each missed four host input ticks and had one gap in the measured minute. Neither missed PCM frames. The seven fixed-quality flights had nine audio underruns per build in total, with 20 missed host ticks before and 16 after.

Zap's release tests passed on Windows x64, Linux x64 and the Pi, both normally and with `ZAP_CANARY=1`, using `ZAP_FUZZ_CASES=160`. The Windows and Pi canary builds also matched native checksums for `mix`, `hash`, `saxpy` and `calls`. All 28 Windows runtime tests and 230 Chopper 2 library tests passed.

#### Experiments left out

On Windows, BMI2 variable shifts and immediate rotates raised the 13-kernel time by 0.8% across five pairs. Keeping only the shifts raised it by 2.5%. More aggressive spill changes raised `mix` time by 22% in a three-pair trial.

Passing an argument and result in registers for eligible direct calls helped `calls` on both machines. It also moved unrelated hot loops. On the Pi, the 5,856 bytes of `aabb` were identical, but its start moved back 12 bytes and its time rose from about 334 to 404 ms in both trial orders. The suite went from about 177.4 to 180.1 ms even though `calls` dropped from about 125 to 113 ms. Windows also lost time overall. Function alignment trials did not give a consistent improvement.

### Floating-point selects, bulk arguments and constant division

December 28, 2026. The baseline is `02119d9`. The fixed Standard Chopper 2 cartridge is unchanged from the previous comparison.

In the game module, 2,781 of 10,699 scalar floating-point selects immediately followed a floating-point equality or inequality. Zap can now consume those comparisons directly when the widths match. The test `float_selection_bits` checks signed zeros, NaNs, both operand orders and an assignment that overwrites a source.

Of the game's 3,448 copies and 1,059 fills, 1,469 copies and 535 fills had an immediate length. Only three of those lengths were at most 64 bytes. Both operations in `blocks` have variable lengths. Passing the three operands directly in registers saves frame traffic in both cases and leaves one implementation of the bounds checks, overlap handling and atomic accesses.

These are whole function sizes in bytes from `bench --compile --dump`, including the prologue and epilogue. The first two functions take addresses as parameters. The constant case copies 96 bytes and fills 160 bytes with zero.

| Function | Windows before | After | Pi 5 before | After |
| --- | ---: | ---: | ---: | ---: |
| Constant copy and fill | 207 | 157 | 224 | 184 |
| Variable copy and fill | 210 | 154 | 224 | 184 |
| Select between two f32 values on f32.ne | 144 | 121 | 152 | 140 |
| Unsigned i32 quotient and remainder by 7 | 205 | 175 | 172 | 172 |

#### Paired comparisons

The [runner](https://github.com/fechols/zeus2/blob/c3cb54d/tools/benchmark-zap.py) used the same fixed Standard scene, shared presentation and scoring as the preceding comparison. Each machine ran seven alternating pairs of flights, five physics pairs, eleven pairs of interruptible game compilations and five pairs of the complete kernel suite. The Pi ran 30-second flights. Other desktop jobs interrupted every initial 30-second Windows flight, so the Windows comparison used 16 seconds per flight. Runs that overlapped other detected games or builds were retried. The tables show per-build medians and the median of the change within each pair. Lower times are faster.

| Game compilation | Before | After | Paired change | Native bytes before | Native bytes after |
| --- | ---: | ---: | ---: | ---: | ---: |
| Windows x64 | 39.0 ms | 37.6 ms | −3.91% | 16,415,799 | 16,167,624 |
| Pi 5 | 134.7 ms | 134.1 ms | −0.89% | 12,614,820 | 12,506,652 |

Compilation stayed within the 5% budget on both machines. The candidate compiled faster in eight Windows pairs and nine Pi pairs.

The game score is the geometric mean of the paired p95 picture interval and render CPU time per fresh picture. The last row gives equal weight to that score and the 13-kernel geometric mean.

| Paired time change | Windows x64 | Pi 5 |
| --- | ---: | ---: |
| p95 picture interval | +0.09% | +0.12% |
| Render CPU per picture | −11.02% | −1.40% |
| Windowed game | −5.63% | −0.64% |
| Kernels | −3.39% | +0.53% |
| Equal weighting | **−4.52%** | **−0.06%** |

| Windowed flight | Windows before | After | Pi 5 before | After |
| --- | ---: | ---: | ---: | ---: |
| Fresh pictures/s | 60.04 | 60.11 | 54.60 | 54.44 |
| p50 interval (ms) | 16.652 | 16.647 | 16.706 | 16.705 |
| p95 interval (ms) | 17.821 | 17.806 | 33.178 | 33.219 |
| p99 interval (ms) | 18.616 | 18.652 | 33.440 | 33.500 |
| Render CPU per picture (ms) | 2.582 | 2.502 | 6.134 | 6.097 |

The Windows CPU timer varied substantially across these short runs. It fell in four of seven pairs. Thread cycles per picture fell in all seven, by 3.29% paired. Substituting cycles for CPU time gives a 2.51% improvement in the overall Windows score. Both builds stayed near the 60 FPS target with zero audio underruns and missed host input ticks.

The Pi's combined result was effectively unchanged. Render CPU time fell in five of seven pairs. Both builds still shared pictures and missed the 60 FPS target at fixed detail. The seven baseline flights recorded 11 audio underruns and 19 missed host input ticks. The candidate recorded 20 underruns and 37 missed ticks.

#### Kernel results

| Kernel (ms) | Windows before | After | Paired change | Pi 5 before | After | Paired change |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| mix | 31.02 | 31.12 | +1.25% | 61.06 | 61.14 | +0.07% |
| sieve | 116.60 | 94.74 | −18.30% | 432.75 | 431.51 | −0.28% |
| sort | 29.76 | 28.87 | −3.71% | 66.63 | 66.55 | −0.10% |
| hash | 57.58 | 50.81 | −10.15% | 138.83 | 138.59 | −0.19% |
| crc | 46.25 | 44.60 | −3.08% | 82.03 | 82.02 | −0.01% |
| matmul | 112.36 | 111.02 | −1.63% | 198.19 | 198.82 | +0.35% |
| nbody | 68.80 | 68.84 | +0.05% | 236.35 | 243.23 | +2.93% |
| saxpy | 61.96 | 61.06 | −0.84% | 169.61 | 169.10 | −0.28% |
| vec | 258.31 | 255.94 | −1.14% | 694.31 | 694.35 | +0.01% |
| aabb | 121.53 | 127.84 | +5.05% | 334.45 | 366.19 | +9.50% |
| interp | 90.59 | 98.13 | +8.09% | 178.24 | 179.50 | +0.69% |
| calls | 67.14 | 66.59 | −0.42% | 125.40 | 125.03 | −0.31% |
| blocks | 131.25 | 122.71 | −6.00% | 209.80 | 199.28 | −4.96% |
| Geometric mean | 77.18 | 75.06 | −3.39% | 177.50 | 178.44 | +0.53% |
| Excluding interp | 76.17 | 73.41 | −4.29% | 177.44 | 178.35 | +0.52% |

The Windows suite took less time in all five pairs. The two Windows regressions that repeated in all five pairs involved functions whose instructions were byte-for-byte identical. The start of `aabb` moved from 1,639 to 1,618 and `interp` from 16,459 to 16,187. The comparison includes the effect of layout on the other kernels as well.

#### Correctness and game checks

Zap's release tests passed on Windows x64, Linux x64 and the Pi 5, both normally and with `ZAP_CANARY=1`, using `ZAP_FUZZ_CASES=160`. Windows also passed the core and library tests with debug assertions, Clippy with warnings denied, and all 28 runtime tests. Both machines matched native results on all 13 kernels and the candidate matched the four canary checks on `mix`, `hash`, `saxpy` and `calls`. After adding the helper signature check, the emitted bytes and function offsets matched the timed candidate for the game, physics and kernel modules on both machines.

All five physics pairs passed the flight and traffic checks. The medians of the three reported scene means were 12 / 12 / 26 µs before and 9 / 12 / 26 µs after on Windows. On the Pi they were 20 / 20 / 43 µs before and 22 / 26 / 42 µs after. The first two Pi scenes were noisy, with individual means reaching 68 µs before and 53 µs after.

Both machines matched the output, first image and final image hashes on the 61-step fixed Standard replay and the 240-step stress cartridge. The Windows integration cartridge also matched all three hashes and the four aircraft samples.

On the Pi the first two adaptive integration runs differed in their final image. Across four runs per build, all eight first images, output hashes and sets of four aircraft samples matched. The baseline produced four distinct final images and the candidate three. Two final images were common to both builds.

Chopper 2's independent `check.py measure --desktop` checks 60 seconds after 10 seconds of warmup on the ordinary adaptive cartridge. This check is separate from the score. The Windows candidate passed its 82-second run at 60.00 FPS, with 7,200 solves at 120.00 Hz, no audio underruns and no missed host input ticks. Three baseline attempts all overlapped other detected work. Each had two underruns and they missed 6, 20 and 51 input ticks. Those runs cannot establish a baseline for the adaptive game.

On the Pi, two interrupted adaptive attempts were discarded. Both 79-second runs completed the full measured minute with 7,200 solves at 120.00 Hz, no gaps and no missed PCM frames. Both failed the audio and host input checks. The baseline presented 59.81 FPS, had two underruns and missed six input ticks. The candidate presented 59.82 FPS, had one underrun and missed one input tick. The mean time per solve increased from 317 to 346 µs in this one pair. The audio and input differences went in opposite directions in the fixed and adaptive runs.

#### Instruction trials

* Using 16-byte vector operands for an integer condition and a scalar alternative in the frame slowed Windows `vec` by 62.9% in five pairs. A trial with eight-byte loads still lost all five pairs. The scalar conditional move can take its false arm from memory and send the result to the destination register.
* On the Pi, using a reciprocal multiply for unsigned 32-bit constants slowed `hash` by 1.43% across five pairs. The Pi retains `UDIV`. The x64 code uses a 64-bit product for nonzero divisors other than powers of two. The tests include the largest numerator, divisors on both sides of powers of two, the last exact multiple and a zero-divisor trap.
* On the Pi, the register calls moved the start of `aabb` from byte 1,872 to 1,852. Its 5,856 bytes were identical. In five pairs its median rose from 334.5 to 366.3 ms while `blocks` fell from 209.6 to 199.4 ms. Aligning loop headers to 16 or 32 bytes and aligning large function entries to 64 bytes each recovered some of the loss in `aabb`. None improved the full suite over the baseline in two-pair trials. The 32-byte loop alignment also slowed `calls` by 6.2%. Zap adds no alignment padding for these cases.

### Loop weights for integer and preserved floating-point locals

December 28, 2026. Windows x64 now uses loop depth to rank preserved floating-point locals in small functions and integer locals in medium functions. On the Ryzen 9 5900XT the combined time fell in both comparisons, and compilation stayed within the 5% budget. The Pi 5 keeps its previous allocation policy. Its kernel gains did not translate into a repeatable improvement with the game weighted equally. Linux x64 also keeps its previous policy.

In the table, “both” means both allocation changes and “integers” means only the integer change. The baseline was `7a91d5d`. Each set used the same fixed Standard Chopper 2 cartridge from `7c46a74`, with seven windowed flight pairs (16 seconds on Windows, 30 on the Pi), five pairs of all 13 kernels and eleven pairs compiling the game with `--interruptible`. The first set also ran five physics pairs. Builds alternated within each set. The second set started with the candidate. Runs overlapping detected build or player activity were retried.

The table shows paired time changes. Lower is better. As in `tools/benchmark-zap.py`, the game score takes the geometric mean of the median ratios for p95 picture interval and rank 1 CPU time per fresh picture. The suite score takes the median ratio of the kernel geometric means. The combined score takes the geometric mean of game and suite.

| Target and trial | p95 interval | CPU per picture | Game | Kernels | Combined | Compile |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Windows, both, set 1 | −1.25% | −1.10% | −1.17% | −0.65% | −0.91% | +1.51% |
| Windows, both, set 2 | −0.18% | −1.91% | −1.05% | +0.02% | −0.51% | +1.75% |
| Pi, both, set 1 | −0.41% | +0.13% | −0.14% | −0.27% | −0.20% | +1.65% |
| Pi, both, set 2 | +0.03% | +1.36% | +0.69% | −0.26% | +0.22% | +1.89% |
| Pi, integers, set 1 | 0.00% | +1.80% | +0.90% | −0.28% | +0.31% | +0.45% |
| Pi, integers, set 2 | −0.07% | −1.32% | −0.69% | −0.29% | −0.49% | +1.20% |

On Windows, render-thread cycles per fresh picture fell 2.58% and 1.23%. Substituting cycles for CPU time gives combined changes of −1.28% and −0.34%. Both builds stayed near 60 FPS with no audio underruns. The baseline missed one host input tick. The candidate missed none. The Windows kernel result alone was mixed. Even kernels with identical instructions and offsets varied across runs.

The Windows game image shrank from 16,167,624 to 16,164,534 bytes. With the target selection in place, two more 11-pair Windows checks measured +3.94% and +4.08% compilation time. The second check had median times of 41.3 and 43.0 ms. These small runtime improvements use most of the compile-time allowance.

#### Allocation and frame accesses

* In small loops on Windows, Zap reused existing counts when more than ten locals competed for the preserved XMM registers. The limit was 1,024 Wasm bytes per body. This trial by itself left the kernel image unchanged and added 63 bytes to the Windows game image.
* For bodies of 1,025 to 4,096 bytes with a likely loop and more integer candidates than registers, Zap kept the leading local from the byte counts. It ranked the rest by loop depth using at most one operator scan. The leading local can hold a base address used throughout an unrolled section.
* Carrying operands across the fallthrough of a `br_if` with no target arguments saved 8 to 10 bytes in small examples. It left the entire game, physics and kernel images byte-for-byte identical on both machines. Zap keeps the original branch lowering.

Direct frame references in the `vec` point loop fell from 24 to 20 on Windows and from five to zero on the Pi. The loop went from 125 to 123 instructions on Windows and 109 to 104 on the Pi. Across the entire game, static frame references increased from 640,624 to 651,593 on Windows and from 541,292 to 551,256 in the Pi integer trial. These counts include direct RBX-relative memory operands on Windows and immediate scalar and vector loads and stores based on X19 on the Pi. Each instruction counts once regardless of loop iterations.

On the Pi, five additional pairs measured −4.51% for `vec` and +1.32% for `interp`. The new `vec` started eight bytes later and took 663 ms. Moving the original code by eight bytes left it near 694 ms. The game still ran near 54 FPS at fixed detail with occasional audio underruns and missed input ticks in both builds.

#### Layout diagnostic

Two sweeps moved the kernel code as a unit by 0, 4, 8, 16, 32, 48, 56 and 60 bytes, plus 21 bytes on Windows and 20 on the Pi to recover the old `aabb` position. The second sweep reversed the order. The instructions and relative function addresses matched the unshifted module at every offset.

* In the forward Windows sweep, +16 bytes took `aabb` from 127.55 to 121.77 ms and `interp` from 98.77 to 90.88 ms. The suite mean rose from 74.60 to 75.86 ms. At +21 bytes `interp` took 155.69 ms. The unshifted mean rose to 80.95 ms in the noisier reverse sweep.
* On the Pi the two-sweep averages for `aabb` ranged from 334.43 to 404.39 ms. The suite ranged from 177.33 to 180.38 ms against 178.43 ms unshifted. At +20 bytes the full benchmark process averaged 35.19 billion cycles and 187.7 million branch misses against 35.47 billion cycles and 203.6 million misses unshifted. The range of retired instruction counts across offsets was under 0.001%. Moving 16 bytes added over 18 ms to `interp`.

No common placement rule emerged. Zap adds no padding for these cases.

#### Checks

The final Windows instructions and function offsets matched the timed candidate for the game, physics and kernel modules. AArch64 and Linux x64 matched the baseline. On the Pi the final 11-pair compile check measured +0.22% with medians of 133.2 and 133.3 ms.

Both machines matched native checksums for all 13 kernels and the four canary checks on `mix`, `hash`, `saxpy` and `calls`. The combined trial matched the output, first image and final image hashes in the integration, fixed-detail and stress replays. The three physics scene medians were 13 / 12 / 27 µs before and 11 / 10 / 26 µs after on Windows.

On the Pi the rejected integer-only trial produced a different final image on the adaptive integration replay. The two runs of the baseline also differed in their final image. All four runs agreed on the output hash, first image and four aircraft samples.

Release tests passed normally and with `ZAP_CANARY=1` and `ZAP_FUZZ_CASES=160` on Windows x64, Linux x64 and the Pi. Windows passed the unwind test, Clippy with warnings denied, all 28 runtime tests and the library and core tests with debug assertions. The far-branch test now uses wrapping multiplication in its expected value, matching the repeated Wasm i32 additions.

## Async GPU and Web Audio preparation

December 27, 2026. Local builds based on `ae13021`. The same two cartridges ran on Windows x64 with an RTX 5080, Ubuntu 22.04 under WSL with Mesa llvmpipe, and a physical 2 GB Raspberry Pi 5 with V3D 7.1 and Wayland. The packed players measured 6,581,760, 6,210,664 and 5,619,536 bytes respectively. WSL used `ZEUS_SOFTWARE_GPU=1` and dummy SDL audio. Software Vulkan timings do not predict native Linux GPU performance.

**The largest reductions in game-thread time came from periodic waves and shared surface configuration.** On the Pi, p95 for setting up the wave fell from 30.16 ms to 0.05 ms of submission time. A shared resize fell from 44.88 ms to 0.06 ms. The game observed the new size after 33.47 ms at p95. It rendered the old size in the meantime. Creating an AudioContext took under 0.4 ms synchronously at p95 in all three shared-window runs. Keep the opt-in path for overlapping work. Waiting for a promise can increase end-to-end time when there is nothing else to do.

Run `python tools/check-async.py` with `ZEUS_BIN` pointing to the staged player and packer. Windows uses `psutil` for process sampling. For another machine, copy that script and the two packed cartridges, then run `python3 check-async.py --player ./zeus2 --prebuilt . --out measurements`. The output includes a JSON report per run and `summary.json`.

The [benchmark](tests/async/main.c) alternates 640 by 360 and 1280 by 720, clears and presents on every animation turn, and checks the acquired size. It runs 21 trials per operation per mode, one series per configuration. The input buffer already exists for both 4 MiB uploads. The texture is RGBA8. Audio uses a new 48 kHz context, a stereo buffer of 1,048,576 frames, 256 wave coefficients and a one-second stereo impulse. The async version continues presenting until it observes settlement. Frame pacing includes a 2.1-second lead-in capped at 2,500 turns, and the player's windowed interval statistics omit the first two seconds.

### Timing by operation

Each cell gives three **p50/p95 pairs in microseconds**, in order from synchronous call to async submission to observed async completion. The last pair includes event-loop delivery. Upload completion means queue acceptance. The following submit is ordered after it. No GPU fence is included.

#### Shared window

| Operation | Windows | WSL | Pi 5 |
| --- | --- | --- | --- |
| Buffer upload | 2573/3127 → 11/15 → 16610/16717 | 2331/2756 → 26/33 → 4660/5075 | 4778/5426 → 34/43 → 16486/16901 |
| Texture upload | 2558/3325 → 13/16 → 16649/17079 | 2358/2725 → 28/34 → 4611/5193 | 4788/5209 → 44/48 → 16597/17008 |
| Surface configuration | 25243/27232 → 14/18 → 33258/33801 | 30942/31780 → 28/33 → 15180/17718 | 25553/44877 → 50/59 → 25164/33471 |
| AudioContext | 254/388 → 11/14 → 16665/17040 | 260/291 → 30/37 → 4628/5318 | 237/366 → 17/52 → 11716/16709 |
| AudioBuffer | 1061/1254 → 10/12 → 16577/17060 | 1165/1333 → 28/34 → 5400/5945 | 2538/3136 → 29/49 → 16774/16938 |
| PeriodicWave | 18712/25440 → 22/30 → 32846/33376 | 14495/15364 → 28/33 → 18647/21290 | 29529/30159 → 40/45 → 33070/33430 |
| Convolver impulse | 1042/1300 → 11/13 → 16542/17052 | 637/734 → 26/31 → 4609/5357 | 1888/2280 → 19/24 → 16588/17495 |

#### Forced copy window

| Operation | Windows | WSL | Pi 5 |
| --- | --- | --- | --- |
| Buffer upload | 2368/2615 → 11/18 → 16666/17066 | 1528/2009 → 28/41 → 6250/7936 | 5630/6966 → 20/44 → 16555/17902 |
| Texture upload | 2468/2737 → 14/17 → 16605/16814 | 1543/2127 → 32/36 → 6231/10285 | 5335/7025 → 26/1344 → 16851/31399 |
| Surface configuration | 46/82 → 14/19 → 16651/17126 | 38/51 → 29/42 → 5901/7309 | 93/106 → 31/33 → 16640/17006 |
| AudioContext | 267/423 → 10/12 → 16577/16899 | 289/396 → 28/32 → 6801/7807 | 261/361 → 18/25 → 16668/16924 |
| AudioBuffer | 996/1177 → 10/13 → 16641/17057 | 1229/1626 → 28/36 → 7226/7654 | 2755/3666 → 18/26 → 16652/17026 |
| PeriodicWave | 17917/21282 → 23/36 → 32816/33252 | 14275/15160 → 28/34 → 17959/21247 | 29508/29804 → 22/28 → 35624/47987 |
| Convolver impulse | 1138/1399 → 11/13 → 16532/16793 | 630/812 → 30/41 → 6296/7796 | 1759/1842 → 18/27 → 16500/18480 |

#### Headless

| Operation | Windows | WSL | Pi 5 |
| --- | --- | --- | --- |
| Buffer upload | 2832/3057 → 12/24 → 1430/2076 | 1911/2185 → 20/33 → 4012/5004 | 5352/6318 → 20/45 → 5217/8231 |
| Texture upload | 2666/3405 → 13/27 → 1092/2421 | 2061/2216 → 22/24 → 6694/7682 | 6092/7616 → 23/928 → 7446/12332 |
| Surface configuration | 43/94 → 11/32 → 623/1876 | 18/21 → 23/27 → 1994/4811 | 85/109 → 36/46 → 933/2826 |
| AudioContext | 242/419 → 9/18 → 882/1863 | 220/322 → 21/22 → 3116/4963 | 283/458 → 16/26 → 3549/8283 |
| AudioBuffer | 1080/1309 → 9/17 → 2422/2777 | 1057/1137 → 20/24 → 4976/7504 | 2964/3593 → 20/29 → 9635/16095 |
| PeriodicWave | 18585/19741 → 13/25 → 20048/22640 | 13601/13753 → 20/26 → 15089/16338 | 29412/30032 → 21/70 → 32469/34981 |
| Convolver impulse | 1053/1212 → 10/13 → 1555/2056 | 539/680 → 21/25 → 4437/5028 | 1837/2213 → 15/26 → 6858/10104 |

### Whole runs

Each pair is **synchronous / asynchronous**. Startup ends at the first picture, before the timed operations begin. Windowed p95 is the presentation interval. Headless p95 measures frame processing and includes the lead-in. Peak RSS sums the player and worker samples roughly every 10 ms and can count shared pages twice. Misses and underruns are counts over the run. The async workloads can span more turns. A dash means the headless run has no corresponding live device statistic.

| Host | Mode | Startup ms | p95 ms | Peak RSS MiB | Input ticks missed | Audio underruns |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Windows | window | 1383 / 425 | 39.74 / 18.12 | 359.5 / 321.8 | 86 / 0 | 20 / 20 |
| Windows | copy | 440 / 432 | 34.01 / 18.55 | 386.1 / 388.4 | 0 / 0 | 20 / 20 |
| Windows | headless | 318 / 404 | 1.49 / 1.57 | 232.1 / 236.7 | - | - |
| WSL | window | 86 / 79 | 32.82 / 7.16 | 180.5 / 184.3 | 1 / 4 | 20 / 19 |
| WSL | copy | 77 / 76 | 20.44 / 9.79 | 193.6 / 205.0 | 1 / 0 | 21 / 14 |
| WSL | headless | 54 / 54 | 5.16 / 4.69 | 192.7 / 206.5 | - | - |
| Pi 5 | window | 150 / 150 | 33.45 / 24.79 | 107.6 / 108.1 | 2 / 1 | 20 / 20 |
| Pi 5 | copy | 201 / 150 | 37.69 / 22.75 | 116.3 / 116.2 | 7 / 1 | 22 / 20 |
| Pi 5 | headless | 107 / 106 | 7.81 / 3.76 | 108.3 / 113.9 | - | - |

Every shared-window picture used the shared transport. Forced-copy runs used zero shared pictures. The final sequence matched the number submitted in all twelve windows. The p95 interval fell on all three machines in both window modes. Headless frame processing on Windows rose from 1.49 to 1.57 ms at p95. Input misses varied between runs. In the final shared-window pair WSL missed one tick with synchronous calls and four with asynchronous calls. An earlier pair missed one and 39 respectively. The Pi missed two and one in the final pair and zero and 11 earlier. The interval improvement alone does not establish better input latency.

The benchmark deliberately releases and recreates the context 21 times, leaving gaps in the audio stream. As a separate continuous playback check, six-second Tone runs with SDL dummy audio recorded 1, 3 and 2 underruns on Windows, WSL and the Pi respectively. They missed 1, 0 and 0 input ticks. These counters need follow-up with real audio devices and repeat runs before a release decision.

## Cartridge isolation

### Desktop checks

Compared the sandbox changes with `c4b252a` on December 26, 2026. Both binaries used the unpacked `checks` profile. Each entry is the median of three runs per binary, ordered baseline, changed, changed, baseline, baseline, changed. Windows used an RTX 5080 with driver 621.47. Ubuntu 22.04 under WSL used Mesa 23.2.1 llvmpipe with `ZEUS_SOFTWARE_GPU=1`. Its virtual display varied from 158 to 209 FPS across runs.

| Workload | Baseline | Changed |
| --- | ---: | ---: |
| Windows Spin, shared, FPS | 60.01 | 60.10 |
| Windows Spin, p95 interval | 17.137 ms | 17.137 ms |
| Windows Spin, startup | 388 ms | 391 ms |
| Windows Stress, copied, FPS | 60.07 | 60.06 |
| Windows Stress, copied, startup | 454 ms | 511 ms |
| Windows Stress, headless, median frame | 2.086 ms | 2.179 ms |
| Windows Stress, headless, p95 frame | 2.403 ms | 2.499 ms |
| WSL Spin, shared, FPS | 204.95 | 204.48 |
| WSL Spin, p95 interval | 5.414 ms | 5.516 ms |
| WSL Stress, headless, median frame | 57.225 ms | 56.368 ms |

Windowed runs lasted five seconds each. Every Spin frame on the changed build used a console-owned image. Stress requests an sRGB surface and uses the copy path. The median presenter handoff time for Spin rose from below 1 µs to 183 µs on Windows and 102 µs on WSL. Median peak console working set for Spin went from 172.5 to 172.8 MiB on Windows and 163.6 to 173.3 MiB on WSL. The process figures exclude worker memory and do not measure GPU allocations.

Headless Stress used `--fixed-step 16` with 240 frames on Windows and 100 on WSL. Final image hashes matched between builds on each platform. These short runs give local timings only.

### Raspberry Pi 5 hardware

Compared the hardened player with `d54a5f9` on the same 2 GB Pi 5 with 16 KiB pages, V3D 7.1.10.2 and Mesa 26.2.8. Both players used `-Os` and UPX. The packed player grew from 5,566,084 to 5,595,572 bytes. Windowed runs used 1280 by 720 on a 60 Hz Wayland display. Each entry is the median of three runs per build. After one warmup per build, the order was changed, baseline, baseline, changed, changed, baseline. The longer headless repeat used the reverse assignment without a separate warmup.

| Workload | Baseline | Changed |
| --- | ---: | ---: |
| Spin, shared, FPS | 59.943 | 59.941 |
| Spin, shared, p95 interval | 16.782 ms | 16.795 ms |
| Spin, shared, startup | 138 ms | 143 ms |
| Spin, shared, median handoff | <1 µs | 55 µs |
| Spin, shared, peak console RSS | 105.3 MiB | 105.5 MiB |
| Stress, copied, FPS | 48.528 | 48.283 |
| Stress, copied, p95 interval | 31.161 ms | 31.295 ms |
| Stress, copied, startup | 172 ms | 181 ms |
| Stress, headless, 120 frames, median | 4.253 ms | 4.317 ms |
| Stress, headless, 120 frames, p95 | 6.842 ms | 10.221 ms |
| Stress, headless, 600 frames, median | 4.308 ms | 4.284 ms |
| Stress, headless, 600 frames, p95 | 7.009 ms | 7.521 ms |

Windowed runs lasted six seconds each. Neither player reported audio underruns or missed input ticks in Spin. Stress had no underruns and a median of 12 missed input ticks before the change and 13 after. The board reported no throttling. Both players emitted the Mesa probe message before successful V3D rendering.

Headless Stress used `--fixed-step 16`. The final image hashes matched across builds at each frame count. The p95 varied considerably over 120 frames. Over 600 frames the difference narrowed to 0.512 ms. These short runs do not establish a worst-case latency.

The ARM64 test binaries passed 198 tests plus the separately run audio timing test. Both the unpacked and packed players passed the inspection and playback isolation checks. The game suite included all four Turbo ranks. Spin drained 120 headless pictures in order. All 304 windowed pictures were shared by default and all 304 were copied under `--copy`. Taking over the live preview submitted 250 shared pictures at 59.58 FPS. Flight submitted 302 shared pictures at 59.92 FPS with no missed input ticks or audio underruns.

A test cartridge repeatedly reconfigured its surface until the console reached the 32-ring limit. The first 159 pictures were shared and the remaining 250 were copied. Screenshots on both sides of the transition passed pixel checks. Fixed-step Spin produced the same final image hash on the baseline and both versions of the hardened player.

## Async SDK readiness

Internal builds on December 26, 2026 from `f0af48f`. All three use `-Os`, the pinned nightly and the normal UPX settings. The Linux and Pi builds used the Ubuntu 22.04 cross-build host. Performance results for the Pi were measured on the physical board.

| Player | Linked bytes | Packed bytes | Packer bytes |
| --- | ---: | ---: | ---: |
| Windows x64 | 17,068,544 | 6,364,160 | 3,347,456 |
| Linux x64 | 14,980,520 | 6,004,904 | 2,257,176 |
| Raspberry Pi 5 | 13,105,168 | 5,423,172 | 2,192,856 |

### Picture order and audio

`tools/check-display.py` runs Spin headlessly for 120 pictures, then in two five-second windows using default and forced-copy transport. Both machines drained all headless pictures in order and saved two 1280 by 720 screenshots followed by a 960 by 540 screenshot. Windows submitted 286 pictures in each window. The Pi submitted 305 and 304. Each count matched the final sequence number. These measure submissions to the presentation API.

The following windowed Stress runs used the same cartridge. FPS and frame interval omit the two-second warmup. Total pictures include it. The two counters in the measured interval use the same warmup cutoff.

| Hardware | Duration | Total pictures | FPS | 95th percentile interval | Missed input ticks | Audio underruns |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Windows, RTX 5080 | 15 s | 901 | 60.01 | 18.58 ms | 0 | 0 |
| Pi 5, 2 GB, V3D, Wayland | 60 s | 2,926 | 48.73 | 31.25 ms | 95 | 0 |

On the Pi the first run recorded one underrun and 62 missed input ticks. After servicing completed audio during display waits and raising the Pi playback reserve from 24 to 32 ms, the repeat showed zero underruns and 95 missed input ticks out of 7,208 scheduled. Neither run showed throttling. More runs are needed to characterize input variability. The previously documented Mesa probe message still appeared before successful V3D rendering.

### Rust shutdown

The original Windows test took about 1,750 ms to exit with a passive GPU loss listener. The new test compares the median of three exits for each version of the checkpoint example, subtracting startup and play time. With the packaged SDK, Windows measured 55 ms without the listener and 62 ms with it. Linux under WSL measured 12 and 18 ms. Both differences are within the 250 ms allowance.

## 8-bit AV1 playback, December 26, 2026

Release builds on top of `b8b19a5`, Rust and native code at `-Os`, packed with the usual UPX settings. All three release audits reported only `bitdepth_8` for `rav1d-safe` 0.8.1. The same-machine Windows baseline was 14,161,408 bytes linked and 5,383,168 packed. Video added 899,584 packed bytes (878.5 KiB).

| Player | Linked bytes | Packed bytes |
| --- | ---: | ---: |
| Windows x86-64-v3 | 16,818,688 | 6,282,752 |
| Linux x86-64-v3 | 14,786,344 | 5,932,308 |
| Pi 5 Cortex-A76 | 12,892,176 | 5,359,076 |

### Decode throughput

These measurements informed the two-tile minimum. The 1×1 rows are historical controls from the development build before enforcement. The shipping decoder rejects those assets.

Frames per second for one headless run per configuration. Each column uses a 48-frame FFmpeg `testsrc2` sequence at 24 fps encoded by libaom with CRF 36, 8-bit 4:2:0, a 24-frame keyframe interval and no lookahead. The clock covers opening the cartridge asset, reading packets, decoding, callbacks, releasing pictures and flushing. It excludes startup, RGBA conversion, upload and presentation. Each Pi run used the same packed test cartridge as Windows. The Pi reported no throttling.

| Machine | Decode thread limit | Tiles | 854×480 | 1280×720 | 1920×1080 | 3840×2160 |
| --- | ---: | --- | ---: | ---: | ---: | ---: |
| Ryzen 9 5900XT, Windows | 1 | 1×1 | 384.0 | 197.1 | 95.9 | 27.0 |
| Ryzen 9 5900XT, Windows | 4 | 1×1 | 717.9 | 419.9 | 164.5 | 51.7 |
| Ryzen 9 5900XT, Windows | 1 | 2×2 | 394.3 | 200.1 | 99.1 | 28.4 |
| Ryzen 9 5900XT, Windows | 4 | 2×2 | 748.0 | 438.3 | 209.2 | 61.7 |
| Pi 5, 2 GB | 1 | 1×1 | 140.2 | 67.3 | 31.4 | 8.6 |
| Pi 5, 2 GB | 2 | 1×1 | 217.9 | 110.7 | 25.4 | 5.9 |
| Pi 5, 2 GB | 3 | 1×1 | 272.7 | 142.2 | 33.6 | 7.5 |
| Pi 5, 2 GB | 4 | 1×1 | 257.9 | 136.9 | 33.5 | 7.1 |
| Pi 5, 2 GB | 1 | 2×2 | 143.0 | 69.9 | 32.8 | 8.8 |
| Pi 5, 2 GB | 4 | 2×2 | 248.8 | 143.0 | 62.1 | 14.8 |

On this clip, four tiles helped most at 1080p and UHD. At 480p, the Pi ran slightly faster with one tile. The Pi release build with the tile check enabled rejected the single-tile input and decoded the 2×2 clips with four workers at 202.2, 123.4, 60.1 and 15.0 fps respectively. For gameplay, measure the full presentation path and leave CPU time for the game.

```sh
python tools/check-video.py --threads 1 4 --tiles 2x2 --out target/tiles4
```

Play a generated test on another device with `./zeus2 bench4.zcart --headless --frames 1000000 --data data`. The cartridge exits after flushing all four clips.

## Turbo and 120 Hz input, December 26, 2026

Both Windows x86-64-v3 players used `python tools/build.py --out ...`, Rust and native `-Os`, and UPX 5.3.1 with the same settings. The change includes physical core selection, rank scheduling, messaging, device routing, the independent input and audio pipes and the SDL presentation changes.

| Windows player | Linked bytes | Packed bytes |
| --- | ---: | ---: |
| Base `2452fac` | 14,030,848 | 5,335,552 |
| With Turbo and 120 Hz input | 14,160,384 | 5,382,144 |
| Increase | 129,536 (0.92%) | 46,592 (0.87%) |

The corresponding Linux player was 12,253,480 bytes linked and 5,042,864 packed. The Pi 5 cross-build was 11,372,520 bytes linked and 4,805,208 packed.

### Sampling during live play

[Flight](sdk/examples/flight) ran in a 1280 × 720 window on Windows with an RTX 5080 at 119.99 Hz and on a 2 GB Raspberry Pi 5 with V3D at 59.96 Hz. Rank 0 integrated controls and rank 1 drew the instrument. Each row is one timed release run with shared Vulkan pictures. Input counts cover the full play interval, starting at time zero. The FPS measurement omits the first two seconds of pictures.

| Host | FPS cap | Presented FPS | Play seconds | Input samples | Missed ticks | 95th percentile sample interval |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Windows | 60 | 58.85 | 8.003 | 961 | 0 | 8.609 ms |
| Windows | 30 | 29.34 | 6.002 | 721 | 0 | 8.677 ms |
| Pi 5 | 60 | 59.79 | 8.021 | 962 | 0 | 8.627 ms |
| Pi 5 | 30 | 29.83 | 6.003 | 721 | 0 | 8.351 ms |

These measurements describe console sampling. Each physical device has its own report rate. Host stalls can cause late or missing samples. The first Pi runs of Flight repeated pictures when an image was almost ready and there was no older image to present. The final build allows up to 0.5 ms for that fence on the worker, while the input pipe keeps running.

[The player tests](tools/check-player.py) also replayed a half-second control deflection through one second of simulation. The final image hashes matched at 30, 60 and 120 FPS on a single Turbo rank and at 30 FPS in an ordinary cart. The four-rank test held one rank across several animation turns and checked independent input events, a shared audio context, a worklet, message passing and shutdown.

### Shared RAM budget

A Windows Turbo rank grew to 65,536 WASM pages and successfully wrote and read byte `0xffffffff`. On the Pi, ordinary and four-rank carts reported the same 1,686,123,312-byte budget. Three ranks grew to 448 MiB each and the fourth growth failed. An ordinary cart's request for 4 GiB failed too. These probes grew logical memory and touched the last byte of each successful allocation. They did not fill physical RAM.

## Release review, December 26, 2026

The [release review](RELEASE_REVIEW.md) lists the fixes and remaining hardware checks. The baseline is `ad8f308`. The candidate at `1429f1e` includes the changes through `803e329` as well as the review fixes. Both players were built with `-Os` and packed with the same UPX 5.3.1 settings described below. Each unpacked copy matched its original byte for byte.

| Target | Baseline packed bytes | Candidate packed bytes | Candidate linked bytes | Packer bytes |
| --- | ---: | ---: | ---: | ---: |
| Windows x86-64-v3 | 5,316,608 | **5,334,016** | 14,026,240 | 3,260,928 |
| Linux x86-64-v3 | 4,982,244 | **4,999,740** | 12,154,032 | 2,203,256 |
| Linux AArch64, Cortex-A76 cross-build | 4,750,408 | **4,764,092** | 11,294,696 | 2,143,696 |

The linked Windows player leaves 15,973,760 bytes under the 30,000,000-byte limit. ARM64 staging used a local sysroot. The packaged player and packer then ran on a 2 GB Raspberry Pi 5 with Debian 13, a 64-bit 6.18.65 kernel, 16 KiB pages and Mesa 26.2.8.

### Packed player comparison

Each cell shows the baseline followed by the candidate in milliseconds. The [benchmark script](tools/benchmark.py) warmed up each player once, then alternated order over five measured pairs. Each statistic is the median of five runs. Elapsed time comes from the player. Wall time includes process launch and shutdown.

| Host | Startup | Elapsed | Wall | Frame p50 | Frame p95 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Windows, RTX 5080 | 454 → 446 | 914 → 913 | 1,105.56 → 1,091.20 | 3.040 → 3.048 | 3.457 → 3.479 |
| Ubuntu 22.04 under WSL, llvmpipe | 317 → 315 | 7,815 → 7,812 | 7,899.08 → 7,892.19 | 62.618 → 62.619 | 67.799 → 68.387 |
| Pi 5, V3D 7.1.10.2 | 135 → 136 | 1,831 → 1,822 | 1,965.86 → 1,957.43 | 13.923 → 13.926 | 14.754 → 14.281 |

All three hosts used the same Stress cartridge, SHA-256 `ae75e0a066d454b16134c39ee49b547f200cc91c513ebb05a7148b59ab61ce24`. The runs used `--headless --frames 120 --fixed-step 16.666667 --dev-saves` with private data folders. Each host matched the baseline's first and final images. All runs presented 120 frames, produced audio and reported zero game errors or undeclared pipelines. Median elapsed times differed by less than 0.5% on each host. WSL used software rendering, and some desktop checks ran concurrently. These short runs do not establish a performance improvement.

An earlier unpacked comparison before the UPX and localization changes used variable frame times. On Windows, elapsed time went from 1,360 to 1,451 ms during concurrent checks and from 822 to 814 ms in a quieter repeat. WSL went from 11,537 to 11,514 ms. The change in direction on Windows illustrates the sensitivity to background load. Use the packed comparison above for this candidate.

### Pi 5 windowed playback

The packed builds also ran Stress uncapped at 1280 × 720 in a window on the Pi's Wayland desktop. Each six-second run excluded the first two seconds from frame statistics. The same five-pair method gave the medians below. All ten measured runs reported zero audio underruns. Throttling flags stayed clear before and after both benchmark series.

| Build | FPS | Frame interval p50 / p95 | Render p50 | Readback p50 | Upload p50 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Baseline | 46.79 | 21.157 / 21.772 ms | 2.695 ms | 12.339 ms | 2.566 ms |
| Candidate | 46.66 | 21.250 / 21.917 ms | 2.676 ms | 12.371 ms | 2.571 ms |

A separate 60-second candidate run at the default frame cap averaged 46.79 FPS after the two-second warmup. The 99th percentile frame interval was 22.869 ms. The report recorded zero audio underruns, game errors or undeclared pipelines. This exercise did not measure sample-clock drift or audible quality.

Both builds logged `MESA: error: Opening  failed: No such file or directory` once per game launch. The filename really is empty. A trace of the candidate showed an empty-path open returning `ENOENT` immediately before the message, followed by a successful open of `/dev/dri/renderD128`. Restricting the Vulkan loader to Broadcom's driver reproduced it. Outside the worker, `vulkaninfo` opened the primary devices as well and emitted no such message. [Mesa's V3DV driver](https://fossies.org/linux/mesa/src/broadcom/vulkan/v3dv_device.c#l1751) probes the primary node before the render node. The [Linux worker](src/sandbox/linux.rs) intentionally exposes only render nodes from `/dev/dri`. V3D remained active and all image checks passed. The review kept this access boundary and the original diagnostic intact.

## UPX release players, December 26, 2026

All three players use **UPX 5.3.1 `--nrv2d -8 --no-filter`**. On the 2 GB Pi 5, level 8 saves **1,449,348 bytes** over the fastest setting for **4.95 ms** more per launch. The builds used the `-Os` player sources at `3e635b0`. Windows also uses `--exact` to retain the original PE layout.

| Player | Linked bytes | Packed bytes | Reduction | Original / packed |
| --- | ---: | ---: | ---: | ---: |
| Windows x64 | 13,988,352 | **5,320,704** | 61.96% | 2.63× |
| Linux x64 | 12,123,120 | **4,986,476** | 58.87% | 2.43× |
| Pi 5 ARM64 | 11,261,928 | **4,753,132** | 57.79% | 2.37× |

### Cost per process on the Pi 5

[The launch benchmark](tools/benchmark-upx.py) times process creation through the first byte of `zeus2 --version` output. Subtracting the unpacked time in the same round estimates the extra cost of loading and decompressing the player. This includes loader and memory effects. It excludes teardown, game loading and GPU setup.

The sweep covered NRV2B, NRV2D and NRV2E at levels 1 through 9 and `--best`, each with no filter and with ARM64 filters 0x52 and 0x53. The other three packed runs used UPX defaults, `--fast` and `--lzma`. All 93 configurations came from the same linked executable. Each phase used three warmup rounds followed by a new random order each round. The first phase measured 20 rounds and the three fastest settings went through 100 more.

| Setting | Bytes | Median extra time, 20 rounds | Median / p95 extra time, 100 rounds |
| --- | ---: | ---: | ---: |
| NRV2D level 1, no filter | 6,202,480 | 54.47 ms | 54.52 / 54.81 ms |
| NRV2D level 1, 0x52 | 5,976,416 | 58.93 ms | 58.98 / 59.58 ms |
| **NRV2D level 8, no filter** | **4,753,132** | **59.39 ms** | **59.47 / 63.99 ms** |
| NRV2D `--best`, no filter | 4,726,436 | 59.89 ms | — |
| NRV2D `--best`, 0x52 | 4,538,708 | 63.33 ms | — |
| `--fast` | 5,942,892 | 65.04 ms | — |
| NRV2E `--best`, 0x52 | 4,522,624 | 65.63 ms | — |
| UPX default | 4,615,480 | 66.36 ms | — |
| `--lzma` | 3,663,156 | 291.06 ms | — |

Median time to first output in the final phase was 1.74 ms unpacked and 61.20 ms at level 8. Linux ran with 16 KiB pages on a Raspberry Pi 5 Model B Rev 1.1, Debian 13, kernel 6.18.65+rpt-rpi-2712. The benchmark and its children used core 3 with a warm file cache. Every frequency sample read 2.4 GHz, temperatures ranged from 62.25 to 66.65 °C and the Pi reported no throttling.

### Console and game worker together

The console starts a new copy of the player for each game. A direct launch from the command line pays for both processes. The internal `startup_ms` timer starts after the worker has already opened the cartridge.

| Pi 5 Stress run | Unpacked wall | Packed wall | Difference | Reported startup, unpacked / packed |
| --- | ---: | ---: | ---: | ---: |
| 2 frames | 180.26 ms | 300.40 ms | **+120.14 ms** | 135 / 135 ms |
| 120 frames | 1,827.37 ms | 1,960.45 ms | +133.08 ms | 136 / 135 ms |

[The Stress comparison](tools/benchmark.py) alternated order for five measured rounds after one warmup per player, using `--headless --fixed-step 16.666667 --dev-saves` and private data directories. Times are medians, including rendering and shutdown. The cartridge SHA-256 was `21b8a9f42fba79e06395818a77e4e307015545aec82703bb783e843cc6cfc01b`. Packed and unpacked builds produced matching first and last frames on each host. All nine SDK examples and packed process isolation checks passed on Windows, Linux under WSL and the Pi. Native ARM64 and Linux x64 UPX produced identical Pi players.

## Checked Zstd storage, December 26, 2026

These `-Os` players use version 3 cartridges. The Windows packer is 3,254,272 bytes. The seven rebuilt examples total 1,273,138 bytes. The worker checks passed on Windows, Linux under WSL and the physical 2 GB Pi 5, including deliberate damage to an unused cart file, Compression Streams and a named save.

| Host | Player bytes | Stress wall time | Reported startup | Frame p50 / p95 | Peak per process |
| --- | ---: | ---: | ---: | ---: | ---: |
| Windows, RTX 5080 | 15,492,096 | 819 ms | 382 ms | 2.510 / 2.813 ms | 184.5 MiB |
| Linux under WSL, llvmpipe | 13,647,760 | 7,251 ms | 461 ms | 54.840 / 56.547 ms | 177.4 MiB |
| Pi 5, V3D 7.1.10.2 | 12,633,016 | 1,963 ms | 259 ms | 14.044 / 14.707 ms | 71.9 MiB |

The rebuilt Stress cartridge is 398,470 bytes, SHA-256 `21b8a9f42fba79e06395818a77e4e307015545aec82703bb783e843cc6cfc01b`. Runs used `--headless --frames 120 --fixed-step 16.666667 --dev-saves` with private data folders. Times are medians of three runs after one warmup. Wall time includes opening and verifying the cart. The player's `startup_ms` starts after opening it and sending the launch request. The memory column shows the largest process working set sampled in a separate run on Windows and the maximum child RSS from `getrusage` on Linux and Pi. Driver and rendering differences limit comparisons across machines.

### Same program and assets across the format change

The comparison used the preceding Essentials players and a 507,702-byte v2 Stress cartridge. Repacking the same game with only the manifest version edited produced a 398,359-byte v3 cart, 21.5% smaller. The WASM and shaders were unchanged. On each host the first and final image hashes matched across versions.

| Host | v2 / v3 wall time | v2 / v3 reported startup | v2 / v3 frame p50 | v2 / v3 frame p95 |
| --- | ---: | ---: | ---: | ---: |
| Windows | 815 / 811 ms | 387 / 382 ms | 2.481 / 2.494 ms | 2.775 / 2.774 ms |
| Linux under WSL | 7,378 / 7,289 ms | 446 / 459 ms | 55.697 / 55.142 ms | 58.651 / 58.323 ms |
| Pi 5 | 1,954 / 1,968 ms | 264 / 259 ms | 14.036 / 13.995 ms | 14.302 / 14.844 ms |

These are medians over five rounds after warming each player once, alternating order with the same 120-frame options above. The v2 and v3 cartridge SHA-256 values were `1e61b7ad119d66b2dbefe13552f7351c791f6285b5672dfcd89dbf7092f912fb` and `eb53cdcab55452cabcb8854821a0dd7699ce425d74314f3f4eaa9411001d417b`. These short runs cover one small game. Verification at launch scales with the amount of decoded cartridge data.

## Essentials pass, December 26, 2026

The standalone Windows player weighs **16,429,056 bytes**, leaving **13,570,944 bytes** under the 30,000,000-byte limit. All three players use `-Os`, static SDL and runtime font rendering. Windows also includes the static CRT. The Windows packer is a separate 3,246,080-byte developer tool.

| Host | Original bytes | Validator only | Full player | Total increase |
| --- | ---: | ---: | ---: | ---: |
| Windows x86-64-v3 | 14,263,296 | 16,365,056 | **16,429,056** | 2,165,760 |
| Linux x86-64-v3 | 13,330,416 | 14,353,296 | **14,416,336** | 1,085,920 |
| Pi 5 Cortex-A76 | 12,222,752 | 13,263,792 | **13,296,560** | 1,073,808 |

The middle build added the static Khronos validation core to the existing shader reader in `04ef06d`. It cost **2,101,760 bytes on Windows**. All remaining changes together added another 64,000 bytes there. The full build validates both source and remapped shader words. The regular build checks verified imports, dependencies and font payloads on each platform.

### Playback

Both builds ran the same original 1280 × 720 Stress cartridge, SHA-256 `b89a050088a8086a2c3325e8e6a8bb65772e3d0ca7d4dd26aba18440d7037944`. The [benchmark script](tools/benchmark.py) warmed each build once, alternated their order over five rounds and took the median of each statistic. The windowed tests ran uncapped for five seconds on Windows and six on the physical 2 GB Pi 5. Each run excluded the initial two seconds of playback.

| Host | Original FPS | New FPS | Original frame p50 / p95 | New frame p50 / p95 |
| --- | ---: | ---: | ---: | ---: |
| Windows, RTX 5080 | 197.58 | **197.10** | 4.979 / 5.694 ms | 4.970 / 5.741 ms |
| Pi 5, V3D 7.1.10.2 | 46.79 | **46.68** | 21.266 / 21.849 ms | 21.274 / 21.935 ms |

Both FPS changes were under 0.3% and smaller than the run-to-run variation. Neither build reported audio underruns in these measured runs. The Pi reported no throttling.

An earlier run with another console session open on the Pi produced 24.08 FPS for the original and 23.89 FPS for the update, with occasional audio underruns. That session ended before both benchmarks were repeated on the idle device. The tables use the idle-device results.

### Headless playback

Each run presented 120 frames with matching first pictures on its host, nonzero audio, zero game errors and zero undeclared pipelines. Startup measures time to the first picture. The new report hashes just the first and last pictures. This reduces reporting work, so total elapsed time includes a change in measurement cost. Frame service time excludes host hashing.

| Host | Startup, original → new | Frame p50, original → new | Frame p95, original → new | Total, original → new |
| --- | ---: | ---: | ---: | ---: |
| Windows | 387 → 388 ms | 2.693 → 2.509 ms | 2.949 → 2.837 ms | 1.474 → 0.777 s |
| Linux under WSL | 429 → 442 ms | 55.744 → 55.874 ms | 59.215 → 60.372 ms | 7.813 → 7.234 s |
| Pi 5 | 264 → 264 ms | 13.829 → 14.213 ms | 14.319 → 14.411 ms | 2.282 → 1.972 s |

Linux under WSL used Mesa llvmpipe software rendering. Native Linux GPU performance remains unmeasured. The Pi's Mesa driver still logs a warning while probing a device path at startup in the restricted worker. All Pi benchmark reports identify V3D.

### Verification

- Windows and Linux under WSL each passed 123 active workspace tests and the separate production sandbox test. Two documentation tests were ignored on each host.
- All seven SDK examples passed on Windows, Linux and Pi 5. The checks also exercised compute, save isolation, changed builds under `--watch`, failed shutdown, timeout and family limits.
- Scripted Windows and Linux tests covered the animated starter, fixed timestamps, saving on close, oversized write recovery, repeated device-loss queries, separate developer saves, the sharing prompt, virtual keyboard reopening and console accessibility settings.
- Layout tests covered all nine translations at five scales in four viewports. The Windows shell was also inspected at 960 × 540 with 175% Russian text. The backup tests used temporary directories. Physical removable media, controller rumble and speaker output still need hands-on verification.

## Original size and optimization comparison at `04ef06d`

The original December 26, 2026 release used **-Os on all three hosts**. File sizes below are the stripped executable on disk, in decimal bytes. Each includes static SDL, the game worker, the complete offline launcher and all game APIs. Windows includes the static CRT and has **15,736,704 bytes** to spare under the 30,000,000-byte limit. The separate Windows packer is 1,632,768 bytes.

| Host | Selected -Os | -Oz | Experimental -O2 |
| --- | ---: | ---: | ---: |
| Windows x86-64-v3 | **14,263,296** | 13,395,456 | |
| Linux x86-64-v3 | **13,330,416** | 12,935,888 | |
| Pi 5 Cortex-A76 | **12,222,752** | 11,342,120 | 14,655,792 |

The initial static Windows ES test build was 34,146,816 bytes. Zeus 2 saves 19,883,520 bytes. The main saving came from removing the embedded East Asian font collection. The release contains one 283,978-byte lossless stream for the 569,208-byte Noto Sans Regular outline, a 115,153-byte logo and 20,009 bytes of translations. Menus rasterize text at runtime. There are no packaged font textures.

### Original uncapped playback

A physical Pi 5 with V3D 7.1.10.2 and Mesa 26.2.8 ran the same Stress cartridge as Windows with a GeForce RTX 5080 and driver 621.47. The cartridge draws 250 cubes in two passes at 1280 × 720, runs four worker threads, and plays 16 oscillators and an audio worklet. Settings and saves were temporary. Each build had one warm-up run, followed by five measured runs in rotating order. The player discarded the first two seconds of each windowed run. Each Windows run lasted five seconds, each Pi run six.

| Host | Flags | Median fps | Median frame interval | 95th percentile |
| --- | --- | ---: | ---: | ---: |
| Windows | **-Os** | **193.12** | 5.057 ms | 6.034 ms |
| Windows | -Oz | 154.37 | 6.418 ms | 7.221 ms |
| Pi 5 | **-Os** | **46.60** | 21.317 ms | 21.927 ms |
| Pi 5 | -Oz | 35.04 | 28.152 ms | 31.441 ms |
| Pi 5 | -O2 | 48.13 | 20.608 ms | 21.255 ms |

On the Pi, -O2 added 2,433,040 bytes (19.9%) and improved median frame rate by 1.53 fps (3.3%) over -Os. No measured playback run logged an audio underrun. The Pi reported no throttling before or after testing. Its Mesa driver printed a startup warning while probing an empty device path inside the restricted worker, then opened the allowed render device. The reported driver was V3D throughout.

### Original headless comparison

The same cartridge ran for 120 frames with one warm-up and five measured runs per build. Each row is the median of the five per-run statistics. Startup measures time from the worker launch request to the first picture. Elapsed time includes startup, frame hashing, IPC and shutdown. Frame service time measures the worker round trip, excluding host hashing and presentation. The report checks for matching first pictures on each host, all 120 pictures presented, nonzero audio, zero game errors and zero undeclared pipelines.

| Host | Flags | Startup | Elapsed | Frame p50 | Frame p95 |
| --- | --- | ---: | ---: | ---: | ---: |
| Windows | -Os | 482 ms | 1.735 s | 2.888 ms | 3.493 ms |
| Windows | -Oz | 527 ms | 1.647 s | 4.110 ms | 4.939 ms |
| Linux under WSL | -Os | 449 ms | 11.682 s | 83.858 ms | 122.169 ms |
| Linux under WSL | -Oz | 756 ms | 16.526 s | 115.617 ms | 188.371 ms |
| Pi 5 | -Os | 280 ms | 2.281 s | 13.909 ms | 14.131 ms |
| Pi 5 | -Oz | 292 ms | 3.426 s | 19.495 ms | 22.640 ms |
| Pi 5 | -O2 | 266 ms | 2.199 s | 13.222 ms | 13.640 ms |

Windows -Oz completed the headless batch sooner, while -Os had faster frame service and 25% higher uncapped playback fps. Linux used WSL and Mesa llvmpipe software rendering. Host load varied during that run, so the Linux timings have limited value for predicting native Linux GPU performance. For the -Oz comparison on Linux and Pi, GCC 11 built native dependencies with -Os because it rejected -Oz. The selected -Os builds use -Os throughout, including SDL and the Rust standard library.

### Original verification

The [build and benchmark instructions](README.md) reproduce the comparison. The Stress cartridge used for these runs has SHA-256 `b89a050088a8086a2c3325e8e6a8bb65772e3d0ca7d4dd26aba18440d7037944`.

- All 96 active workspace tests passed. Two documentation examples were marked ignored.
- All seven SDK examples ran on each host. All seven SDK shaders and four GPU test modules passed Vulkan 1.3 validation.
- The packer and player rejected 64-bit memory and table samples, a WASI socket import, WGSL and SPIR-V 1.3, 1.5 and 1.7.
- Windows imported only OS modules. The Linux and Pi executables linked SDL statically. The dependency checks covered the active player graph on each target.

## SVG Vector Graphics Co-Processor

Measured on 2026-12-28 on the `svg-vector` branch, with the [Ionwake example](sdk/examples/vectors/main.c). See [Vector graphics](sdk/README.md#vector-graphics) for the device.

### Player size

| Player | 0.1.0 | With the device | Change |
| --- | ---: | ---: | ---: |
| Windows x64, as released (packed) | 6,638,080 | 6,890,496 | +252,416 (3.8%) |
| Raspberry Pi 5, as released (packed) | 5,673,620 | 5,896,600 | +222,980 (3.9%) |
| Windows x64, `cargo build --release`, unpacked | 17,111,040 | 17,776,640 | +665,600 (3.9%) |

The first two rows compare `tools/build.py --out` with the sizes of the 0.1.0 release. The third compares two builds of the same checkout with and without the device. The Linux x64 player was not built. The compiler adds `usvg`, `tiny-skia-path`, `lyon_tessellation` and what they need. The eight shader binaries are 19 KB together.

### 720p on the Pi 5

2 GiB Raspberry Pi 5, Debian 13, Mesa 26.2.8, V3D 7.1.10.2, Wayland fullscreen on a 1920×1080 desktop at 59.96 Hz. The game draws 1280×720 and the console scales it. Each run is 30 s with `--fullscreen --seconds 30 --report`, after the report's 2 s warm-up, with a fresh `--data` folder for each cartridge.

| Scene | Run | FPS | Repeats | p50 gap ms | p95 ms | p99 ms | Longest gap ms | Render thread p50 ms | Scope µs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Arcade | 1 | 59.958 | 0 | 16.665 | 16.745 | 16.841 | 36.269 | 1.762 | 547 |
| Flight | 1 | 60.000 | 0 | 16.663 | 16.758 | 16.826 | 17.767 | 1.577 | 563 |
| Flight | 2 | 59.964 | 0 | 16.667 | 16.754 | 16.836 | 27.668 | 1.565 | 565 |
| Arcade | 2 | 59.993 | 0 | 16.666 | 16.747 | 16.824 | 17.580 | 1.737 | 539 |

Scope is the game's time to write the oscilloscope's SVG, have the console compile and upload it and queue its draw, every frame. Building the rest of the scene takes the game 0.13 ms in Arcade and 0.05 ms in Flight. Render thread time is the console's own count per picture, not GPU time. One more 30 s Arcade run before these recorded 3 repeats and one 87 ms gap, at 59.86 FPS.

### How much can change every frame

The lab moves identical filled triangles for 8 s per point: one compiled drawing drawn many times, immediate polygons, or a new SVG document with one path per triangle every frame.

| Triangles | Cached FPS | Cached render ms | Immediate FPS | Immediate render ms | Live SVG FPS | Live scene preparation ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 512 | | | | | 59.97 | 3.51 |
| 1024 | 59.97 | 0.88 | 59.80 | 2.87 | 59.97 | 5.60 |
| 2048 | | | 59.97 | 4.74 | 59.97 | 9.86 |
| 3072 | | | | | 59.48 | 14.92 |
| 4096 | 59.97 | 2.13 | 59.97 | 7.01 | 48.28 | 20.10 |
| 8192 | 59.97 | 3.52 | 59.97 | 13.63 | 23.37 | 42.40 |

The immediate run at 1,024 had one repeat and the live run at 3,072 had three. All others had none up to the point where live SVG misses the refresh. Immediate polygons are triangulated on the console's render thread, which is why their render time grows with the count. Live SVG at 3,072 triangles leaves under 2 ms of a 60 Hz frame. These match the sues figures taken at optimization level 2 (5.54, 10.29, 16.13 and 21.18 ms for 1,024 to 4,096), so level `s` costs nothing measurable here.

On Windows x64 with a GeForce RTX 5080, headless, the scope took 0.21 ms and a 1,024-triangle live document 3.2 ms.

## Sprite Co-Processor and the PixiJS layer

Measured on 2026-12-28 on the `pixi-sprites` branch, with the [Sprites example](sdk/examples/sprites/main.cpp) and [Drops](sdk/examples/pixi/main.cpp). See [PixiJS](sdk/README.md#pixijs).

### Player and game size

| Player | With the vector device | With sprites | Change |
| --- | ---: | ---: | ---: |
| Windows x64, as released (packed) | 6,890,496 | 6,898,176 | +7,680 |
| Raspberry Pi 5, as released (packed) | 5,896,600 | 5,903,216 | +6,616 |
| Windows x64, `cargo build --release`, unpacked | 17,776,640 | 17,808,384 | +31,744 |

The device is one pipeline family in the vector renderer and nine shader binaries of 13,760 bytes together. It adds no dependency. The PixiJS layer is in the game, not the player:

| Game | `main.wasm` | Of which code | Cartridge |
| --- | ---: | ---: | ---: |
| Drops, C++ | 561,781 | 105,423 | 205,244 |
| Drops, Rust | 232,348 | | |
| Sprites, C++ | 1,112,778 | 186,193 | 359,369 |
| Sprites, Rust | 328,045 | | |

Most of a C++ module is the debugging sections that `sdk/build.sh` keeps. The Sprites cartridge carries 103 KB of textures before its own compression.

### 720p on the Pi 5

"Plain" textures are declared `"srgb": false` in the manifest, as the example now ships. The same Pi 5 and settings as for the vector device above: fullscreen at 59.96 Hz, the game drawing 1280×720, a fresh `--data` folder for each run, 30 s for the first three rows and 10 s for the rest. Render thread time is the console's own count per picture, not GPU time.

| Run | FPS | Repeats | p95 gap ms | Longest gap ms | Render thread p50 ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| Drops (shapes, antialiased) | 59.993 | 0 | 16.748 | 22.579 | 0.697 |
| Sprites, 400 motes, plain textures | 59.993 | 0 | 16.754 | 19.529 | 0.778 |
| Sprites, 8,000 motes, plain textures | 59.994 | 0 | 16.762 | 24.822 | 2.615 |
| Sprites in Rust, 400 motes, sRGB textures | 59.976 | 0 | 16.744 | 19.762 | 0.818 |

An earlier 30 s run of Drops, started as another game was closing on the Pi, had 2 repeats.

### How many sprites

A mote is 48×48 pixels, alpha blended, and all of them overlap in the lower two thirds of the picture. "Objects" makes each mote a `Sprite` in the scene in place of a `Particle`. "Small" draws the particles at a quarter of the size, 12×12 pixels.

| Motes | Plain textures FPS | sRGB textures FPS | sRGB, objects FPS | sRGB, Rust FPS | sRGB, antialiased FPS | Small, sRGB FPS | Render thread p50 ms |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 2,000 | | 59.98 | 59.98 | | | | 1.21 |
| 5,000 | 59.98 | 59.98 | 59.98 | | 54.61 | | 1.97 |
| 6,500 | 59.98 | 52.49 | | | | | 2.26 |
| 8,000 | 59.86 | 45.78 | | | | | 2.68 |
| 10,000 | 58.23 | 38.44 | 36.41 | 38.19 | 32.57 | 59.86 | 3.21 |
| 20,000 | | 20.17 | 20.08 | 20.08 | | 59.98 | 4.83 |
| 40,000 | | 11.47 | | | | 54.51 | 8.27 |
| 80,000 | | | | | | 29.00 | 14.39 (small) |

- **The limit is pixels, not sprites.** 20,000 small motes hold 60 FPS where 20,000 full-size ones reach 20. At full size the V3D runs out near 8,000 motes, about 18 million blended pixels a picture, or 20 times the screen.
- **Declare sprite textures `"srgb": false`.** A texture declared sRGB is converted back for a plain target in every pixel, which costs over a third of the fill rate here: 60 FPS ends near 5,000 motes in place of 8,000. The picture is the same, since both blend in display space as PixiJS does.
- **Antialiasing costs fill rate too.** With `antialias` 5,000 motes fall to 54.6 FPS. 20,000 small ones still hold 59.98.
- **The scene costs the game little.** A `Sprite` object for every mote, or the Rust layer, changes the rate by about 2 FPS at 10,000 and nothing below the fill limit. The render thread column is for the sRGB particle runs. Past one batch of about 23,800 sprites the layer records further batches into the same picture.

## Direct glTF loading

On a 2 GB Pi 5 the skinned Automaton rig took **1.84 ms** to load from either GLB or split glTF. The GLB with a 1024 × 1024 PNG took **47.49 ms**. The player now decodes that PNG and generates the mip chain on the asset worker. The textured cartridge shrank by 69% and the worker's peak resident memory fell by about 10 MiB compared with the earlier offline conversion. Load textures before the first frame that needs them.

### Method

[benchmark-three.py](tools/benchmark-three.py) times the await of `GLTFLoader.loadAsync` after renderer initialization. That interval includes reading model resources, parsing, texture preparation and submitting uploads. `startup_ms` measures through receipt of the first picture, including the console's cartridge checks. The worker peak is the process high-water mark sampled every 12 ms over the full run, using Windows peak working set or Linux `VmHWM`. It includes the runtime, graphics driver and shared pages. It excludes the parent process and discrete GPU memory.

Each row uses six fresh release processes, headless at 1280 × 720, 100 frames at a fixed 16.666667 ms simulation step. The first launch is shown separately. Other columns are medians of the following five runs. Filesystem and driver caches were left intact. The earlier rows used the same example, camera and load timer with the pre-change player, SDK and offline model converter. Treat small startup and frame-time differences as run-to-run variation. Linux ran on Mesa software Vulkan in WSL on the same Ryzen 9 5900XT desktop as the Windows RTX 5080 tests. Pi 5 used V3D.

| System | Model | First load / startup (ms) | Load (ms) | Startup (ms) | Worker peak (KiB) | Frame p50 / p95 (µs) |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Pi 5 | Earlier rig | 1.63 / 760 | 1.54 | 479 | 77,056 | 4,035 / 5,618 |
| Pi 5 | GLB | 1.71 / 485 | 1.84 | 473 | 70,928 | 4,005 / 5,697 |
| Pi 5 | glTF + BIN | 1.57 / 484 | 1.84 | 480 | 70,848 | 3,988 / 6,064 |
| Pi 5 | Earlier textured | 18.22 / 482 | 19.47 | 499 | 88,656 | 4,018 / 5,606 |
| Pi 5 | Textured GLB | 48.04 / 530 | 47.49 | 525 | 78,304 | 3,808 / 5,249 |
| Windows | Earlier rig | 1.75 / 478 | 1.70 | 439 | 193,028 | 1,319 / 1,740 |
| Windows | GLB | 1.37 / 449 | 1.23 | 444 | 193,308 | 1,340 / 1,757 |
| Windows | glTF + BIN | 1.21 / 474 | 1.24 | 446 | 193,400 | 1,386 / 1,721 |
| Windows | Earlier textured | 14.58 / 444 | 13.10 | 508 | 199,884 | 1,507 / 1,957 |
| Windows | Textured GLB | 31.06 / 471 | 31.25 | 482 | 194,568 | 1,378 / 1,728 |
| Linux | Earlier rig | 2.27 / 943 | 1.46 | 754 | 163,860 | 12,360 / 17,885 |
| Linux | GLB | 5.25 / 626 | 5.57 | 533 | 166,044 | 8,905 / 13,875 |
| Linux | glTF + BIN | 5.44 / 532 | 5.40 | 533 | 162,712 | 8,866 / 13,389 |
| Linux | Earlier textured | 115.56 / 762 | 94.28 | 689 | 185,948 | 10,911 / 16,801 |
| Linux | Textured GLB | 120.26 / 680 | 110.72 | 644 | 178,168 | 9,223 / 14,168 |

The original GLB is 72,312 bytes. Its final picture matched the split model and earlier rig on each device. [The textured fixture](tests/three/fixtures.py) is 472,344 bytes. Its pixels changed with the sampler and sRGB mip fixes. The texture is synthetic and highly compressible. Other textures will have different compression ratios and decode costs.

| Model | Earlier cartridge (bytes) | Direct cartridge (bytes) | Model GPU allocation (bytes) |
| --- | ---: | ---: | ---: |
| GLB | 279,293 | 282,418 | 90,720 |
| glTF + BIN | — | 282,209 | 90,720 |
| Textured GLB | 1,003,037 | 312,352 | 5,683,124 |

These are whole C++ cartridges with the load timer, using the default Zstd level 1. An independent libzstd reader verified each frame checksum and recovered the original bytes.

| File in cartridge | Original (bytes) | Zstd frames (bytes) |
| --- | ---: | ---: |
| Rig GLB | 72,312 | 3,877 |
| Split rig glTF | 2,756 | 823 |
| Split rig BIN | 69,852 | 2,922 |
| Textured GLB | 472,344 | 33,810 |

GPU figures count 1,080 vertices at 80 bytes each, 1,080 32-bit indices and, where present, 5,592,404 bytes of RGBA8 mip levels. These payload sizes are unchanged by the storage format. They exclude render targets, transient frame buffers, alignment and driver overhead.

| Release player before UPX | Earlier (bytes) | Direct (bytes) |
| --- | ---: | ---: |
| Windows x64 | 18,725,888 | 19,521,536 |
| Linux x64 | 16,394,024 | 17,075,880 |
| Pi 5 arm64 | 14,356,568 | 14,967,936 |

### Reproducing the direct loads

Use a checkout with the WASI SDK and set `ZEUS_BIN` to the directory containing `zeus-cart`. Windows memory sampling requires `psutil`. To measure on a second device, copy the script and three cartridges to it and run only the second command with its player path. Add `--software-gpu` for a software Vulkan device.

```sh
python3 tools/benchmark-three.py --build target/bench-three
python3 tools/benchmark-three.py --prebuilt target/bench-three --player target/release/zeus2
```
