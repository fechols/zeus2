# Security

## What Zeus 2 promises

A cartridge is untrusted. It contains wasm32, wasm64 or JavaScript and may declare SPIR-V 1.6 shaders. It runs in a process of its own with no network, no files but its own cartridge and its player's saves for that game, and a fixed share of memory. A cartridge that reads another game's saves, another player's saves, any other file, the network, the clipboard or another process, or that makes Zeus 2 itself run code or crash, is a vulnerability.

A cartridge's shaders run on the GPU. A software Vulkan driver runs them as code in the cartridge's process instead, where a shader's mistake is that process's own. Zeus 2 refuses such a driver for games unless started with `--software-gpu` (or `ZEUS_SOFTWARE_GPU=1`), and the promises above then rest on the process's restrictions alone.

## Where the checks run

The console copies the selected file into a private snapshot, hashes the bytes itself and passes a read-only file to a restricted process. If the launcher or the worker cannot establish isolation, the cartridge fails to open. Listing a cartridge and decoding its cover use an inspection process with no save, input, audio or image channels. Windows blocks dynamic code in that process after executable startup. Linux omits driver mounts and render devices, denies opening files and blocks new executable mappings there.

A live preview runs cartridge code with the same restrictions as play. Windows uses a low-privilege AppContainer and a job with a single process. Linux uses namespaces, a private filesystem, dropped capabilities and a syscall filter. The playback worker needs access to the system's graphics stack. It also needs executable mappings for V8. The player requires the V8 sandbox. The packer and worker check Wasm imports, signatures and memory widths. The runtime validates host bindings again at link time. A JavaScript entry can resolve declared cartridge modules, start declared Worker and AudioWorklet files, and load declared Wasm helpers. V8 refuses direct compilation of arbitrary Wasm bytes in JavaScript. Shader submissions must match predeclared SPIR-V bytes.

Each Turbo rank owns its isolate. Workers use structured messages and can share buffers within an ordinary cartridge. Rank memories, Wasm growth, device allocations, queued messages and shared buffers draw on one cartridge budget. JS heap and external memory accounting is sampled at microtask checkpoints. The OS worker remains the isolation boundary.

### macOS 27 on Apple silicon

The Finder app runs in App Sandbox. It gets user-selected read/write access and app-scoped bookmarks. Game folder bookmarks are read-only. A selected backup folder needs write access. The terminal host retains normal filesystem access for scripts and tests. Neither host runs cartridge code or has a JIT entitlement.

Both hosts use signed App Sandbox XPC services. Each end requires the peer's signing identifier and its own signing team. A service checks its sandbox entitlement before accepting work. The host passes a read-only snapshot descriptor and a fixed set of pipes. The service gets no game path, user bookmarks or network entitlement. A serial inspector can serve successive metadata requests and has no JIT entitlement or bundled graphics loader. Two playback services let a preview retire while its replacement starts. A playback process takes one job and exits on disconnect. There is no command-line worker or fallback to execution in a host.

App Sandbox permits more native activity than the old custom policy. A service has a writable container, system resources and OS-managed caches. A native compromise could leave data for later sessions of that service or spawn processes subject to the sandbox. The OS alone does not isolate successive cartridges using the same service identity. The cartridge interface exposes no native filesystem, networking or process creation. The save broker, bounded IPC, WASM checks and graphics validation remain essential.

Only the two sandboxed playback services have the hardened runtime’s `cs.allow-jit` entitlement. V8 uses `pthread_jit_write_protect_np` to control JIT page access per thread on Apple silicon. The previous compiler used an allowlisted callback. [Apple documents](https://developer.apple.com/documentation/apple-silicon/porting-just-in-time-compilers-to-apple-silicon) that the callback allowlist entitlement prevents V8’s API from being used. The hosts and inspector receive no JIT entitlement. No component opts out of library validation or allows arbitrary unsigned executable memory.

macOS schedules Turbo ranks using thread quality of service. A service watchdog samples physical footprint every 40 ms and exits above the 80% RAM budget. Sparse reservations do not count as committed memory. Sampling allows transient overshoot. This is an in-process resource check, so it cannot contain a compromised native process. The console independently enforces opening and shutdown deadlines.

### Broker validation

The console treats every worker reply as untrusted, even after startup. It validates metadata, frame order, pixel lengths, audio batches and device commands. The save broker accepts a bounded operation header and a separate byte stream only for writes. The console selects the save location. A preview writes to a private overlay. Only a console-authorized takeover can activate the real save store, once per preview. A protocol failure ends the session. Normal shutdown gives the game time to save.

### Physics

Rapier runs in the cartridge worker process. Submissions copy bounded
command and geometry arrays. Native worlds and tickets are scoped to
the guest address space and dimension. Contact callbacks run in a
separate isolate with a 100 ms response deadline. JS callbacks use a
declared module without the device bootstrap. WASM callbacks share guest
memory and have access to the contact transport only. World reservations
estimate solver storage. Dense collision sets can use more native memory.

## Shared pictures

The console creates a ring of four dedicated RGBA8 Vulkan images, clears them, and exports them to the worker. The worker checks that the console's device and driver identifiers match its own. Windows duplicates handles into the worker. Linux passes descriptors over a private one-way socket. On macOS the console sends private IOSurfaces as XPC objects over the authenticated connection. The worker checks ring generation, dimensions, format, row stride and allocation size before importing the images through `VK_EXT_metal_objects`. Each process finishes its own GPU submission before handing off a slot. The console never imports a worker-supplied handle or waits on a worker-supplied GPU fence. A frame identifies a ring generation and a slot. The console rejects unknown generations, retired images and reuse of the image still on screen.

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
