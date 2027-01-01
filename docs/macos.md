# Zeus 2 on macOS

Use an Apple silicon Mac with macOS 27 and Xcode 27 or newer. See the [setup instructions](../README.md#apple-silicon-macos) and [worker isolation model](../SECURITY.md#macos-27-on-apple-silicon).

## Local builds

Run `sh tools/macos.sh build` in the checkout. The distribution build compiles the player, cartridge packer and their dependencies with `-Os` for Apple M1. It rebuilds the Rust standard library and caches sandboxed V8 and its bindings. [The Vulkan build](../tools/macos_runtime.py) checks the SHA-256 hashes of the Vulkan loader, MoltenVK and their dependency sources, audits the CMake compiler commands and caches the arm64 libraries, driver manifest and licenses under `~/.cache/zeus2` or `ZEUS_BUILD_CACHE`. Changes to its source pins, Xcode, the SDK, Clang or CMake invalidate that cache.

The [sandboxed V8 release](https://github.com/fechols/zeus2/releases/tag/v8-158.1.0-os-v1) includes an Apple M1 archive and matching Rust bindings. A source build initializes PartitionAlloc's address space before V8 checks the low-address guard region. The standalone probe links CoreFoundation and Security for PartitionAlloc's JIT entitlement checks. Both the probe and the player require `--sandbox-prohibit-insecure-mode`.

To check the unsigned components separately, run `python3 tools/macos_runtime.py`, `python3 tools/build.py --no-bundle` and `python3 tools/build.py --cart` on the Mac.

The assembly step builds two hosts in `target/release`, embeds the loader, MoltenVK and notices, signs the nested code from the inside out and checks the bundle seals. It uses an Apple Development identity. Set `ZEUS_SIGN_IDENTITY` to its SHA-1 fingerprint if more than one matches.

| Component | Role and authority |
| --- | --- |
| `Zeus 2.app` | Sandboxed Finder app with document and folder selection. No JIT. |
| `Zeus 2 CLI.app` | Terminal host with normal caller file access. No JIT. Use `zeus2` beside it. |
| `Inspect.xpc` | Sandboxed serial inspector. No bundled GPU driver or JIT. |
| `Play.xpc` and `Next.xpc` | Two single-job sandboxed playback services for preview handoff. Only these have the JIT entitlement. See [V8 and signing](../SECURITY.md). |
| `zeus-cart` | Standalone developer tool for packing cartridges and working with the SDK. |

The two hosts have separate service identifiers. macOS manages caches for each identity. Switching roles, rebuilding, a driver update or cache eviction can cause another cold start. Zeus never computes a system cache path, reads the cache, resets it or uses private Metal functions. The performance test measures pipeline time and first picture directly.

Use **File → Add Games Folder** for the shelf and **Add Backup Folder** to enable a destination for backup and restore. The latter writes under a `Zeus 2` subdirectory. The Finder app uses [app-scoped bookmarks](https://developer.apple.com/documentation/security/accessing-files-from-the-macos-app-sandbox) and releases restored scopes on shutdown. After forgetting folders, quit to release any access used by outstanding work.

**Import Previous Library** is available from the shelf before playing in a new console. Choose the old Zeus 2 data directory. The app takes a shared lock if the previous library has a lock file, copies the settings before upgrading, validates each save catalog and referenced blob, and copies screenshots. Import publishes the staged directory by rename, leaves the source unchanged and closes the app. On relaunch add the game folders again. The CLI continues to use the old data location unless you select `--data`.

## Checks

| Command after setup | Coverage |
| --- | --- |
| `sh tools/macos.sh test` | Workspace, signed isolation, examples, native Finder and terminal key and pointer input, previews, save handling, SDKs, audio, video and shared display. |
| `sh tools/macos.sh scenarios` | After building, stage the sibling Chopper 2 checkout and run physics, audio, integration, smoke and CPU-rank tests. |
| `sh tools/macos.sh startup` | Use the staged game in five fresh windowed player processes with one fresh Zeus profile. Records under `target/macos/startup.*`. |
| `sh tools/macos.sh benchmark` | Run the last staged game for 82 seconds fullscreen and apply its own strict 60 FPS checks plus IOSurface and CoreAudio assertions. |
| `sh tools/macos.sh all` | Build, audit, run the player tests, stage Chopper 2 and finish with the strict benchmark. |
| `sh tools/macos.sh audit` | Build, check the SDK declarations, verify both hosts and their nested code and inspect linked imports. |

Run the desktop checks in an unlocked local session. Keep the game in front on a 60 Hz display with room for 1920×1080. A locked display can prevent mode changes and input delivery.

The strict flight uses `--fullscreen-1080p --seconds 82`. Zeus sets a maximum window content size through SDL and waits for the fullscreen transition. AppKit centers the drawable on a larger screen. On a desktop with a different aspect ratio, the physical display stays in its desktop mode. The game’s checker still requires fullscreen, an actual 1920×1080 drawable and 59–61 Hz. Ordinary `--fullscreen` runs use the whole drawable, including timed runs. The JSON report gives the SDL desktop mode in `desktop_mode`, the drawable in `output`, the cartridge surface in `picture` and the final drawn rectangle in `viewport` as `[x, y, width, height]` in output pixels.

For a separate ultrawide measurement on a 3440 × 1440 desktop at 60 Hz, use the staged cartridge in the following commands. Verify that the report shows fullscreen at 60 Hz, an output of `[3440, 1440]` and a viewport of `[0, 0, 3440, 1440]`. The game log should show `scene 1720x720`. The game’s `--desktop` switch leaves the simulation, audio and frame-rate checks in place and skips its 1080p display requirement.

```sh
game=$(cat target/macos/last-game)
out=$(mktemp -d "$PWD/target/macos/native.XXXXXXXX")
target/release/zeus2 "$game/build-zeus2/chopper2.zcart" --fullscreen --seconds 82 \
    --data "$out/data" --report "$out/flight.json" >"$out/flight.out" 2>"$out/flight.log"
python3 "$game/zeus2/check.py" measure "$out/flight.json" --fps 60 --desktop
```

A launch measurement or headless test cannot replace the strict flight. Before publishing, test Finder double-click, drag and drop, folder access across relaunch, a disconnected backup volume, and migration from a disposable copy of a real library.

## Compatibility audit

The `macos-sdk` CI job uses GitHub’s [`xcode-27` arm64 runner](https://github.com/actions/runner-images#available-images) for SDK compilation and the Rust deprecation check. Run the signed and interactive checks locally.

The Mac bridges fail compilation on deprecated declarations and unguarded availability. The audit checks the arm64 binaries, deployment metadata, runtime signatures, exact entitlements, absence of external library links and the relative ICD manifest. It compares imported C names with declarations from the active SDK. This catches direct imports covered by the selected headers. It cannot see every Objective-C selector, dynamically resolved function or code path in third-party libraries.

| Owner | Remaining work or follow-up |
| --- | --- |
| Zeus | Removed the unsupported custom sandbox, bootstrap rendezvous, cache policy and Darwin spawn code. The current build uses XPC peer requirements, IOSurface XPC objects, Foundation volume discovery, scoped bookmarks and `diskutil image`. |
| SDL 3.4.22 | The process backend is disabled. Eleven linked symbols remain for display modes and timing, filename pasteboard types and old UTI conversion. Review SDL updates for Cocoa display and drag-and-drop replacements. Retest refresh selection, resizing, drops and input. |
| MoltenVK 1.4.2 | The distributed dylib imports `kIOSurfaceIsGlobal`, `mktemp` and `sprintf`. Zeus shares private IOSurfaces by capability. Re-audit on driver updates and rerun graphics, cache and timing checks. |
| Windows and Linux | The CI jobs check workspace Rust deprecations and run the platform tests. Recheck native imports in `tools/build.py` and the platform sandboxes on those hosts before release. |
| Raspberry Pi 5 | Keep the Linux arm64 native build and hardware flight checks separate. A Mac run cannot certify the Pi display, audio, input or performance. |

The explicit third-party lists are in `tools/audit-macos.py`. Unexpected names fail the audit. Remove entries when upstream removes those imports. After changing SDL build inputs in an existing checkout, rebuild that dependency with `cargo clean --release -p sdl3-sys` and `cargo clean --profile checks -p sdl3-sys` if Cargo reused the previous CMake configuration.

## Distribution

`sh tools/macos.sh package` builds local development artifacts in `target/macos/local`. The DMG contains the Finder app and an Applications link. The developer ZIP includes the separate CLI app, its launcher, packer, SDK and notices. Keep the ZIP contents together when extracting. Local packaging performs no notarization.

For a public build use a **Developer ID Application** identity with private key, a stored `notarytool` keychain profile, and the full acceptance results for the source being shipped. Keep the corresponding source and license files with the release. Follow [Apple’s notarization workflow](https://developer.apple.com/documentation/security/customizing-the-notarization-workflow).

`ZEUS_NOTARY_PROFILE=profile-name sh tools/macos.sh release` signs with secure timestamps and **submits artifacts to Apple**. It staples and validates the apps, rebuilds the developer ZIP, then signs, notarizes, staples and verifies the DMG. The release directory is `target/macos/distribution`. A ZIP cannot itself be stapled. Test both downloads on a clean Mac with Gatekeeper before publication. This command does not publish a GitHub release.
