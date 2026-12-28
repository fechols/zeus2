#version 450
// A deliberately aliased scene. The thin rails and rotating box edges
// provide high-contrast diagonals at a variety of angles.
layout(location = 0) in vec2 uv;
layout(location = 0) out vec4 colour;
layout(set = 0, binding = 0) uniform Frame { vec2 size; float seconds, mode; };

mat2 turn(float angle) {
    float s = sin(angle), c = cos(angle);
    return mat2(c, -s, s, c);
}

vec3 backdrop(vec2 p) {
    float y = p.y + 0.11;
    vec3 night = vec3(0.018, 0.035, 0.11);
    vec3 sky = night + vec3(0.36, 0.10, 0.37) * exp(-abs(y) * 6.0);
    vec2 sun = p - vec2(-0.52, 0.1);
    sky += vec3(0.45, 0.11, 0.06) * exp(-6.0 * length(sun));
    if (length(sun) < 0.155 && (sun.y > 0.0 || fract(sun.y * 55.0) > -sun.y * 4.0))
        sky = mix(vec3(1, 0.13, 0.41), vec3(1, 0.93, 0.50), 3.1 * sun.y + 0.5);
    vec2 star = floor(p * 360.0);
    if (fract(sin(dot(star, vec2(12.9898, 78.233))) * 43758.5) > 0.997)
        sky += 0.55 * smoothstep(0.1, 0.4, y);

    float peaks = 0.07 * abs(sin(9*p.x)) + 0.065 * abs(sin(17*p.x + 0.7));
    peaks += 0.011 * sin(75*p.x) + 0.008 * cos(188*p.x);
    if (y < peaks) sky = night + vec3(0.14, 0.04, 0.19) * exp(-30.0 * (peaks - y));
    if (y >= 0.0) return sky;

    vec2 floorUV = vec2(p.x, 1.0) / -y;
    floorUV.y += seconds * 1.5;
    vec2 line = abs(fract(floorUV + 0.5) - 0.5);
    float nearest = min(line.x, line.y);
    vec3 grid = mix(vec3(0.22, 0.65, 1.0), vec3(1.0, 0.19, 0.56), -2.2 * y);
    return night + grid * (0.20 * exp(-20.0 * nearest) + (nearest < 0.009 ? 0.8 : 0.0))
                 * smoothstep(0.02, 0.22, -y);
}

void main() {
    vec2 p = (uv - 0.5) * vec2(size.x / size.y, -1);
    vec3 rgb = backdrop(p);
    // Transform a camera ray into the cube's local space and intersect
    // the three pairs of planes. Colour each face and inset a bright rim.
    vec3 eye = vec3(0, -0.08 * sin(seconds), 4.4);
    vec3 dir = vec3(p, -1.17);
    mat2 yaw = turn(0.43 * seconds + 0.71);
    mat2 roll = turn(0.31 * seconds + 0.38);
    eye.xz = yaw * eye.xz; dir.xz = yaw * dir.xz;
    eye.yz = roll * eye.yz; dir.yz = roll * dir.yz;
    vec3 t0 = (-0.82 - eye) / dir, t1 = (0.82 - eye) / dir;
    vec3 near = min(t0, t1), far = max(t0, t1);
    float t = max(near.x, max(near.y, near.z));
    if (t < min(far.x, min(far.y, far.z))) {
        vec3 hit = (eye + t * dir) / 0.82;
        vec2 face = t == near.x ? hit.yz : t == near.y ? hit.zx : hit.xy;
        vec3 paint = t == near.x ? vec3(0.02, 0.87, 0.94)
                   : t == near.y ? vec3(1, 0.29, 0.17) : vec3(0.51, 0.29, 1);
        float rim = max(abs(face.x), abs(face.y));
        float diamond = abs(face.x) + abs(face.y);
        rgb = paint * (0.32 + 0.23 * face.y + 0.21 * face.x) + vec3(0.015, 0.02, 0.08);
        if (rim > 0.84 || diamond < 0.55) rgb = vec3(0.026, 0.035, 0.13);
        if (rim > 0.95 || abs(rim - 0.80) < 0.012 || diamond < 0.40) rgb = paint;
        if (rim > 0.987 || abs(diamond - 0.53) < 0.017 || diamond < 0.21) rgb = vec3(1);
    }
    colour = vec4(rgb, 1.0);
}
