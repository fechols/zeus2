#version 460
#include "frame.glsl"
layout(location=0) in vec2 texCoord;
layout(location=1) in vec4 tint;
layout(location=2) flat in uint index;
layout(set=1,binding=0) uniform sampler baseFilter;
layout(set=1,binding=1) uniform texture2D baseMap;
vec2 uvFor(Instance obj, uint bit) {
    return (obj.options.w & bit) != 0u ? vec2(texCoord.x, 1.0 - texCoord.y) : texCoord;
}
#ifndef SHADOW
layout(location=3) in vec3 point;
layout(location=4) in vec3 worldNormal;
layout(location=0) out vec4 outputColor;
layout(set=1,binding=2) uniform texture2D normalMap;
layout(set=1,binding=3) uniform texture2D roughMap;
layout(set=1,binding=4) uniform texture2D metalMap;
layout(set=1,binding=5) uniform texture2D emissionMap;
layout(set=1,binding=6) uniform texture2D aoMap;
layout(set=2,binding=0) uniform texture2D depthMap;
layout(set=2,binding=1) uniform samplerShadow compareDepth;
layout(set=2,binding=2) uniform texture2D environment;
layout(set=1,binding=7) uniform sampler normalFilter;
layout(set=1,binding=8) uniform sampler roughFilter;
layout(set=1,binding=9) uniform sampler metalFilter;
layout(set=1,binding=10) uniform sampler emissionFilter;
layout(set=1,binding=11) uniform sampler aoFilter;
layout(set=2,binding=3) uniform sampler envFilter;
const float PI=3.14159265;
float shadow() {
    vec4 p=frame.sun*vec4(point,1);
    vec3 q=p.xyz/p.w;
    q.xy=q.xy*vec2(0.5,-0.5)+0.5;
    if(any(lessThan(q,vec3(0)))||any(greaterThan(q,vec3(1)))) return 1;
    q.z+=frame.parameters.z;
    return texture(sampler2DShadow(depthMap,compareDepth),q);
}
vec3 sky(vec3 dir,float rough) {
    vec2 uv=vec2(atan(dir.z,dir.x)/(2.*PI)+.5,acos(clamp(dir.y,-1.,1.))/PI);
    float levels=float(textureQueryLevels(sampler2D(environment,envFilter))-1);
    return textureLod(sampler2D(environment,envFilter),uv,rough*levels).rgb*frame.parameters.w;
}
vec3 srgb(vec3 c) {
    return mix(12.92*c,1.055*pow(max(c,vec3(0)),vec3(1./2.4))-.055,greaterThan(c,vec3(.0031308)));
}
// GGX distribution, correlated Smith visibility, Schlick Fresnel.
vec3 shade(Instance o,vec3 base,bool front) {
    if((o.options.x&8u)!=0u)return base;
    vec3 n=normalize(worldNormal);
    if(!front)n=-n;
    if((o.options.z&2u)!=0u){
        vec3 dx=dFdx(point),dy=dFdy(point);
        vec2 uv=uvFor(o,2u);
        vec2 tx=dFdx(uv),ty=dFdy(uv);
        vec3 a=cross(dy,n),b=cross(n,dx);
        vec3 t=a*tx.x+b*ty.x,bitangent=a*tx.y+b*ty.y;
        float s=inversesqrt(max(max(dot(t,t),dot(bitangent,bitangent)),1e-12));
        vec3 normal=texture(sampler2D(normalMap,normalFilter),uv).xyz*2.-1.;
        normal.xy*=o.surface.w;
        n=normalize(mat3(t*s,bitangent*s,n)*normal);
    }
    vec3 v=frame.viewDirection.w>0. ? frame.viewDirection.xyz : normalize(frame.eye.xyz-point);
    float nv=max(dot(n,v),.0001);
    float rough=clamp(o.surface.x*texture(sampler2D(roughMap,roughFilter),uvFor(o,4u)).g,.0525,1.);
    float metal=o.surface.y*texture(sampler2D(metalMap,metalFilter),uvFor(o,8u)).b;
    float ao=texture(sampler2D(aoMap,aoFilter),uvFor(o,32u)).r;
    ao=mix(1.,ao,o.emission.w);
    vec3 f0=mix(vec3(.04),base,metal);
    vec3 diffuse=base*(1.-metal);
    vec3 result=o.emission.rgb*texture(sampler2D(emissionMap,emissionFilter),uvFor(o,16u)).rgb;
    float a2=rough*rough*rough*rough;
    for(int i=0;i<int(frame.parameters.x);i++){
        Light l=frame.lights[i];
        int kind=int(l.positionKind.w);
        vec3 radiance=l.radianceDecay.xyz;
        if(kind==6 || kind==10){
            if(kind==10)radiance=mix(l.groundCone.xyz,radiance,.5+.5*dot(n,normalize(l.positionKind.xyz)));
            result+=radiance*diffuse*ao/PI;
            continue;
        }
        vec3 L=l.directionRange.xyz;
        if(kind==8||kind==9){
            vec3 delta=l.positionKind.xyz-point;
            float d=max(length(delta),.001);
            L=delta/d;
            radiance/=max(pow(d,l.radianceDecay.w),.01);
            float range=l.directionRange.w;
            if(range>0.)radiance*=pow(clamp(1.-pow(d/range,4.),0.,1.),2.);
            if(kind==9)radiance*=smoothstep(l.groundCone.w,l.groundCone.w+.025,dot(L,l.directionRange.xyz));
        }
        float nl=max(dot(n,L),0.);
        if(nl<=0.)continue;
        if(i+1==int(frame.parameters.y)&&(o.options.x&4u)!=0u)radiance*=shadow();
        vec3 h=normalize(v+L);
        float nh=max(dot(n,h),0.);
        vec3 f=f0+(1.-f0)*pow(1.-max(dot(v,h),0.),5.);
        float denom=nh*nh*(a2-1.)+1.;
        float D=a2/(PI*denom*denom);
        float vis=.5/max(nl*sqrt(nv*nv*(1.-a2)+a2)+nv*sqrt(nl*nl*(1.-a2)+a2),1e-5);
        result+=radiance*nl*((1.-f)*diffuse/PI+D*vis*f);
    }
    if(frame.parameters.w>0.){
        vec3 f=f0+(max(vec3(1.-rough),f0)-f0)*pow(1.-nv,5.);
        result+=ao*(sky(n,1.)*diffuse*(1.-f)+sky(reflect(-v,n),rough)*f);
    }
    return result;
}
#endif
void main(){
    Instance obj=objects[index];
    vec4 c=tint*texture(sampler2D(baseMap,baseFilter),uvFor(obj,1u));
    bool front=gl_FrontFacing != ((obj.options.x&256u)!=0u);
    if(c.a<obj.surface.z || ((obj.options.x&32u)==0u && !front))discard;
#ifndef SHADOW
    vec3 rgb=shade(obj,c.rgb,front);
    if(frame.eye.w==0.)rgb=srgb(rgb);
    outputColor=vec4(rgb,(obj.options.x&16u)!=0u?c.a:1.);
#endif
}
