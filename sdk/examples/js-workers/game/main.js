import {level} from "./shared.js";

const worker = new Worker(new URL("worker.js", import.meta.url), {type:"module"});
const samples = new Int32Array(new SharedArrayBuffer(4));
const payload = new Uint8Array([level]);
const notified = Atomics.waitAsync(samples, 0, 0, 2000);
const result = new Promise(resolve => worker.onmessage = e => resolve(e.data));
worker.postMessage({samples, payload}, [payload.buffer]);
if (await notified.value !== "ok" || payload.byteLength || await result !== level || Atomics.load(samples, 0) !== level)
    throw Error("Worker transfer failed");
worker.terminate();
console.log("Worker transfer OK");

const audio = new AudioContext();
await audio.audioWorklet.addModule("level.js");
const node = new AudioWorkletNode(audio, "level", {
    numberOfInputs:0, numberOfOutputs:1, outputChannelCount:[2],
    processorOptions:{samples}
});
node.onprocessorerror = e => { throw Error(e.message); };
node.port.onmessage = e => console.log("Worklet running", e.data);
node.connect(audio.destination);
await audio.resume();
