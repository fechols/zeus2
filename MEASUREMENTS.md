# Zeus 2 release measurements

The December 26, 2026 release uses **-Os on all three hosts**. File sizes below are the stripped executable on disk, in decimal bytes. Each includes static SDL, the game worker, the complete offline launcher and all game APIs. Windows includes the static CRT and has **15,736,704 bytes** to spare under the 30,000,000-byte limit. The separate Windows packer is 1,632,768 bytes.

| Host | Selected -Os | -Oz | Experimental -O2 |
| --- | ---: | ---: | ---: |
| Windows x86-64-v3 | **14,263,296** | 13,395,456 | |
| Linux x86-64-v3 | **13,330,416** | 12,935,888 | |
| Pi 5 Cortex-A76 | **12,222,752** | 11,342,120 | 14,655,792 |

The initial static Windows ES test build was 34,146,816 bytes. Zeus 2 saves 19,883,520 bytes. The main saving came from removing the embedded East Asian font collection. The release contains one 283,978-byte lossless stream for the 569,208-byte Noto Sans Regular outline, a 115,153-byte logo and 20,009 bytes of translations. Menus rasterize text at runtime. There are no packaged font textures.

## Uncapped playback

A physical Pi 5 with V3D 7.1.10.2 and Mesa 26.2.8 ran the same Stress cartridge as Windows with a GeForce RTX 5080 and driver 621.47. The cartridge draws 250 cubes in two passes at 1280 × 720, runs four worker threads, and plays 16 oscillators and an audio worklet. Settings and saves were temporary. Each build had one warm-up run, followed by five measured runs in rotating order. The player discarded the first two seconds of each windowed run. Each Windows run lasted five seconds, each Pi run six.

| Host | Flags | Median fps | Median frame interval | 95th percentile |
| --- | --- | ---: | ---: | ---: |
| Windows | **-Os** | **193.12** | 5.057 ms | 6.034 ms |
| Windows | -Oz | 154.37 | 6.418 ms | 7.221 ms |
| Pi 5 | **-Os** | **46.60** | 21.317 ms | 21.927 ms |
| Pi 5 | -Oz | 35.04 | 28.152 ms | 31.441 ms |
| Pi 5 | -O2 | 48.13 | 20.608 ms | 21.255 ms |

On the Pi, -O2 added 2,433,040 bytes (19.9%) and improved median frame rate by 1.53 fps (3.3%) over -Os. No measured playback run logged an audio underrun. The Pi reported no throttling before or after testing. Its Mesa driver printed a startup warning while probing an empty device path inside the restricted worker, then opened the allowed render device. The reported driver was V3D throughout.

## Headless comparison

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

## Verification

The [build and benchmark instructions](README.md) reproduce the comparison. The Stress cartridge used for these runs has SHA-256 `b89a050088a8086a2c3325e8e6a8bb65772e3d0ca7d4dd26aba18440d7037944`.

- All 96 active workspace tests passed. Two documentation examples were marked ignored.
- All seven SDK examples ran on each host. All seven SDK shaders and four GPU test modules passed Vulkan 1.3 validation.
- The packer and player rejected 64-bit memory and table samples, a WASI socket import, WGSL and SPIR-V 1.3, 1.5 and 1.7.
- Windows imported only OS modules. The Linux and Pi executables linked SDL statically. The dependency checks covered the active player graph on each target.
