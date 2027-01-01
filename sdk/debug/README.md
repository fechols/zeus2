# Zeus 2 for VS Code

The extension connects VS Code to the Debug Adapter Protocol endpoint in the player. It has no npm dependencies. Copy the `debug` directory to `~/.vscode/extensions/zeus2.zeus2-debug-0.1.0` and reload VS Code. For a development session you can also run `code --extensionDevelopmentPath="/absolute/path/to/sdk/debug" .`.

[Build a cartridge with symbols](../development.md#debug-a-game) and open the source folder. A minimal `.vscode/launch.json` for a Rust project looks like this.

```json
{
    "version": "0.2.0",
    "configurations": [
        {
            "type": "zeus2",
            "request": "launch",
            "name": "Debug cartridge",
            "player": "zeus2",
            "cartridge": "${workspaceFolder}/.zeus/game.zcart",
            "symbols": "${workspaceFolder}/.zeus/game.debug.wasm",
            "port": 4711
        }
    ]
}
```

Set `player` to an absolute path if it is outside PATH. For a C or C++ project change the cartridge and symbol paths to your build outputs. Start debugging with F5. For a running `zeus2 game.zcart --dap --dap-wait` use an attach configuration with `"type": "zeus2"`, `"request": "attach"`, a name and the same port.

Set source breakpoints, continue, pause, step and inspect the call stack. Locals are shown as numbered Wasm slots. While stopped, run **Zeus 2: Inspect Memory** in the command palette. Enter a decimal or hexadecimal address such as `0x100000008`. Prefix it with a one-based thread number to choose a memory, for example `2:0x100000008`. The read-only viewer pages through 256 bytes at a time. Use **Zeus 2: Watch Memory Writes** to stop on a write to one byte. Leave the address blank to clear the watch.

Other editors can connect directly to `127.0.0.1:4711` using standard DAP framing. Memory references are strings, preserving the full address of a wasm64 memory. Requests for `readMemory` and `writeMemory` are limited to 1 MiB each. Data breakpoints accept a numeric address string as `dataId`, access types `read`, `write` or `readWrite`, and an optional `bytes` count. A watch applies to the same address across ranks. The cartridge can only access memory it has grown.
