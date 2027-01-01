# JavaScript cartridges

Use a matching Zeus 2 player and SDK. Create a cartridge and run it with live reload from the directory that contains your project.

```sh
zeus-cart new --lang js mygame
zeus-cart dev mygame
```

Edit `mygame/game/main.js`. The starter draws a moving vector on a WebGPU surface. For a standalone build, run `zeus-cart pack mygame/game -o mygame.zcart`. The output is an ordinary ZCART3 cartridge. No Node installation, browser or development server is needed.

## Entry points

The entry is an ES module. It can use top-level `await`. This example declares the files that can execute in the cartridge.

```json
{
  "version": 3,
  "id": "org.example.level",
  "title": "Level",
  "age": 0,
  "kind": "js",
  "entry": "main.js",
  "modules": ["shared.js"],
  "workers": ["worker.js"],
  "audioWorklets": ["level.js"],
  "physicsWorklets": ["contact.js"],
  "wasmHelpers": ["filters.wasm", "geometry64.wasm"]
}
```

All paths in the manifest are relative to the game directory. Omit unused arrays. Each script has one role. Use UTF-8 `.js` or `.mjs` files. Static imports resolve `./` relative to the importing module or `cart:///` from the cartridge root. Put common imports in `modules`. Each Worker and processor has its own module state. Bundle external dependencies into local files before packing.

## What the engine provides

- Use `requestAnimationFrame`, timers, promises, `performance.now()` and `console.log`. Register keyboard, pointer, wheel, gamepad, resize and page lifecycle listeners on `globalThis`. Read controllers with `navigator.getGamepads()`. For a fixed-rate simulation, drain `Zeus.readInputTick()` until it returns `null`. Each tick has a BigInt sequence, timestamp, gamepads, motion readings and events.
- Load local assets with `await fetch("path")` and call `text()`, `json()` or `arrayBuffer()` on the response. Use `Zeus.fetchRange(path, offset, count)` to read a byte range. Network URLs are refused. Use `Zeus.saves.write("score", "42")`, `Zeus.saves.read("score")` and `Zeus.saves.remove("score")` for private saves. Reads return a byte array. Submit final saves during `pagehide`.
- Request a WebGPU adapter and device, then configure `Zeus.canvas.getContext("webgpu")`. Use the asynchronous pipeline creation methods. Supply precompiled SPIR-V 1.6 bytes to `createShaderModule({code})` and list the exact files in `shaders`. The GPU checks the submitted bytes. Runtime shader compilation and WGSL are unavailable.
- `Zeus.vector.begin(clear)` starts a batch on the 1280 by 720 drawing canvas. Add lines, paths, SVG scenes and sprites, then call `batch.encode(encoder, targetTexture)` before submitting the command buffer. Colors are hexadecimal RGBA. Sprite matrices are `[a, b, c, d, x, y]` as in [zeus_sprite.h](../include/zeus_sprite.h). Release scenes with `Zeus.vector.release(scene)`.
- Use `AudioContext` or `await AudioContext.createAsync()` for the console audio graph. Connect sources, filters, analysers, panners, effects and worklets to the context’s destination. Schedule parameter changes with `AudioParam`. Use `await source.ended()` to wait for playback. `VideoDecoder` accepts the same tiled AV1 chunks as the [native decoder](../include/webcodecs.h). Close each output frame after copying or uploading it.
- Use `Zeus.attract()` for a preview, `Zeus.loading(fraction)` to report progress and `Zeus.exit()` to end the game. The [type declarations](zeus.d.ts) describe Zeus-specific extensions. The player implements a focused subset of web APIs. There is no full DOM, Node environment, network or host filesystem.

## Setup, data and input

Call `Zeus.startup(async () => { ... })` once at module entry before the first suspension to hold the loading screen during asynchronous setup. Return the prepared objects from the callback. Input ticks and animation frames start after setup, so wait for those outside the callback. Plain top-level `await` also works for games that do not need a loading screen.

- `await Zeus.fetchByteLength(path)` gives an asset’s size. `await Zeus.fetchBuffer(path)` and `new Zeus.Buffer(bytes)` produce immutable buffers. Call `read(offset, count)` for a byte copy, `retain()` for a second reference and `release()` when finished. A `Zeus.BufferBuilder` snapshots each `append(bytes)` and returns a buffer from `finish()`.
- `await Zeus.saves.estimate()` and `await navigator.storage.estimate()` return usage and quota in bytes. Remove a private directory with `await Zeus.saves.remove(path, {recursive:true})`. `queryLocalFonts()` exposes the console font.
- `Zeus.compress(format, bytes)` and `Zeus.decompress(format, bytes)` return promises. The stream constructors support the same `gzip`, `deflate`, `deflate-raw` and `zstd` formats. Write and close the stream, read blocks and cancel when done.
- `Zeus.createInputReader()` gives each consumer a separate cursor on the 120 Hz stream. Poll with `read()` or use `await reader.wait({signal})`. `Zeus.waitInputTick()` waits on the default cursor. Shutdown ends an input wait with `null`. An explicit abort rejects the wait. `Zeus.nextAnimationFrame({signal})` also supports cancellation. Use `navigator.keyboard.getLayoutMap()` for key labels, `navigator.virtualKeyboard` for text entry and the gamepad vibration actuator for feedback.

## Drawing and built-in modules

The player supplies `three`, `three/webgpu`, `three/addons/loaders/GLTFLoader.js`, `zeus:pixi` and `zeus:av1` on first import and caches them in that isolate. Use static imports. Leave these names out of the manifest. Cartridges need only their own game code, assets and shaders.

~~~js
import { Application, Graphics } from "zeus:pixi";

const app = await Zeus.startup(async () => {
    const app = new Application();
    await app.init({background: 0x101937});
    const dot = app.stage.addChild(new Graphics());
    dot.circle(0, 0, 18).fill(0x55f1ce);
    dot.position.set(180, 150);
    app.ticker.add(tick => { dot.x += tick.deltaTime; });
    return app;
});
~~~

The [Pixi-style scene](../examples/pixi/main.js) and [sprites](../examples/sprites/main.js) examples show containers, graphics, textures, animation, particles and text. Load declared KTX2 assets through `Assets.load`. Use `RenderTexture` for an offscreen target. For direct drawing use `Zeus.texture.info`, `Zeus.texture.image`, `Zeus.texture.load`, `Zeus.sprite.place` and `Zeus.sprite.nineSlice`. WebGPU also provides `configureAsync` on the canvas context and `writeBufferAsync` and `writeTextureAsync` on the queue.

### Three.js r188

Import `* as THREE` from `'three/webgpu'` and `{ GLTFLoader }` from `'three/addons/loaders/GLTFLoader.js'`. Use `await renderer.init()` before rendering. [Orrery](../examples/orrery/main.js) builds a scene with primitives. [Automaton](../examples/automaton/main.js) loads a skinned robot, sets shadow flags on the imported meshes and plays an animation. See the [Three.js guide](../three.md) for the 39 supported types, example code and renderer limits.

## Native physics

Import `R` from `"zeus:rapier2d"` or `"zeus:rapier3d"`. Each
`new R.World(gravity)` owns the scene and its handles. Use `await world.run(120)`
for independent simulation, `await world.flush()` to submit edits, or
`await world.step()` to advance a paused scene. The lower-level
`Zeus.physics.World` accepts all 50 native commands. The solver runs in
the player. No Wasm helper or npm package is required.

The [physics guide](../physics.md) covers snapshots, event queues and
the `physicsWorklets` manifest field. The [Twin Gravity example](../examples/js-physics/game/main.js)
draws both dimensions side by side. Pack `sdk/examples/js-physics/game`
directly with `zeus-cart pack`.

## Reading AV1 video

See [streaming audio and synchronized movies](../development.md#stream-music-and-play-movies) to package alternate audio and subtitles with AV1, select a language or play long music tracks.

~~~js
import { AV1Reader } from "zeus:av1";

const reader = await AV1Reader.open("clip.webm");
const decoder = VideoDecoder.createQueued();
decoder.configure(reader.config);
const first = await reader.read();
if (first) {
    await decoder.decodeReady();
    decoder.decode(first);
    await decoder.flush();
    const frame = await decoder.nextFrameAsync();
    if (frame) {
        console.log(frame.timestamp, frame.codedWidth, frame.codedHeight);
        frame.close();
    }
}
decoder.close();
reader.close();
~~~

The reader indexes IVF, WebM, MP4 and fragmented MP4. `read()` returns an encoded chunk or `null` at the end. The reader is also an async iterable. `await reader.seek(timeUs)` moves to a sync sample and returns its timestamp in microseconds. Reset the decoder and configure it again after seeking. Poll with `nextFrame()` or wait with `nextFrameAsync()`. Use `frame.layout()` to size a copy, or upload directly with `await frame.copyToTexture(queue, {texture})` or `await frame.copyPlaneToTexture(0, queue, {texture})`. Close the frame after the upload. The [video example](../examples/video/main.js) shows playback, backpressure and seeking.

## Examples and types

From a checkout with `zeus-cart` on PATH, run `python sdk/js/examples.py --out target/games` to pack all 17 JavaScript examples. Append example names such as `pixi sprites video` to build just those. The script shares the native examples’ assets and pipeline files. The vectors example draws the Ionwake airship scene.

Use [zeus.d.ts](zeus.d.ts) with the DOM, DOM.Iterable and ES2023 libraries and `@webgpu/types`. The DOM declarations include browser features outside the console API. For the additional static constructors in TypeScript, use `(VideoDecoder as ZeusDecoderConstructor).createQueued()` and `(AudioContext as ZeusAudioContextConstructor).createAsync()`. JavaScript calls them directly. The [API inventory](api.json) groups native calls, JavaScript entry points and exercises by capability. The [3D reference](../three.json) lists the shared members and JavaScript constructors.

## Memory

The main JavaScript entry and each [Turbo rank](#javascript-turbo) have a **1 GiB maximum V8 heap** for JavaScript objects. V8 starts small and grows the heap on demand. Starting a rank does not set aside 1 GiB of physical RAM. Each Worker and AudioWorklet retains a 256 MiB heap limit.

All ranks, Workers and AudioWorklets draw from the same cartridge budget of **80% of the host’s physical RAM**. Heap growth, binary buffers, Wasm memory and graphics allocations that use host RAM all compete for that budget. A game can run out of memory before any one heap reaches its maximum. Reaching the heap limit on a game rank stops the game.

Allow space for temporary allocations during level changes. Load assets in chunks with `Zeus.fetchRange` and release old scene data as soon as possible. For large binary data, use typed arrays over memory exported by a [declared wasm64 helper](#wasm-helpers). Send smaller slices to device APIs and other ranks.

## Workers and audio processors

The [Workers example](../examples/js-workers/game) transfers an ArrayBuffer and shares a SharedArrayBuffer. A Worker publishes a value with `Atomics.store` and `Atomics.notify`. The main module uses `Atomics.waitAsync` to keep the frame loop running. Blocking `Atomics.wait` is available in dedicated Workers. Use `worker.postMessage(value, [buffer])` to transfer a regular buffer and detach it from its sender. Each direction holds up to 256 queued messages. Call `worker.terminate()` when finished. Workers cannot launch nested Workers.

Declare processor files in `audioWorklets`. Call `await context.audioWorklet.addModule(path)` and construct `new AudioWorkletNode(context, name, options)`. Registration runs in a discovery isolate. Each node evaluates the module again in its own isolate. Keep top-level code free of side effects. Use `processorOptions`, `port.postMessage` and the node's parameter values to share control data. The processor receives 128 samples per channel at 48 kHz. Output ports use the same channel count. Processor parameters provide a single shared value per block. Return true from `process` to keep processing. Disconnect and release the node when finished.

## Wasm helpers

Both widths may coexist. A helper can export its own API. Provide its imports explicitly. Both the packer and worker validate the module, and the runtime checks the declaration again at load time.

```js
const filters = await Zeus.wasm("filters.wasm", {});
const {instance} = await WebAssembly.instantiateStreaming(fetch("geometry64.wasm"), {});
```

The streaming API uses the original cartridge response. Compiling arbitrary buffers is disabled. An i64 argument or result uses a JS BigInt. Each rank and Worker grows its transfer area as needed within the console’s memory budget. A single transfer can exceed 16 MiB. Use range reads to bound peak memory.

## JavaScript Turbo

Set `"turbo": true` and omit `workers`. The player loads the same entry in an independent V8 isolate per rank. Each rank has its own globals, heap and input queue. Coordinate surface and audio ownership. Every rank can use the device APIs. AudioWorklets remain available. Use `Zeus.mpi.rank`, `Zeus.mpi.size` and `Zeus.mpi.setFrameRank(id)`. The default presenter is rank zero.

Send typed arrays with `await mpi.send(peer, tag, data)`. Receive bytes with `await mpi.recv(peer, tag)`. For a ring, use `sendrecv` so that large messages can rendezvous. The API also provides nonblocking requests, cancellation, broadcast, scatter, gather and reduction. Await the same barriers in the same order on all ranks. Finish all requests before `mpi.finalize()`. Run the [complete example](../examples/js-turbo/game/main.js) from the checkout with the packer and player on PATH.

```sh
zeus-cart pack sdk/examples/js-turbo/game -o turbo.zcart
zeus2 turbo.zcart --headless --frames 1000 --ranks 4
```

The log includes `Turbo exchange OK` and the actual rank count. Use `--ranks 1` to check the single-core path.
