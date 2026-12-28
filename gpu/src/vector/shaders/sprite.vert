#version 450
// A sprite is the unit square under its transform, with a rectangle of its
// texture over it. The four corners come from the vertex index as a strip.
layout(location = 5) in vec4 basis;
layout(location = 6) in vec2 translate;
layout(location = 7) in vec4 tint;
layout(location = 8) in vec4 frame; // u, v, width, height in texture space

layout(location = 0) out vec2 v_uv;
layout(location = 1) flat out vec4 v_tint;

void main() {
    vec2 c = vec2(float(gl_VertexIndex & 1), float(gl_VertexIndex >> 1));
    vec2 q = basis.xy * c.x + basis.zw * c.y + translate;
    // Clip space is y up here as in WebGPU: wgpu turns the viewport over.
    gl_Position = vec4(q * vec2(1. / 640., -1. / 360.) + vec2(-1., 1.), 0., 1.);
    v_uv = frame.xy + c * frame.zw;
    v_tint = tint;
}
