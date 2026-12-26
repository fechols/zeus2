# Zeus 2 release review

December 26, 2026 · 0.1.0 · `codex/release-review` integrated with `master` at `56ada05`

**All three targets passed the automated release checks.** Keep final sign-off pending the separate ARM64 store and audio worklet checks below. The packed Pi 5 release ran on 2 GB hardware with V3D acceleration. The [build sizes and Stress measurements](MEASUREMENTS.md#release-review-december-26-2026) include the hardware results.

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

## Remaining release checks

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
