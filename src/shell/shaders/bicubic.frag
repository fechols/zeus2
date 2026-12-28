#version 450
layout(location=0) in vec2 uv;
layout(location=1) in vec4 color;
layout(location=0) out vec4 pixel;
layout(set=0, binding=1) uniform sampler2D src;
// Separable Catmull-Rom. Merge the two positive weights on each
// axis into one bilinear sample to evaluate sixteen taps in nine reads.
vec3 row(vec3 x, float y, vec3 w) {
    return texture(src, vec2(x.x, y)).rgb * w.x
         + texture(src, vec2(x.y, y)).rgb * w.y
         + texture(src, vec2(x.z, y)).rgb * w.z;
}

void main() {
    vec2 size = vec2(textureSize(src, 0));
    vec2 p = uv * size - 0.5;
    vec2 base = floor(p) + 0.5;
    vec2 t = fract(p);
    vec2 a = -0.5 * t * (1.0 - t) * (1.0 - t);
    vec2 b = 1.0 + t * t * (-2.5 + 1.5 * t);
    vec2 c = 0.5 * t * (1.0 + t * (4.0 - 3.0 * t));
    vec2 d = -0.5 * t * t * (1.0 - t);
    vec2 mid = b + c;
    vec2 lo = (base - 1.0) / size;
    vec2 centre = (base + c / mid) / size;
    vec2 hi = (base + 2.0) / size;
    vec3 x = vec3(lo.x, centre.x, hi.x);
    vec3 w = vec3(a.x, mid.x, d.x);
    vec3 rgb = row(x, lo.y, w) * a.y
             + row(x, centre.y, w) * mid.y
             + row(x, hi.y, w) * d.y;
    pixel = vec4(rgb, 1.0) * color;
}
