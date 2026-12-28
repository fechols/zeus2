#version 450
// A drawing's triangles on the 1280 by 720 canvas, origin at the top left.
// Colours are 0xRRGGBBAA in display space.
layout(location = 0) in vec2 p;
layout(location = 1) in uint rgba;
layout(location = 2) in uint grad;
layout(location = 3) in vec2 uv;
layout(location = 4) in float focus;
layout(location = 5) in vec4 basis;
layout(location = 6) in vec2 translate;
layout(location = 7) in vec4 tint;
layout(location = 8) in vec4 settings;

layout(location = 0) out vec4 v_color;
layout(location = 1) flat out uint v_paint;
layout(location = 2) out vec2 v_uv;
layout(location = 3) flat out float v_focus;
layout(location = 4) flat out vec4 v_settings;

void main() {
    vec2 q = basis.xy * p.x + basis.zw * p.y + translate;
    // Clip space is y up here as in WebGPU: wgpu turns the viewport over.
    gl_Position = vec4(q * vec2(1. / 640., -1. / 360.) + vec2(-1., 1.), 0., 1.);
    v_color = unpackUnorm4x8(rgba).wzyx * tint;
    v_paint = grad;
    v_uv = uv;
    v_focus = focus;
    v_settings = settings;
}
