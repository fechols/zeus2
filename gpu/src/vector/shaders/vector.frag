#version 450
// Solid paint, gradients and direct lines. The result is premultiplied.
// LINEAR: the target is sRGB, so the display colour is decoded first.
struct Stop {
    float at;
    uint rgba;
};
layout(set = 0, binding = 0, std430) readonly buffer Stops {
    Stop stops[];
};

layout(location = 0) in vec4 v_color;
layout(location = 1) flat in uint v_paint;
layout(location = 2) in vec2 v_uv;
layout(location = 3) flat in float v_focus;
layout(location = 4) flat in vec4 v_settings;
layout(location = 0) out vec4 o;

vec4 color(uint bits) {
    return unpackUnorm4x8(bits).wzyx;
}

vec4 ramp() {
    float t = v_uv.x;
    if ((v_paint & 0x4000000u) != 0u) {
        vec2 d = v_uv - vec2(v_focus, 0.);
        float a = max(1. - v_focus * v_focus, 0.00001);
        t = (v_focus * d.x + sqrt(d.x * d.x + a * d.y * d.y)) / a;
    }
    uint spread = (v_paint >> 24u) & 3u;
    if (spread == 1u) t = fract(t);
    if (spread == 2u) t = 1. - abs(2. * fract(t * 0.5) - 1.);
    uint first = v_paint & 65535u;
    uint end = first + ((v_paint >> 16u) & 255u);
    Stop prev = stops[first];
    for (uint i = first + 1u; i < end; i++) {
        Stop next = stops[i];
        if (t < next.at) {
            return mix(color(prev.rgba), color(next.rgba), clamp((t - prev.at) / max(next.at - prev.at, 1e-7), 0., 1.));
        }
        prev = next;
    }
    return color(prev.rgba);
}

void main() {
    vec4 c = v_color;
    if (v_paint == 0xffffffffu) {
        vec2 q = v_uv - vec2(clamp(v_uv.x, 0., v_focus), 0.);
        float d = dot(q, q);
        c.a *= (1. - smoothstep(0.8, 1.5, d)) * exp2(-v_settings.w * d);
    } else if (v_paint != 0u) {
        c *= ramp();
    }
    vec3 rgb = c.rgb;
    if (v_settings.z > 0.5) {
        rgb = vec3(max(rgb.r, max(rgb.g, rgb.b)));
        if (v_settings.z < 1.5) rgb *= vec3(0.17, 1., 0.42);
        else if (v_settings.z < 2.5) rgb *= vec3(1., 0.65, 0.12);
    }
#ifdef LINEAR
    rgb = mix(pow((rgb + 0.055) / 1.055, vec3(2.4)), rgb / 12.92, lessThanEqual(rgb, vec3(0.04045)));
#endif
    o = vec4(rgb * c.a * v_settings.x, c.a * (1. - v_settings.y));
}
