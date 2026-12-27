# Zeus 2 release measurements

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
