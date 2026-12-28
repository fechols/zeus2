#version 450
#extension GL_EXT_samplerless_texture_functions : require
// LAYER: an isolated group over the picture, at its opacity.
// DECAY: the half-resolution beam image, the last one faded under the new.
// DISPLAY: the sharp picture with the glow of the beam image around it.
// LINEAR: the target is sRGB, so the display colour is decoded first.
layout(location = 0) in vec2 v_uv;
layout(location = 1) flat in vec4 v_params;
layout(location = 0) out vec4 o;
layout(set = 0, binding = 0) uniform texture2D sharp;
#ifndef LAYER
layout(set = 0, binding = 1) uniform texture2D history;
layout(set = 0, binding = 2) uniform sampler bilinear;
#endif

void main() {
#if defined(LAYER)
    o = texelFetch(sharp, ivec2(gl_FragCoord.xy), 0) * v_params.x;
#elif defined(DECAY)
    vec4 fresh = texture(sampler2D(sharp, bilinear), v_uv);
    vec4 old = texture(sampler2D(history, bilinear), v_uv);
    // Half a code value less, so a dim beam cannot stay lit at 8 bits.
    o = max(fresh, old * v_params.x - vec4(0.5 / 255.));
#else
    vec4 s = texture(sampler2D(sharp, bilinear), v_uv);
    vec2 d = vec2(2.6 / 1280., 2.6 / 720.);
    vec2 e = vec2(d.x, -d.y);
    vec4 h = texture(sampler2D(history, bilinear), v_uv);
    vec4 wide = texture(sampler2D(history, bilinear), v_uv + d) + texture(sampler2D(history, bilinear), v_uv - d)
        + texture(sampler2D(history, bilinear), v_uv + e) + texture(sampler2D(history, bilinear), v_uv - e);
    vec4 c = max(s, h * v_params.z);
    c.rgb += (h.rgb * 0.4 + wide.rgb * 0.15) * v_params.y;
#ifdef LINEAR
    c.rgb = mix(pow((c.rgb + 0.055) / 1.055, vec3(2.4)), c.rgb / 12.92, lessThanEqual(c.rgb, vec3(0.04045)));
#endif
    o = c;
#endif
}
