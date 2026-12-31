// Mirrors Frame, Light and Instance in render.rs.
struct Light {
    vec4 positionKind;
    vec4 directionRange;
    vec4 radianceDecay;
    vec4 groundCone;
};
layout(set=0,binding=0,std140) uniform Frame {
    mat4 camera;
    mat4 sun;
    vec4 eye;
    vec4 viewDirection; // camera +Z, orthographic flag
    vec4 parameters; // Light count, shadow light + 1, depth bias, environment intensity
    Light lights[16];
} frame;
struct Instance {
    mat4 model;
    vec4 color;
    vec4 emission; // RGB, occlusion strength
    vec4 surface; // roughness, metalness, alpha cutoff, normal scale
    uvec4 options; // flags, first bone + 1, map bits, Y flip bits
};
layout(set=0,binding=1,std430) readonly buffer Objects { Instance objects[]; };
