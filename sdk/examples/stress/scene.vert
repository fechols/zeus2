#version 450
layout(set = 0, binding = 0) uniform Frame { mat4 camera, light; vec4 sun; } frame;
layout(set = 0, binding = 1) uniform Object { mat4 model; vec4 tint; } object;
layout(location = 0) in vec3 position;
layout(location = 1) in vec3 normal;
layout(location = 2) in vec2 uv;
layout(location = 0) out vec3 facing;
layout(location = 1) out vec2 at;
layout(location = 2) out vec3 shadowed;
layout(location = 3) out vec3 tint;
void main() {
    vec4 world = object.model * vec4(position, 1.0);
    gl_Position = frame.camera * world;
    facing = mat3(object.model) * normal;
    at = uv;
    vec4 lit = frame.light * world;
    shadowed = vec3(lit.x * 0.5 + 0.5, 0.5 - lit.y * 0.5, lit.z);
    tint = object.tint.rgb;
}
