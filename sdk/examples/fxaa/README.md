# FXAA before the HUD

The scene moves across a split screen. Look at the thin diagonal edges of the cube and the rails on the ground. The left side shows the raw scene. The right side runs FXAA. Both sides share the same camera, time and source texture.

| Keyboard | Controller | Action |
| --- | --- | --- |
| Space | A (bottom face button) | Cycle split, off and on |
| F | Y (top face button) | Cycle point, bilinear, bicubic, FSR1 and integer scaling |

The example starts at 360p with point sampling so individual source pixels are easy to see. For an exact 3× enlargement, use a 1920 × 1080 output. Try the pause menu's **Aspect ratio** setting while the game is running.

## Draw order

Follow `frame()` in [main.c](main.c). All three passes go into one command encoder and one queue submission.

1. **World** draws a rotating box and grid into an RGBA8 texture. Give it both `RenderAttachment` and `TextureBinding` usage. Its size matches the game surface. The [surface helper](../surface.h) calls `resized_targets()` when the new surface is ready.
2. **Resolve** reads that texture with a linear, clamp-to-edge sampler and writes to the surface. [resolve.frag](resolve.frag) selects raw or filtered colour. The divider never enters the input texture, so FXAA cannot detect it as an edge.
3. **HUD** opens another pass on the surface with `WGPULoadOp_Load`. This keeps the resolved scene. [hud.frag](hud.frag) adds the reticle, divider and bitmap text. Fragments outside the HUD are discarded. An ordinary sprite or text renderer can draw here instead.

To reuse the effect, include [fxaa.glsl](fxaa.glsl) in a fullscreen fragment shader and call `fxaa(scene, linearClamp, uv, 1.0 / size)` with a display-encoded scene and its **input** dimensions. Resolve multisampling first. Keep the sampled texture separate from the output attachment. The implementation uses local luminance contrast, an edge search and subpixel blending, following [Timothy Lottes' FXAA paper](https://developer.download.nvidia.com/assets/gamedev/files/sdk/11/FXAA_WhitePaper.pdf).

FXAA runs in the game. After `wgpuSurfacePresent`, Zeus scales the entire game picture, HUD included. A smoothing scaler can still soften HUD text. The console draws its own menus at output resolution.

## Build from a checkout

The cartridge includes precompiled shaders and a pipeline list. From the repository root, with the SDK toolchain and Zeus executables on your path, run

```sh
mkdir -p target/fxaa
cp sdk/examples/fxaa/game/* target/fxaa/
sh sdk/build.sh -o target/fxaa/main.wasm sdk/examples/fxaa/main.c
zeus-cart pack target/fxaa -o target/fxaa.zcart
zeus2 target/fxaa.zcart --display-size 3440x1440
```

After editing the shaders, run `sh tools/check-examples.sh record` in a development checkout to rebuild the example shaders and pipeline lists.
