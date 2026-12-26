# Changes

## 0.1.0

The first release: an offline console for Windows, Linux and Raspberry Pi 5 that plays version 3 `.zcart` cartridges (WASM32, SPIR-V 1.6, WebGPU, Web Audio), each in a process of its own.

What changed since the last development build:

### For players

- Closing Zeus 2, removing a player and backing up, restoring, recovering or deleting saves each ask first. A backup or restore names the day of the copy it replaces.
- A wrong PIN says so. A new PIN is 4 to 12 digits and typed twice; after five wrong tries each further try waits, from 30 seconds to an hour.
- With a PIN set, the shelf still lets a player switch to a profile that is no less restricted.
- Button hints name the buttons of the controller in use (Xbox, PlayStation, Nintendo) or the keys.
- "Fullscreen windowed" keeps the desktop's resolution and scales the game to fit. F11 and Alt+Enter switch between a window and whichever fullscreen was used last.
- Saves that a delete, restore or recovery replaced can be brought back once. A game that stops says why.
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
- Only one console runs on a library. Setting the clock back does not give a second day of play time.
- A cartridge's title and descriptions are limited in length and may not contain control or direction-changing characters.
- `random_get` fills requests of any length.
- Raspberry Pi: compiled code is flushed from the instruction cache before it runs.

### For developers

- `tools/build.py --out` packs release players with UPX 5.3.1 on Windows, Linux and Pi 5. Use `--no-upx` for an unpacked copy. The SDK tool stays unpacked.
- `zeus-cart --help` and `--version`; errors name the file; a packed cartridge is readable by everyone on Linux; `.DS_Store`, `Thumbs.db` and `desktop.ini` are not packed.
- `sdk/build.sh` works from a path with spaces, finds the WASI SDK on macOS and arm64 hosts, and says when it is missing.
- `zeus2 --version` and `--help`.
- `tools/build.py --out` writes `THIRD-PARTY.txt` with the licences of everything compiled in, and with `--cart` stages the SDK.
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
