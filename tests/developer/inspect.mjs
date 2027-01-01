// Exercise the V8 inspector through the launcher's loopback bridge. Node 22+.
import assert from "node:assert/strict";
import {setTimeout as delay} from "node:timers/promises";

const address = "127.0.0.1:" + Number(process.argv[2]);
const list = await fetch("http://" + address + "/json/list", {redirect: "error"});
assert.ok(list.ok);
const [game] = await list.json();
assert.equal(game.webSocketDebuggerUrl, "ws://" + address + "/zeus");

const client = new WebSocket(game.webSocketDebuggerUrl);
const send = (id, method, params = {}) => client.send(JSON.stringify({id, method, params}));
try {
    await new Promise((resolve, reject) => {
        client.onopen = () => {
            send(1, "Runtime.enable");
            send(2, "Debugger.enable");
            send(3, "Runtime.runIfWaitingForDebugger");
        };
        client.onmessage = event => {
            const message = JSON.parse(event.data);
            if (message.error) reject(Error(message.error.message));
            if (message.method === "Debugger.paused") {
                send(4, "Runtime.evaluate", {expression: "2 + 2"});
            }
            if (message.id === 4) resolve(message.result?.result?.value);
        };
        client.onclose = () => reject(Error("Inspector disconnected during evaluation"));
        client.onerror = () => reject(Error("Inspector socket failed"));
    }).then(value => assert.equal(value, 4));
    // Hold for longer than the player's active play limit, then detach
    // while stopped. Disconnecting must release the game clock and CPU.
    await delay(600);
} finally {
    client.close();
}
