#version 450
// One triangle over the whole target. uv is 0,0 at the top left.
layout(location = 0) in vec4 params;
layout(location = 0) out vec2 v_uv;
layout(location = 1) flat out vec4 v_params;

void main() {
    v_uv = vec2(float(gl_VertexIndex & 1) * 2., float(gl_VertexIndex & 2));
    gl_Position = vec4(v_uv * vec2(2., -2.) + vec2(-1., 1.), 0., 1.);
    v_params = params;
}
