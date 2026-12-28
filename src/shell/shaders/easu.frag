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
#define FSR_EASU_F 1
#include "ffx_fsr1.h"

vec4 FsrEasuRF(vec2 p) { return textureGather(src, p, 0); }
vec4 FsrEasuGF(vec2 p) { return textureGather(src, p, 1); }
vec4 FsrEasuBF(vec2 p) { return textureGather(src, p, 2); }

void main() {
    vec2 s = vec2(textureSize(src, 0));
    uvec4 c0, c1, c2, c3;
    FsrEasuCon(c0, c1, c2, c3, s.x, s.y, s.x, s.y, sizeGain.x, sizeGain.y);
    vec3 rgb;
    FsrEasuF(rgb, uvec2(uv * sizeGain.xy), c0, c1, c2, c3);
    pixel = vec4(rgb, 1.0) * color;
}
