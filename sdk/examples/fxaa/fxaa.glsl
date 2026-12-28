// Spatial FXAA for a display-encoded colour buffer. Supply a clamp-to-edge
// linear sampler and the reciprocal size of the input, in game pixels.
// Based on Timothy Lottes, FXAA (NVIDIA, 2011), sections 3-5.
float luma(vec3 c) { return dot(c, vec3(0.299, 0.587, 0.114)); }
float lightAt(texture2D image, sampler bilinear, vec2 p) { return luma(textureLod(sampler2D(image, bilinear), p, 0.0).rgb); }

vec3 fxaa(texture2D image, sampler bilinear, vec2 p, vec2 texel) {
    vec3 centre = textureLod(sampler2D(image, bilinear), p, 0.0).rgb;
    vec2 dx = vec2(texel.x, 0), dy = vec2(0, texel.y);
    float m = luma(centre);
    float n = lightAt(image, bilinear, p - dy), s = lightAt(image, bilinear, p + dy);
    float w = lightAt(image, bilinear, p - dx), e = lightAt(image, bilinear, p + dx);
    float hi = max(m, max(max(n, s), max(e, w)));
    float lo = min(m, min(min(n, s), min(e, w)));
    float range = hi - lo;
    if (range < max(0.04, hi * 0.125)) return centre;

    // Estimate curvature across each axis, then walk along the edge.
    float nw = lightAt(image, bilinear, p - dx - dy), ne = lightAt(image, bilinear, p + dx - dy);
    float sw = lightAt(image, bilinear, p - dx + dy), se = lightAt(image, bilinear, p + dx + dy);
    float h = abs(nw + sw - 2*w) + 2*abs(n + s - 2*m) + abs(ne + se - 2*e);
    float v = abs(nw + ne - 2*n) + 2*abs(w + e - 2*m) + abs(sw + se - 2*s);
    bool horizontal = h >= v;
    vec2 along = horizontal ? dx : dy;
    vec2 across = horizontal ? dy : dx;
    float a = horizontal ? n : w, b = horizontal ? s : e;
    bool flip = abs(a - m) > abs(b - m);
    if (flip) across = -across;
    float other = flip ? a : b;
    float midpoint = 0.5 * (other + m);
    float threshold = 0.25 * abs(other - m);
    vec2 edge = p + 0.5 * across;
    float left = 0, right = 0, dl = 0, dr = 0;
    for (int i = 0; i < 8; ++i) {
        if (abs(dl) < threshold) dl = lightAt(image, bilinear, edge - (++left) * along) - midpoint;
        if (abs(dr) < threshold) dr = lightAt(image, bilinear, edge + (++right) * along) - midpoint;
        if (abs(dl) >= threshold && abs(dr) >= threshold) break;
    }

    // Only shift toward the opposite side of the edge. Blend isolated
    // subpixel features using the contrast with the surrounding eight taps.
    float shift = 0.0;
    if ((left < right ? dl : dr) * (m - midpoint) < 0.0)
        shift = 0.5 - min(left, right) / (left + right);
    float mean = (2.0 * (n + e + s + w) + ne + se + sw + nw) / 12.0;
    float sub = smoothstep(0.0, range, abs(mean - m));
    return textureLod(sampler2D(image, bilinear), p + across * max(shift, 0.75 * sub * sub), 0.0).rgb;
}
