#version 450
#include "fxaa.glsl"

layout(location = 0) in vec2 uv;
layout(location = 0) out vec4 colour;
layout(set = 0, binding = 0) uniform Frame { vec2 size; float seconds, mode; };
layout(set = 0, binding = 1) uniform texture2D scene;
layout(set = 0, binding = 2) uniform sampler linearClamp;

void main() {
    // Both halves sample the *same* untouched scene. The divider and HUD
    // do not exist yet, so they cannot affect edge detection at the seam.
    bool enabled = mode == 2.0 || (mode == 0.0 && uv.x >= 0.5);
    vec3 c = enabled ? fxaa(scene, linearClamp, uv, 1.0 / size)
                     : textureLod(sampler2D(scene, linearClamp), uv, 0.0).rgb;
    colour = vec4(c, 1.0);
}
