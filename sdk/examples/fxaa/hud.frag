#version 450
layout(location = 0) in vec2 uv;
layout(location = 0) out vec4 colour;
layout(set = 0, binding = 0) uniform Frame {
    vec2 size;
    float seconds, mode;
    uvec4 labels[16]; // four strings of sixteen 4x7 glyphs
};

bool text(ivec2 pos, int row) {
    if (pos.x < 0 || pos.x >= 160 || pos.y < 0 || pos.y >= 14) return false;
    int i = pos.x / 10, x = (pos.x / 2) % 5;
    uint glyph = labels[4 * row + i / 4][i % 4];
    return x < 4 && (glyph & (1u << uint(27 - x - 4 * (pos.y / 2)))) != 0u;
}

void main() {
    ivec2 p = ivec2(uv * size);
    ivec2 dim = ivec2(size);
    ivec2 d = abs(p - dim / 2);
    bool split = mode == 0.0;
    vec3 amber = vec3(1, 0.70, 0.25), mint = vec3(0.32, 1, 0.92);
    vec3 panel = vec3(0.016, 0.027, 0.086);
    vec3 ink;
    // This pass loads the resolved image. Discard keeps all world pixels
    // outside the HUD, including those between the reticle's arms.
    if (p.y < 34) {
        bool raw = split ? p.x < dim.x / 2 : mode == 1.0;
        int centre = split ? (raw ? dim.x / 4 : 3 * dim.x / 4) : dim.x / 2;
        vec3 accent = raw ? amber : mint;
        ivec2 pos = p - ivec2(centre - (raw ? 14 : 19), 10);
        ink = text(pos, raw ? 0 : 1) || p.y == 33 ? accent : panel;
    } else if (p.y >= dim.y - 34) {
        int y = p.y - dim.y + 24;
        ink = panel;
        if (text(ivec2(p.x - 16, y), 2)) ink = vec3(1);
        if (text(ivec2(p.x - dim.x + 164, y), 3)) ink = mint;
    } else if ((d.x == 0 && d.y >= 4 && d.y <= 12) ||
               (d.y == 0 && d.x >= 4 && d.x <= 12) || d.x + d.y == 0) {
        ink = vec3(1);
    } else if (split && d.x == 0 && d.y > 18) {
        ink = vec3(0.93);
    } else discard;
    colour = vec4(ink, 1.0);
}
