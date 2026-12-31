# Three.js for Zeus 2

Zeus runs the scene graph, geometry, clip mixer and renderer on the host. Cartridges describe scenes and drive animation from WASM. The native implementation uses `threers` 0.1.8 with its default features disabled, and the console's existing wgpu 31 device and SPIR-V pipelines. The same cartridge works on desktop and Raspberry Pi 5.

[three.json](three.json) lists the supported subset of Three.js r188 and maps operations to the C ABI. The C++23 namespace is `THREE`. Rust uses `zeus::three` with the same method names, including camel case. JavaScript is a development reference for these bindings. This SDK does not run JavaScript cartridges.

## A first scene

Open [Orrery](examples/orrery/main.c) for the complete C setup. [Automaton in C++23](examples/automaton/main.cpp) and [Automaton in Rust](examples/automaton/main.rs) draw the same skinned model. Each example has a ready-to-pack `game` folder with its assets and manifest.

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
- In C, a successful creation, clone, retain or promise take owns a reference. Release node references with `zeusThreeRelease`. The IDs from `zeusThreeChild` and `zeusThreeParent` are borrowed. Zero means no object. Release the renderer with `zeusThreeDispose` and owned textures with `wgpuTextureRelease`. Keep textures alive while their handles are in use.
- In C++, `make<T>(...)` returns a shared reference. In Rust, `shared()` refers to the same object and `clone(true)?` copies a subtree. C's `zeusThreeClone` copies a single node. Geometry, embedded textures and clip data are shared between instances. Each imported instance starts with an independent rest pose.
- `renderer.render(scene, camera)` sends a snapshot of properties. `updateMatrixWorld` also refreshes the cartridge's cached matrices. Matrices are column-major. Euler angles use XYZ order and radians. Perspective field of view is in degrees. In C++ and Rust, editing either rotation representation updates the other immediately. The last edit wins, including component writes like `box->rotation.y += .1f` or `mesh.rotation.y.set(0.1)`. Setting the angles to zero after `lookAt` restores the identity rotation. In C, set `ZEUS_THREE_QUATERNION` to submit a quaternion or clear it to submit angles. Read the synchronized result with `zeusThreeGet` or convert locally with `zeusThreeQuaternionFromEuler` and `zeusThreeEulerFromQuaternion`. As in Three.js, avoid nonuniformly scaled parents for `lookAt`.
- `Box3.setFromObject` returns world bounds, including descendants. Animated bounds enclose the transformed boxes of all contributing joints. They can be larger than the visible silhouette.
- One animation loop runs per cartridge rank. Register it after initialization. Stop it with `setAnimationLoop(nullptr)` in C++ or `stopAnimationLoop()` in Rust. Calling `dispose()` stops the loop and releases the renderer's handles. Keep references used by callbacks alive until then. Frame timestamps are milliseconds. Mixer time is in seconds.

## Loading glTF and GLB

Put glTF 2.0 files in the cartridge's `game/` directory. A self-contained `.glb` needs only that file. For a `.gltf` with external resources, include the referenced `.bin`, PNG and JPEG files. Keep their paths relative to the model. For example, `models/player.gltf` can reference `player.bin` in `models/` and `../maps/cloth.png` in `maps/`. URI escapes such as `%20` work. The resolver rejects absolute paths, network URLs and paths that escape the cartridge. Embedded data URIs are supported.

Build the WASM program and pack as usual. For example, from a game project with `game/main.wasm` run

```sh
zeus-cart pack game -o demo.zcart
zeus-cart validate demo.zcart
```

Both commands check **every** `.gltf` and `.glb` using the player's importer, including models the game never loads. Packing validates the completed temporary archive before replacing the output file. The archive stores the original model files, buffers and images in independent **Zstd frames with checksums**, split at 1 MiB of input. The default compression level is 1. Use `--level 7`, for example, to spend more time compressing the whole cartridge. Levels 1 through 22 are supported.

Pass the actual path, including its extension, to `GLTFLoader.loadAsync` or `zeusThreeLoadAsync`. The player checks and decodes the model on the asset worker, then uploads geometry and textures. In C, `zeusThreeFromBufferAsync` accepts a WebBuffer holding a self-contained model. Wait for loads needed in the first frame before signalling readiness. Automaton already includes `game/robot.glb`. Run `python art/robot.py` from that example's directory only to regenerate the sample rig.

The loader selects the default scene (the first scene if unspecified), including nodes shared with other scenes. It keeps the animation channels targeting that scene. Meshes support triangle lists, strips and fans, normals, UVs, vertex colours and metallic-roughness or unlit materials. PNG and JPEG textures retain per-map filter and wrap settings, normal scale and occlusion strength. The loader builds mip levels in memory. Use untransformed `TEXCOORD_0`. Skins use four weights per vertex, up to 128 joints per skeleton and inverse bind matrices. Animation channels target translation, rotation and scale with STEP, LINEAR or CUBICSPLINE interpolation. Morph targets, additional UV sets for maps and arbitrary required extensions are outside this subset.

The returned `scene` is one renderable model instance. The imported hierarchy and skinning palettes stay on the host. Add this root to a scene, or clone it to animate another instance. Set visibility, shadow flags and transforms on the root. Traversal visits the cartridge's objects. Imported nodes are available as named matrix snapshots through `skeleton.getBoneByName` or `zeusThreeModelMatrix` after syncing the root transform. Individual imported nodes are not editable children. Procedural skeleton construction and authoring keyframes in WASM are outside the current API.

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

Use one mixer per model instance. Repeated `clipAction` calls return the same action for a clip. Play the next action before `crossFadeFrom(previous, seconds)`. Use `setPaused(true)`, `setEffectiveWeight` and `setEffectiveTimeScale` to adjust it. `setLoop` accepts `LoopOnce`, `LoopRepeat` or `LoopPingPong`. Use -1 for unlimited repeats. `setTime` seeks relative to the start and `stopAllAction` restores the bind pose. In C, select the clip by zero-based index with `zeusThreeAnimate`. Its final two parameters carry the other clip and duration for fades, or loop mode and repetitions for looping.

## Geometry, materials and lighting

The six primitives are box, plane, sphere, cylinder, cone and torus. For a custom `BufferGeometry`, provide float attributes named `position` (xyz), optional `normal` (xyz), `uv` (xy) and `color` (linear RGBA). Optional indices are unsigned 32-bit triangles. Without indices, every three vertices form one triangle. Missing normals are generated. Geometry is uploaded when instantiated and shared by meshes. Edits to the source arrays affect subsequent instantiations. Rust copies the material settings on `Mesh::new` or `setMaterial`.

Use `MeshBasicMaterial` for unlit colour and `MeshStandardMaterial` for metallic-roughness shading. Pass colours as sRGB integers, for example `0xff8040`. Standard material supports base colour, normal, roughness (green), metalness (blue), emissive and ambient occlusion (red) maps. Use `transparent` for blending, `alphaTest` for cutouts and `DoubleSide` for two-sided geometry. Ambient, hemisphere, directional, point and spot lights share a limit of 16 lights per scene.

`TextureLoader{renderer}.loadAsync("studio.ktx2")` in C++ and `TextureLoader(&renderer).loadAsync("studio.ktx2").await?` in Rust use the [manifest texture entries](README.md#textures). Set `srgb` for colour maps and leave it off for data maps. For environment lighting supply a prefiltered equirectangular image with progressively blurrier mip levels. Assign it to `scene.environment` or use `scene.setEnvironment(Some(texture))`. Roughness selects the specular level and the last mip supplies diffuse light. Use `environmentIntensity` to control strength. The environment is separate from the solid background colour.

For shadows enable `renderer.shadowMap.enabled`, set `castShadow` on one directional light and on the casting meshes, and `receiveShadow` on receivers. Directional and spot lights point toward the world position of their target, including the target's parents. Add the target to a group with `group->add(sun->target)` in C++ or `group.add(&sun.target)` in Rust. In C, supply a world position in `target` or call `zeusThreeUpdateTargets` after synchronizing the target transforms. The directional light's square orthographic shadow camera uses `shadow.extent` as the half-width, `shadow.mapSize.x` as the resolution (512 by default, up to 4096), and `shadow.bias` as the extra depth bias. Rust's `setShadow(extent, resolution, bias)` sets these together. The depth pass uses the same skinning matrices and alpha cutouts as the colour pass.

## Composing with WebGPU

Use `createRenderTarget(width, height)`, then `setRenderTarget` and `render` to draw offscreen. The target's `texture` can be sampled in another pass. Reset the target to `nullptr` or `None` to present. The renderer creates sRGB targets and corrects the Y coordinate when a render attachment is used as a material map. Never sample a texture in a pass that renders into that texture.

For direct encoding, call the Zeus extension `renderer.encode` or `zeusThreeEncode` with an idle WebGPU command encoder and a single-sample RGBA8 or BGRA8 texture with render-attachment usage. The caller finishes, submits and presents. Pass `load = true` to keep the previous colour contents. Each call clears its own depth. You can prewarm a target format with `zeusThreePrepare`. The built-in pipelines require no cartridge shader files or pipeline recordings.

## Limits and versioning

The host validates the version, hierarchy, mesh attributes, indices, tracks, textures and guest memory ranges. A scene graph supports up to 8192 live handles and depth 64. Each model has a 128 MiB limit on the total uncompressed source and resources read for that load. The importer caps estimated working memory at 1 GiB and texture dimensions at 7680 per axis. Each model supports up to 8192 nodes, 256 clips and 32768 tracks. A geometry supports 1 million vertices and 3 million indices. The console's current RAM and GPU budgets also apply. Check zero handles, rejected promises, false render results and Rust errors. See the [load time and memory measurements](../MEASUREMENTS.md#direct-gltf-loading) for desktop and Pi 5.

## Checking parity

From a source checkout build the player and packer, install the WASI SDK and Rust game target, and point `ZEUS_BIN` at the executables. The tests use Node.js only on the development machine.

```sh
npm ci --prefix tests/three --ignore-scripts
python tools/check-three.py
```

The checks compile the supported members against each SDK, run the GLB in Three.js r188 and load the same rig from GLB and split glTF in WASM. They compare parent transforms, rotation edits, clip sampling, pause, seek, crossfade and stop. They also verify Zstd frames, invalid model handling, C++ and Rust frame hashes on the same adapter, render targets, mirrored meshes, transparency, orthographic lighting, parented targets and glTF material settings.
