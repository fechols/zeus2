#version 450
layout(set = 0, binding = 0) uniform Frame { mat4 camera, light; vec4 sun; } frame;
layout(set = 0, binding = 1) uniform Object { mat4 model; vec4 tint; } object;
layout(location = 0) in vec3 position;
void main() { gl_Position = frame.light * object.model * vec4(position, 1.0); }
