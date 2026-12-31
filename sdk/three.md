# Three.js for Zeus 2

Zeus 2 supports the [Three.js r188 subset](three.json) in JavaScript, C, C++23 and Rust. The reference lists the 39 types, JavaScript constructors, supported properties and operations, constants and C ABI mappings. The C++ namespace is `THREE`. Rust uses `zeus::three` with the same camel-case method names.

JavaScript uses the official r188 object, math, geometry, material and animation classes bundled in the player. Zeus implements `WebGPURenderer`, `GLTFLoader` and `TextureLoader` for the console. The native importer and WASM scene graph use `threers` 0.1.8 with its default features disabled. All four SDKs draw with the same wgpu 31 device and SPIR-V pipelines on desktop and Raspberry Pi 5. Browser Three.js and Zeus can differ in lighting, shadows, filtering and final pixel values.

## A first scene

Open [Orrery in JavaScript](examples/orrery/main.js) or [Orrery in C](examples/orrery/main.c) for a procedural scene. [Automaton in JavaScript](examples/automaton/main.js), [C++23](examples/automaton/main.cpp) and [Rust](examples/automaton/main.rs) draw the same skinned model.

Use static imports in a [JavaScript cartridge](js/README.md). The player provides `three`, `three/webgpu` and `three/addons/loaders/GLTFLoader.js` on first import. Leave them out of the manifest and the game folder. The two core entry points share constructors, so `instanceof` works across them. Use `three/webgpu` to import the renderer. The API targets this subset, with one console canvas, cartridge-relative assets and no dependency on npm at play time. Additional Three.js addons, browser DOM controls, WebGL and custom shader materials are outside the subset.

```js
import * as THREE from 'three/webgpu';

const renderer = new THREE.WebGPURenderer();
renderer.setPixelRatio(1);
renderer.setSize(innerWidth, innerHeight);
document.body.appendChild(renderer.domElement);
await renderer.init();

const scene = new THREE.Scene();
scene.background = new THREE.Color(0x101a37);
const camera = new THREE.PerspectiveCamera(50, innerWidth / innerHeight, 0.1, 100);
camera.position.z = 4;
const box = new THREE.Mesh(
    new THREE.BoxGeometry(),
    new THREE.MeshStandardMaterial({ color: 0x21bea6, roughness: 0.4 })
);
const sun = new THREE.DirectionalLight(0xffedcf, 3);
sun.position.set(5, 6, 2);
scene.add(box, sun, new THREE.AmbientLight(0xffffff, 0.6));
await renderer.setAnimationLoop(ms => {
    box.rotation.y = ms * 0.001;
    renderer.render(scene, camera);
});
```

Use `renderer.getSize(new THREE.Vector2())` for logical pixels and `getDrawingBufferSize` for the scaled dimensions. `domElement` is the existing console canvas. Pass that canvas if specifying the constructor's `canvas` option. Await initialization before the first draw. With plain top-level `await`, the console can advance frame ticks during loading. For a loading screen and a deterministic first step, wrap initialization and asset loads in `await Zeus.startup(async () => { ... })` before the module's first suspension. To stop, call `await renderer.setAnimationLoop(null)`. Dispose of unused geometries, textures and render targets with `.dispose()` and use `await renderer.dispose()` at shutdown.

In C++23, keep the renderer, scene and camera alive between callbacks. The following is a complete `main.cpp` for a C++ starter project.

```cpp
#include <three.hpp>
using namespace THREE;

static WebGPURenderer renderer;
static Scene scene;
static PerspectiveCamera camera(50, 1, .1f, 100);

static zeus::Task start() {
    if (!(co_await renderer.init())) {
        webReady(1);
        co_return;
    }
    camera.aspect = float(windowInnerWidth()) / windowInnerHeight();
    camera.position.set(0, 1, 4);
    camera.lookAt(0, 0, 0);
    scene.background = 0x101a37;
    auto box = make<Mesh>(make<BoxGeometry>(),
        make<MeshStandardMaterial>(Material{.color = 0x21bea6, .roughness = .4f}));
    auto sun = make<DirectionalLight>(0xffedcf, 3);
    sun->position.set(5, 6, 2);
    scene.add(box).add(sun).add(make<AmbientLight>(0xffffff, .6f));
    renderer.setAnimationLoop([box](double ms) {
        box->rotation.y = float(ms * .001);
        if (!renderer.render(scene, camera)) windowClose();
    });
    webReady(0);
}

extern "C" void webStartup() { start(); }
int main() { return 0; }
```

Rust uses fallible constructors. Initialize the renderer in your async startup routine with `renderer.init().await?`. Add objects by reference and use interior mutability for shared properties. For example, `mesh.position.set(0., 1., 0.)`, `mesh.castShadow.set(true)` and `scene.add(&mesh)`. Move the scene, camera and an `Rc` to the renderer into the frame callback. The [Rust example](examples/automaton/main.rs) shows the full startup and lifetime.

In C, use [zeus_three.h](include/zeus_three.h) and `webPromiseThen` with `zeusThreeInit()`. Take the renderer once with `webPromiseTakeThreeRenderer`. Create nodes with `zeusThreeCreate` and meshes with `zeusThreePrimitive` or `zeusThreeGeometry`. Read the defaults with `zeusThreeGet` before editing a `ZeusThreeProperties` record. Send the edited records with one `zeusThreeUpdate` before drawing. Use `requestAnimationFrame` for the loop.

## Scene and resource lifetime

- `add` reparents a child, retains it and returns the parent in C++ and Rust. `remove` detaches the child. Traversal is depth first. Keep changes to the hierarchy outside a traversal.
- In C, a successful creation, clone, retain or promise take owns a reference. Release node references with `zeusThreeRelease`. The IDs from `zeusThreeChild`, `zeusThreeParent`, `zeusThreeFind` and `zeusThreeBone` are borrowed. Retain one before detaching it if you still need it. Zero means no object. Release the renderer with `zeusThreeDispose` and owned textures with `wgpuTextureRelease`. Keep textures alive while their handles are in use.
- In C++, `make<T>(...)` returns a shared reference. In Rust, `shared()` refers to the same object and `clone(true)?` copies a subtree. C's `zeusThreeClone` copies a single node. Clones can share geometry, textures, materials and bones. Keep the original rig alive, and use a separate load for each independently animated instance.
- `renderer.render(scene, camera)` sends a snapshot of properties. `updateMatrixWorld` also refreshes the cartridge's cached matrices. Matrices are column-major. Euler angles use XYZ order and radians. Perspective field of view is in degrees. In C++ and Rust, editing either rotation representation updates the other immediately. The last edit wins, including component writes like `box->rotation.y += .1f` or `mesh.rotation.y.set(0.1)`. Setting the angles to zero after `lookAt` restores the identity rotation. In C, set `ZEUS_THREE_QUATERNION` to submit a quaternion or clear it to submit angles. Read the synchronized result with `zeusThreeGet` or convert locally with `zeusThreeQuaternionFromEuler` and `zeusThreeEulerFromQuaternion`. As in Three.js, avoid nonuniformly scaled parents for `lookAt`.
- `Box3.setFromObject` returns world bounds, including descendants. For WASM, animated bounds enclose the transformed boxes of all contributing joints. They can be larger than the visible silhouette.
- One animation loop runs per cartridge rank. Register it after initialization. Stop it with `setAnimationLoop(nullptr)` in C++ or `stopAnimationLoop()` in Rust. Calling `dispose()` stops the loop and releases the renderer's handles. Keep references used by callbacks alive until then. Frame timestamps are milliseconds. Mixer time is in seconds.

## Loading glTF and GLB

Put glTF 2.0 files in the cartridge's `game/` directory. A self-contained `.glb` needs only that file. For a `.gltf` with external resources, include the referenced `.bin`, PNG and JPEG files. Keep their paths relative to the model. For example, `models/player.gltf` can reference `player.bin` in `models/` and `../maps/cloth.png` in `maps/`. URI escapes such as `%20` work. The resolver rejects absolute paths, network URLs and paths that escape the cartridge. Embedded data URIs are supported.

Pack as usual with a JavaScript or compiled WASM entry point. From the project directory run

```sh
zeus-cart pack game -o demo.zcart
zeus-cart validate demo.zcart
```

Both commands check **every** `.gltf` and `.glb` using the player's importer, including models the game never loads. Packing validates the completed temporary archive before replacing the output file. The archive stores the original model files, buffers and images in independent **Zstd frames with checksums**, split at 1 MiB of input. The default compression level is 1. Use `--level 7`, for example, to spend more time compressing the whole cartridge. Levels 1 through 22 are supported.

Pass the actual path, including its extension, to `GLTFLoader.loadAsync` or `zeusThreeLoadAsync`. The player validates and decodes the model on the asset worker. WASM loads include GPU upload. JavaScript creates official r188 objects and uploads geometry and maps on first use. In C, `zeusThreeFromBufferAsync` accepts a WebBuffer holding a self-contained model. Wait for loads needed in the first frame before signalling readiness. Automaton already includes `game/robot.glb`. Run `python art/robot.py` from that example's directory only to regenerate the sample rig.

The loader selects the default scene (the first scene if unspecified), including nodes shared with other scenes. It keeps the animation channels targeting that scene. Meshes support triangle lists, strips and fans, normals, UVs, vertex colours and metallic-roughness or unlit materials. PNG and JPEG textures retain per-map filter and wrap settings, normal scale and occlusion strength. The loader builds mip levels in memory. Use untransformed `TEXCOORD_0`. Skins use four weights per vertex, up to 128 joints per skeleton and inverse bind matrices. Animation channels target translation, rotation and scale with STEP, LINEAR or CUBICSPLINE interpolation. Morph targets, additional UV sets for maps and arbitrary required extensions are outside this subset.

The returned `scene` is a live group. Traverse its children to find meshes or bones. Changes to materials, visibility, transforms and shadow flags appear on the next draw. Set shadow flags on each mesh. Nodes with several primitives may have several mesh children. Meshes can share materials. Clone a material before editing it if the change should affect just one mesh. A cloned JavaScript skinned mesh shares the skeleton. Load the asset again to animate an independent instance and keep the rig alive while using its meshes.

```js
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';

const gltf = await new GLTFLoader().loadAsync('robot.glb');
gltf.scene.traverse(node => {
    if (node.isMesh) node.castShadow = true;
});
const robot = gltf.scene.getObjectByName('Robot');
robot.material.color.setHex(0xffaa77);
const claw = robot.skeleton.getBoneByName('Claw');
scene.add(gltf.scene);
const mixer = new THREE.AnimationMixer(gltf.scene);
mixer.clipAction(gltf.animations[0]).play();
let last;
await renderer.setAnimationLoop(ms => {
    mixer.update((ms - (last ?? ms)) / 1000);
    last = ms;
    claw.position.x = 0.1 * Math.sin(ms / 500);
    renderer.render(scene, camera);
});
```

Apply procedural changes to animated channels after the mixer update. JavaScript also accepts `await loader.parseAsync(arrayBuffer, '')` or a JSON string for self-contained models. The result exposes the selected scene through `scene` and `scenes[0]`, and its clips through `animations`. Use `loadAsync(path)` for files with external buffers or textures.

In C, use `zeusThreeKind`, `zeusThreeChild`, `zeusThreeFind` and `zeusThreeBone` to inspect the hierarchy. Read one mesh's material and transform with `zeusThreeGet`, or batch reads with `zeusThreeRead`. Submit edited records with `zeusThreeUpdate`. In C++, check `isMesh` or `isSkinnedMesh` before casting the node to the corresponding type. In Rust, use `isMesh()`, `isSkinnedMesh()` and `mesh.material()` to obtain a shared material. End the mutable borrow before updating or rendering. In both SDKs, `mesh.skeleton.getBoneByName("Claw")` returns a live bone.

```cpp
auto gltf = co_await GLTFLoader().loadAsync("robot.glb");
if (!gltf || gltf->animations.empty()) {
    webReady(1);
    co_return;
}
scene.add(gltf->scene);
auto mixer = make<AnimationMixer>(gltf->scene);
mixer->clipAction(gltf->animations[0]).play();
renderer.setAnimationLoop([mixer, last = -1.0](double ms) mutable {
    mixer->update(last < 0 ? 0 : (ms - last) * .001);
    last = ms;
    renderer.render(scene, camera);
});
```

Use one mixer per model instance. Repeated `clipAction` calls return the same action for a clip. Play the next action before `crossFadeFrom(previous, seconds)`. Set `action.paused = true` in JavaScript or use `setPaused(true)` in C++ and Rust. Use `setEffectiveWeight` and `setEffectiveTimeScale` to adjust playback. `setLoop` accepts `LoopOnce`, `LoopRepeat` or `LoopPingPong`. For unlimited repeats use `Infinity` in JavaScript or -1 in WASM. `setTime` seeks relative to the start and `stopAllAction` restores the previous pose. In C, select the clip by zero-based index with `zeusThreeAnimate`. Its final two parameters carry the other clip and duration for fades, or loop mode and repetitions for looping.

## Geometry, materials and lighting

The six primitives are box, plane, sphere, cylinder, cone and torus. For a custom `BufferGeometry`, provide float attributes named `position` (xyz), optional `normal` (xyz), `uv` (xy) and `color` (linear RGBA). Optional indices are unsigned 32-bit triangles. Without indices, every three vertices form one triangle. Missing normals are generated. JavaScript also accepts RGB vertex colors. Enable `material.vertexColors` and set `attribute.needsUpdate = true` after editing attribute data. Replace geometry with `mesh.geometry` in JavaScript or C++, `setGeometry` in Rust or `zeusThreeSetGeometry` in C. Replacement skinned geometry needs compatible joint indices and weights. Rust copies material settings on `Mesh::new` or `setMaterial`. Use `mesh.material()` to edit an existing material.

Use `MeshBasicMaterial` for unlit colour and `MeshStandardMaterial` for metallic-roughness shading. Pass colours as sRGB integers, for example `0xff8040`. Standard material supports base colour, normal, roughness (green), metalness (blue), emissive and ambient occlusion (red) maps. Use `transparent` for blending, `alphaTest` for cutouts and `DoubleSide` for two-sided geometry. Ambient, hemisphere, directional, point and spot lights share a limit of 16 lights per scene.

Load PNG and JPEG files directly with `TextureLoader` in any SDK. In JavaScript use `const map = await new THREE.TextureLoader().loadAsync("paint.png")` and set `map.colorSpace = THREE.SRGBColorSpace` for a color texture. PNG and JPEG start with `NoColorSpace` in JavaScript and use sRGB in the WASM convenience loader. glTF assigns color spaces per map.

The Zeus extension for KTX2 supports `new THREE.TextureLoader().loadAsync("studio.ktx2")` in JavaScript. This and `TextureLoader{renderer}.loadAsync("studio.ktx2")` in C++ and `TextureLoader(&renderer).loadAsync("studio.ktx2").await?` in Rust use the [manifest texture entries](README.md#textures). Set `srgb` for colour maps and leave it off for data maps. For environment lighting supply a prefiltered equirectangular image with progressively blurrier mip levels. Assign it to `scene.environment` or use `scene.setEnvironment(Some(texture))`. Roughness selects the specular level and the last mip supplies diffuse light. Use `environmentIntensity` to control strength. The environment is separate from the solid background colour.

For shadows enable `renderer.shadowMap.enabled`, set `castShadow` on one directional light and on the casting meshes, and `receiveShadow` on receivers. Directional and spot lights point toward the world position of their target, including the target's parents. Add the target to a group with `group->add(sun->target)` in C++ or `group.add(&sun.target)` in Rust. In C, supply a world position in `target` or call `zeusThreeUpdateTargets` after synchronizing the target transforms. In JavaScript set symmetric bounds on `light.shadow.camera` and call `updateProjectionMatrix()`. Zeus uses `camera.right` for its half-width. The equivalent C++ shadow settings use `shadow.extent` as the half-width, `shadow.mapSize.x` as the resolution (512 by default, up to 4096), and `shadow.bias` as the extra depth bias. Rust's `setShadow(extent, resolution, bias)` sets these together. The depth pass uses the same skinning matrices and alpha cutouts as the colour pass.

## Composing with WebGPU

Use `new THREE.RenderTarget(width, height)` in JavaScript or `renderer.createRenderTarget(width, height)` in C++ and Rust, then `setRenderTarget` and `render` to draw offscreen. The target's `texture` can be sampled in another pass. Reset the target to `null`, `nullptr` or `None` to present. The renderer creates sRGB targets and corrects the Y coordinate when a render attachment is used as a material map. Never sample a texture in a pass that renders into that texture.

For direct encoding in JavaScript use `renderer.backend.device` after initialization and `renderer.encode(scene, camera, encoder, texture, load)`. In WASM call the Zeus extension `renderer.encode` or `zeusThreeEncode` with an idle WebGPU command encoder and a single-sample RGBA8 or BGRA8 texture with render-attachment usage. The caller finishes, submits and presents. Pass `load = true` to keep the previous colour contents. Each call clears its own depth. You can prewarm a target format with `zeusThreePrepare`. The built-in pipelines require no cartridge shader files or pipeline recordings.

## Limits and versioning

The host validates the version, hierarchy, mesh attributes, indices, tracks, textures and guest memory ranges. A scene graph supports up to 8192 live handles and depth 64. Each model has a 128 MiB limit on the total uncompressed source and resources read for that load. The importer caps estimated working memory at 1 GiB and texture dimensions at 7680 per axis. Each model supports up to 8192 nodes, 256 clips and 32768 tracks. A geometry supports 1 million vertices and 3 million indices. The console's current RAM and GPU budgets also apply. Check zero handles, rejected promises, false render results and Rust errors. See the [JavaScript](../MEASUREMENTS.md#javascript-model-loading) and [C++](../MEASUREMENTS.md#direct-gltf-loading) measurements for desktop and Pi 5.

## Checking parity

Build the player and packer, install the WASI SDK and Rust game target, and point `ZEUS_BIN` at the executables. On the development machine, install the pinned dependencies and Chromium, then run both suites.

```sh
npm ci --prefix tests/three --ignore-scripts
node tests/three/node_modules/playwright/cli.js install chromium --only-shell
python tools/check-three.py
python tools/check-three-js.py
```

The first suite compiles the C, C++ and Rust bindings and compares transforms, bone edits, clip playback and blending to upstream r188. It checks Zstd frames, asset validation, C++ and Rust frame hashes, and JavaScript and native render probes on the same adapter.

The second runs [one source file](../tests/three/shared.js) unchanged in Chromium with official Three.js and in Zeus V8. It checks the public types, shared class identity, renderer setup, imported hierarchy, bounds, live edits, animation samples, texture loading and offscreen rendering. It compares scene state and checks that rendered frames change.

After changing the bundled classes or renderer and loader adapters, run `node tests/three/bundle.mjs` and rebuild the player. The JavaScript suite checks the generated modules and [upstream notice](../assets/three-LICENSE.txt) with `--check`. Ordinary SDK users need none of these build tools to use the built-in imports.
