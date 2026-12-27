# Security

## What Zeus 2 promises

A cartridge is untrusted. It is WASM32 and SPIR-V 1.6, compiled and checked before it runs, and it runs in a process of its own with no network, no files but its own cartridge and its player's saves for that game, and a fixed share of memory. A cartridge that reads another game's saves, another player's saves, any other file, the network, the clipboard or another process, or that makes Zeus 2 itself run code or crash, is a vulnerability.

A cartridge's shaders run on the GPU. A software Vulkan driver runs them as code in the cartridge's process instead, where a shader's mistake is that process's own. Zeus 2 refuses such a driver for games unless started with `--software-gpu` (or `ZEUS_SOFTWARE_GPU=1`), and the promises above then rest on the process's restrictions alone.

These are not:

- A cartridge that ends, hangs or slows its own game. The console's menu still opens and closes it.
- Anything that needs the files of the console's data folder, or an account on the computer. The family controls (PIN, age and time limits) are kept there and are for the children who use the console: whoever can change those files, or start Zeus 2 with another `--data` folder, can remove them.
- Memory on Linux held by a cartridge's process that has already been taken over. The console counts that process's own memory against the cartridge's limit, and not what it keeps in files that have no name.
- A cartridge given access to an earlier build's saves by the player ("share"), which may then replace them.

## Reporting

Please report a vulnerability privately, through **Security → Report a vulnerability** on the project's GitHub page, and not in a public issue. Say which version (`zeus2 --version`), the operating system and graphics driver, and give the cartridge or the steps that show it.

Only the latest release is fixed.
