// Run in a clean VS Code extension host via tools/check-developer.py.
const vscode = require("vscode");
const fs = require("node:fs");
const path = require("node:path");

exports.run = async function () {
    const { ZEUS_PLAYER, ZEUS_TEST_DIR, ZEUS_TEST_PORT } = process.env;
    const file = path.join(__dirname, "high.c");
    const source = fs.readFileSync(file, "utf8").split("\n");
    const line = source.findIndex(s => s.includes("source breakpoint"));
    const api = await vscode.extensions.getExtension("zeus2.zeus2-debug").activate();
    const location = new vscode.Location(vscode.Uri.file(file), new vscode.Position(line, 0));
    const bp = new vscode.SourceBreakpoint(location);
    vscode.debug.addBreakpoints([bp]);

    let pass, fail, inspected = false;
    const result = new Promise((resolve, reject) => { pass = resolve; fail = reject; });
    const timeout = setTimeout(() => fail(Error("Timed out waiting for the wasm64 breakpoint")), 45000);
    const ended = vscode.debug.onDidTerminateDebugSession(session => {
        if (session.type !== "zeus2") return;
        if (inspected) pass();
        else fail(Error("Debug session ended before memory inspection"));
    });
    const tracker = vscode.debug.registerDebugAdapterTrackerFactory("zeus2", {
        createDebugAdapterTracker(session) {
            return {
                async onDidSendMessage(message) {
                    if (message.event !== "stopped") return;
                    const { reason, threadId } = message.body;
                    try {
                        if (reason !== "entry") {
                            if (reason !== "breakpoint") throw Error("Unexpected stop " + reason);
                            const memoryReference = threadId + ":0x100000008";
                            const page = await session.customRequest("readMemory", { memoryReference, count: 4 });
                            const text = api.memoryPage(Buffer.from(page.data, "base64"), BigInt(page.address));
                            if (!text.includes("0000000100000008  78 56 34 12")) throw Error(text);
                            await session.customRequest("writeMemory", { memoryReference, data: "AAAAAA==" });
                            inspected = true;
                        }
                        await session.customRequest("continue", { threadId });
                    } catch (e) { fail(e); }
                }
            };
        }
    });
    try {
        const started = await vscode.debug.startDebugging(undefined, {
            name: "Zeus 2 wasm64 test", type: "zeus2", request: "launch",
            port: Number(ZEUS_TEST_PORT), player: ZEUS_PLAYER,
            cartridge: path.join(ZEUS_TEST_DIR, "high.zcart"),
            args: ["--data", path.join(ZEUS_TEST_DIR, "editor-data"), "--headless"]
        });
        if (!started) throw Error("Launch failed");
        await result;
        fs.writeFileSync(path.join(ZEUS_TEST_DIR, "editor-passed"), "ok");
    } finally {
        clearTimeout(timeout);
        ended.dispose();
        tracker.dispose();
        vscode.debug.removeBreakpoints([bp]);
    }
};
