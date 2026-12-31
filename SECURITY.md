# Security

## What Zeus 2 promises

A cartridge is untrusted. It contains wasm32, wasm64 or JavaScript and may declare SPIR-V 1.6 shaders. It runs in a process of its own with no network, no files but its own cartridge and its player's saves for that game, and a fixed share of memory. A cartridge that reads another game's saves, another player's saves, any other file, the network, the clipboard or another process, or that makes Zeus 2 itself run code or crash, is a vulnerability.

A cartridge's shaders run on the GPU. A software Vulkan driver runs them as code in the cartridge's process instead, where a shader's mistake is that process's own. Zeus 2 refuses such a driver for games unless started with `--software-gpu` (or `ZEUS_SOFTWARE_GPU=1`), and the promises above then rest on the process's restrictions alone.

## Where the checks run

The console copies the selected file into a private snapshot, hashes the bytes itself and passes a read-only file to a restricted process. If the launcher or the worker cannot establish isolation, the cartridge fails to open. Listing a cartridge and decoding its cover use an inspection process with no save, input, audio or image channels. Windows blocks dynamic code in that process after executable startup. Linux omits driver mounts and render devices, denies opening files and blocks new executable mappings there.

A live preview runs cartridge code with the same restrictions as play. Windows uses a low-privilege AppContainer and a job with a single process. Linux uses namespaces, a private filesystem, dropped capabilities and a syscall filter. The playback worker needs access to the system's graphics stack. It also needs executable mappings for V8. The player requires the V8 sandbox. The packer and worker check Wasm imports, signatures and memory widths. The runtime validates host bindings again at link time. A JavaScript entry can resolve declared cartridge modules, start declared Worker and AudioWorklet files, and load declared Wasm helpers. V8 refuses direct compilation of arbitrary Wasm bytes in JavaScript. Shader submissions must match predeclared SPIR-V bytes.

Each Turbo rank owns its isolate. Workers use structured messages and can share buffers within an ordinary cartridge. Rank memories, Wasm growth, device allocations, queued messages and shared buffers draw on one cartridge budget. JS heap and external memory accounting is sampled at microtask checkpoints. The OS worker remains the isolation boundary.

The console treats every worker reply as untrusted, even after startup. It validates metadata, frame order, pixel lengths, audio batches and device commands. The save broker accepts a bounded operation header and a separate byte stream only for writes. The console selects the save location. A preview writes to a private overlay. Only a console-authorized takeover can activate the real save store, once per preview. A protocol failure ends the session. Normal shutdown gives the game time to save.

## Shared pictures

The console creates a ring of four dedicated RGBA8 Vulkan images, clears them, and exports them to the worker. The worker checks that the console's device and driver identifiers match its own. Windows duplicates handles into the worker. Linux passes descriptors over a private one-way socket. The console never imports a worker-supplied handle or waits on a worker-supplied GPU fence. A frame identifies a ring generation and a slot. The console rejects unknown generations, retired images and reuse of the image still on screen.

The console charges every exported allocation for the lifetime of the session. Each session can receive up to 32 rings. The total allocation limit is the smaller of 512 MiB and one quarter of the worker memory limit. If sharing is unavailable or the budget runs out, the player can continue by copying pixels. Use `--copy` to disable image sharing from the start. This still uses GPU acceleration.

The operating system and GPU driver remain part of the security boundary. A compromised worker with an exported image could race the console's access to its pixels or disrupt graphics work. The protocol cannot guarantee the contents of a shared image or protect against a driver defect. Please report any effect on the console or other processes.

## Scope limits

- A cartridge that ends, hangs or slows its own game. The console's menu still opens and closes it.
- Anything that needs the files of the console's data folder, or an account on the computer. The family controls (PIN, age and time limits) are kept there and are for the children who use the console: whoever can change those files, or start Zeus 2 with another `--data` folder, can remove them.
- Memory on Linux held by a cartridge's process that has already been taken over. The console counts that process's own memory against the cartridge's limit, and not what it keeps in files that have no name.
- A cartridge given access to an earlier build's saves by the player ("share"), which may then replace them.

## Reporting

Please report a vulnerability privately, through **Security → Report a vulnerability** on the project's GitHub page, and not in a public issue. Say which version (`zeus2 --version`), the operating system and graphics driver, and give the cartridge or the steps that show it.

Only the latest release is fixed.
