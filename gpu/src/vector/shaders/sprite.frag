#version 450
// A sprite's pixel. Tint and blending are in the target's display space, as
// for drawings, and the result is premultiplied.
// ENCODE: the texture is sRGB, so sampling gave linear light.
// DECODE: the target is sRGB, and takes linear light.
// PREMULTIPLIED: the texture's colour is already times its alpha, as one
// this device drew is.
layout(location = 0) in vec2 v_uv;
layout(location = 1) flat in vec4 v_tint;
layout(location = 0) out vec4 o;
layout(set = 0, binding = 0) uniform texture2D image;
layout(set = 0, binding = 1) uniform sampler how;

void main() {
    vec4 t = texture(sampler2D(image, how), v_uv);
#if defined(PREMULTIPLIED) && !defined(ENCODE) && !defined(DECODE)
    o = t * vec4(v_tint.rgb * v_tint.a, v_tint.a);
#else
#ifdef PREMULTIPLIED
    t.rgb = t.a > 0. ? t.rgb / t.a : vec3(0.);
#endif
#ifdef ENCODE
    t.rgb = mix(1.055 * pow(t.rgb, vec3(1. / 2.4)) - 0.055, t.rgb * 12.92, lessThanEqual(t.rgb, vec3(0.0031308)));
#endif
    vec3 c = t.rgb * v_tint.rgb;
#ifdef DECODE
    c = mix(pow((c + 0.055) / 1.055, vec3(2.4)), c / 12.92, lessThanEqual(c, vec3(0.04045)));
#endif
    float a = t.a * v_tint.a;
    o = vec4(c * a, a);
#endif
}
