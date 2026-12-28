#version 450
layout(location=0) in vec2 uv;
layout(location=1) in vec4 color;
layout(location=0) out vec4 pixel;
layout(set=0, binding=1) uniform sampler2D src;
// Reuse the presenter's second vec4 for the pass dimensions and RCAS gain.
layout(set=0, binding=0, std140) uniform Params { vec4 reserved; vec4 sizeGain; };
#define A_GPU 1
#define A_GLSL 1
#include "ffx_a.h"
#define FSR_RCAS_F 1
#include "ffx_fsr1.h"

vec4 FsrRcasLoadF(ivec2 p) {
    return texelFetch(src, clamp(p, ivec2(0), textureSize(src, 0) - 1), 0);
}
void FsrRcasInputF(inout float r, inout float g, inout float b) {}

void main() {
    // FsrRcasCon normally converts stops to a linear gain via exp2(-stops).
    // The cartridge supplies that gain directly.
    uvec4 con = uvec4(floatBitsToUint(sizeGain.z), 0, 0, 0);
    vec3 rgb;
    FsrRcasF(rgb.r, rgb.g, rgb.b, uvec2(uv * sizeGain.xy), con);
    pixel = vec4(rgb, 1.0) * color;
}
