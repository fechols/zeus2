/* Three.js device for wasm32 and wasm64. Matrices are column-major. Colours are
 * 0xRRGGBB in sRGB, rotations in radians and animation time in seconds. */
#ifndef ZEUS_THREE_H
#define ZEUS_THREE_H
#include <webpromise.h>
#include <webgpu/webgpu.h>
#ifdef __cplusplus
extern "C" {
#endif

typedef uint32_t ZeusThree;
typedef struct ZeusThreeRendererImpl *ZeusThreeRenderer;
enum {
    ZEUS_THREE_SCENE = 1,
    ZEUS_THREE_GROUP,
    ZEUS_THREE_MESH,
    ZEUS_THREE_PERSPECTIVE,
    ZEUS_THREE_ORTHOGRAPHIC,
    ZEUS_THREE_AMBIENT,
    ZEUS_THREE_DIRECTIONAL,
    ZEUS_THREE_POINT,
    ZEUS_THREE_SPOT,
    ZEUS_THREE_HEMISPHERE,
    ZEUS_THREE_BONE,
    ZEUS_THREE_SKINNED_MESH,
    ZEUS_THREE_OBJECT
};
enum {
    ZEUS_THREE_BOX = 1,
    ZEUS_THREE_PLANE,
    ZEUS_THREE_SPHERE,
    ZEUS_THREE_CYLINDER,
    ZEUS_THREE_CONE,
    ZEUS_THREE_TORUS
};
enum {
    ZEUS_THREE_VISIBLE = 1,
    ZEUS_THREE_CAST = 2,
    ZEUS_THREE_RECEIVE = 4,
    ZEUS_THREE_BASIC = 8,
    ZEUS_THREE_TRANSPARENT = 16,
    ZEUS_THREE_DOUBLE_SIDE = 32,
    ZEUS_THREE_QUATERNION = 64,
    ZEUS_THREE_SHADOWS = 128
};
typedef struct ZeusThreeProperties {
    ZeusThree id;
    uint32_t flags, color, secondary;
    /* Material map, normal, roughness, metalness, emissive and AO.
       A scene's first map is its prefiltered equirectangular environment. */
    WGPUTexture maps[6];
    float position[3], rotation[3], scale[3], quaternion[4], target[3];
    /* Mesh: opacity, metalness, roughness, alphaTest, normalScale, aoMapIntensity. Camera: constructor
       arguments. Light: intensity, distance, decay, angle, shadow bias,
       shadow camera half-width, shadow map size. Scene: environmentIntensity. */
    float params[8];
} ZeusThreeProperties;
ZeusThree zeusThreeCreate(uint32_t type);
ZeusThree zeusThreePrimitive(uint32_t type, float a, float b, float c, float d, float e);
/* Position and optional normal: xyz. UV: xy. Optional colour: linear RGBA.
   Pass NULL indices and zero indexCount for non-indexed triangles. */
ZeusThree zeusThreeGeometry(const float *positions, size_t vertices, const uint32_t *indices, size_t indexCount,
                            const float *normals, const float *uv, const float *colors);
/* Share the source mesh geometry without changing transforms or material. */
bool zeusThreeSetGeometry(ZeusThree mesh, ZeusThree source);
ZeusThree zeusThreeClone(ZeusThree node);
ZeusThree zeusThreeRetain(ZeusThree node);
void zeusThreeRelease(ZeusThree node);
bool zeusThreeAdd(ZeusThree parent, ZeusThree child);
bool zeusThreeRemove(ZeusThree parent, ZeusThree child);
/* Children and parent are borrowed. Adding retains the child. */
ZeusThree zeusThreeChild(ZeusThree node, uint32_t index);
ZeusThree zeusThreeParent(ZeusThree node);
/* Imported nodes use the same handles as ordinary scene nodes. Find and
   bone lookup return borrowed handles. Name lengths include the final NUL. */
uint32_t zeusThreeKind(ZeusThree node);
size_t zeusThreeName(ZeusThree node, char *out, size_t room);
uint32_t zeusThreeMaterialIndex(ZeusThree mesh);
size_t zeusThreeMaterialName(ZeusThree mesh, char *out, size_t room);
ZeusThree zeusThreeFind(ZeusThree root, const char *name);
ZeusThree zeusThreeBone(ZeusThree mesh, uint32_t index);
bool zeusThreeGet(ZeusThree node, ZeusThreeProperties *properties);
bool zeusThreeRead(const ZeusThree *nodes, size_t count, ZeusThreeProperties *out);
bool zeusThreeUpdate(const ZeusThreeProperties *properties, size_t count);
/* Local XYZ conversions used by the C++ and Rust rotation properties. */
void zeusThreeQuaternionFromEuler(const float rotation[3], float quaternion[4]);
void zeusThreeEulerFromQuaternion(const float quaternion[4], float rotation[3]);
/* Resolve the targets after synchronizing their transforms. */
bool zeusThreeUpdateTargets(ZeusThreeProperties *lights, const ZeusThree *targets, size_t count);
bool zeusThreeLookAt(ZeusThree node, float x, float y, float z, float quaternion[4]);
bool zeusThreeWorldMatrices(const ZeusThree *nodes, size_t count, float *out);
bool zeusThreeMatrixWorld(ZeusThree node, float out[16]);
/* Conservative world box of this subtree. min.xyz, max.xyz. */
bool zeusThreeBounds(ZeusThree node, float out[6]);
bool zeusThreeModelMatrix(ZeusThree model, const char *name, float out[16]);

/* A buffer contains self-contained glTF or GLB. A path may also reference
   other files in the cartridge relative to the model. */
WebPromise zeusThreeFromBufferAsync(WebBuffer model);
WebPromise zeusThreeLoadAsync(const char *url);
ZeusThree webPromiseTakeThreeModel(WebPromise promise);
uint32_t zeusThreeClipCount(ZeusThree model);
size_t zeusThreeClipName(ZeusThree model, uint32_t index, char *out, size_t room);
enum {
    ZEUS_THREE_UPDATE,
    ZEUS_THREE_SET_TIME,
    ZEUS_THREE_STOP_ALL,
    ZEUS_THREE_PLAY,
    ZEUS_THREE_STOP,
    ZEUS_THREE_PAUSE,
    ZEUS_THREE_TIME_SCALE,
    ZEUS_THREE_WEIGHT,
    ZEUS_THREE_LOOP,
    ZEUS_THREE_CROSS_FADE,
    ZEUS_THREE_RESET
};
enum { ZEUS_THREE_ONCE = 2200, ZEUS_THREE_REPEAT, ZEUS_THREE_PING_PONG };
bool zeusThreeAnimate(ZeusThree model, uint32_t command, uint32_t clip, uint32_t other, double value);

WebPromise zeusThreeInit(void);
ZeusThreeRenderer webPromiseTakeThreeRenderer(WebPromise promise);
void zeusThreeDispose(ZeusThreeRenderer renderer);
WGPUDevice zeusThreeDevice(ZeusThreeRenderer renderer);
WebPromise zeusThreeTextureAsync(ZeusThreeRenderer renderer, const char *url);
WGPUTexture webPromiseTakeThreeTexture(WebPromise promise);
WGPUTexture zeusThreeRenderTarget(ZeusThreeRenderer renderer, uint32_t width, uint32_t height);
/* A NULL target draws to the screen and presents it. */
bool zeusThreeRender(ZeusThreeRenderer renderer, ZeusThree scene, ZeusThree camera, WGPUTexture target, bool load);
/* Direct WebGPU composition. No pass may be open. The game submits. */
bool zeusThreePrepare(WGPUTextureFormat format);
bool zeusThreeEncode(ZeusThree scene, ZeusThree camera, WGPUCommandEncoder encoder, WGPUTexture target, bool load);
#ifdef __cplusplus
}
#endif
#endif
