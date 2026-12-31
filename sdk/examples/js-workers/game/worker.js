import {level} from "./shared.js";
self.onmessage = ({data:{samples, payload}}) => {
    if (payload[0] !== level) throw Error("Invalid payload");
    Atomics.store(samples, 0, payload[0]);
    Atomics.notify(samples, 0);
    postMessage(level);
};
