#version 450
layout(set = 0, binding = 0) uniform Frame { mat4 camera, light; vec4 sun; } frame;
layout(set = 1, binding = 0) uniform texture2D picture;
layout(set = 1, binding = 1) uniform sampler smooth_;
layout(set = 1, binding = 2) uniform texture2D shadows;
layout(set = 1, binding = 3) uniform samplerShadow nearer;
layout(location = 0) in vec3 facing;
layout(location = 1) in vec2 at;
layout(location = 2) in vec3 shadowed;
layout(location = 3) in vec3 tint;
layout(location = 0) out vec4 colour;
void main() {
    float sun = max(dot(normalize(facing), frame.sun.xyz), 0.0);
    sun *= texture(sampler2DShadow(shadows, nearer), vec3(shadowed.xy, shadowed.z - 0.003));
    colour = vec4(texture(sampler2D(picture, smooth_), at).rgb * tint * (0.25 + 0.75 * sun), 1.0);
}
