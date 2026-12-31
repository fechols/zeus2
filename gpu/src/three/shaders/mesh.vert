#version 460
#include "frame.glsl"
layout(set=0,binding=2,std430) readonly buffer Skin { mat4 bones[]; };
layout(location=0) in vec3 position;
layout(location=1) in vec3 normal;
layout(location=2) in vec2 uv;
layout(location=3) in vec4 color;
layout(location=4) in uvec4 joints;
layout(location=5) in vec4 weights;
layout(location=0) out vec2 texCoord;
layout(location=1) out vec4 tint;
layout(location=2) flat out uint index;
#ifndef SHADOW
layout(location=3) out vec3 point;
layout(location=4) out vec3 worldNormal;
#endif
void main() {
    index=gl_InstanceIndex;
    Instance obj=objects[index];
    mat4 m=obj.model;
    if(obj.options.y>0u) {
        uvec4 j=joints+(obj.options.y-1u);
        mat4 skin=bones[j.x]*weights.x+bones[j.y]*weights.y+bones[j.z]*weights.z+bones[j.w]*weights.w;
        m=m*skin;
    }
    texCoord=uv;
    tint=color*obj.color;
    vec4 world=m*vec4(position,1);
#ifdef SHADOW
    gl_Position=frame.sun*world;
#else
    gl_Position=frame.camera*world;
    point=world.xyz;
    worldNormal=transpose(inverse(mat3(m)))*normal;
#endif
}
