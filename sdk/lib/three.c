#include <zeus_three.h>
#include <web.h>
#include <webgpu_ext.h>
#include "webgpu_calls.h"
#include "promise.h"
#include <stddef.h>
#include <stdio.h>
#include <math.h>
#include <stdlib.h>
#include <string.h>

/* See gpu::three::three_call. */
#define CALL(...) __wgpu_call(0x1010, (const uint64_t[]){__VA_ARGS__}, sizeof((uint64_t[]){__VA_ARGS__}) / 8)
#define PTR(x) ((uintptr_t)(x))
_Static_assert(sizeof(ZeusThreeProperties) == 112 + 6 * sizeof(WGPUTexture), "Three.js property ABI");
_Static_assert(offsetof(ZeusThreeProperties, position) == 16 + 6 * sizeof(WGPUTexture), "Three.js transform ABI");
ZeusThree zeusThreeCreate(uint32_t kind) { return CALL(1, kind); }
ZeusThree zeusThreePrimitive(uint32_t k, float a, float b, float c, float d, float e) {
    return CALL(2, k, __wgpu_f32(a), __wgpu_f32(b), __wgpu_f32(c), __wgpu_f32(d), __wgpu_f32(e));
}
ZeusThree zeusThreeGeometry(const float *p, size_t n, const uint32_t *i, size_t m, const float *norm, const float *uv,
                            const float *color) {
    return p && (i || !m) ? CALL(3, PTR(p), n, PTR(i), m, PTR(norm), PTR(uv), PTR(color)) : 0;
}
bool zeusThreeSetGeometry(ZeusThree mesh, ZeusThree source) { return CALL(24, mesh, source); }
ZeusThree zeusThreeClone(ZeusThree h) { return CALL(4, h); }
ZeusThree zeusThreeRetain(ZeusThree h) { return CALL(5, h); }
void zeusThreeRelease(ZeusThree h) {
    if (h)
        CALL(6, h);
}
bool zeusThreeAdd(ZeusThree p, ZeusThree c) { return CALL(7, p, c); }
bool zeusThreeRemove(ZeusThree p, ZeusThree c) { return CALL(8, p, c); }
bool zeusThreeUpdate(const ZeusThreeProperties *p, size_t n) { return !n || (p && CALL(9, PTR(p), n)); }
uint32_t zeusThreeKind(ZeusThree h) { return CALL(21, h, 0); }
size_t zeusThreeName(ZeusThree h, char *out, size_t n) { return CALL(21, h, 1, PTR(out), n); }
uint32_t zeusThreeMaterialIndex(ZeusThree h) { return CALL(21, h, 2); }
ZeusThree zeusThreeBone(ZeusThree h, uint32_t index) { return CALL(21, h, 3, index); }
size_t zeusThreeMaterialName(ZeusThree h, char *out, size_t n) { return CALL(21, h, 4, PTR(out), n); }
ZeusThree zeusThreeFind(ZeusThree root, const char *name) {
    if (!root || !name)
        return 0;
    char local[1025];
    if (zeusThreeName(root, local, sizeof local) && !strcmp(local, name))
        return root;
    for (unsigned i = 0;; i++) {
        ZeusThree child = zeusThreeChild(root, i);
        if (!child)
            return 0;
        ZeusThree match = zeusThreeFind(child, name);
        if (match)
            return match;
    }
}
bool zeusThreeRead(const ZeusThree *nodes, size_t count, ZeusThreeProperties *out) {
    return !count || (nodes && out && CALL(23, PTR(nodes), count, PTR(out)));
}
bool zeusThreeGet(ZeusThree h, ZeusThreeProperties *p) { return p && CALL(10, h, PTR(p)); }
ZeusThree zeusThreeChild(ZeusThree h, uint32_t i) { return CALL(11, h, i); }
ZeusThree zeusThreeParent(ZeusThree h) { return CALL(11, h, UINT32_MAX); }
void zeusThreeQuaternionFromEuler(const float r[3], float q[4]) {
    double x = r[0] * .5, y = r[1] * .5, z = r[2] * .5;
    double c1 = cos(x), c2 = cos(y), c3 = cos(z), s1 = sin(x), s2 = sin(y), s3 = sin(z);
    q[0] = s1 * c2 * c3 + c1 * s2 * s3;
    q[1] = c1 * s2 * c3 - s1 * c2 * s3;
    q[2] = c1 * c2 * s3 + s1 * s2 * c3;
    q[3] = c1 * c2 * c3 - s1 * s2 * s3;
}
void zeusThreeEulerFromQuaternion(const float q[4], float r[3]) {
    double x = q[0], y = q[1], z = q[2], w = q[3];
    double m13 = 2 * (x * z + w * y);
    r[1] = asin(fmin(1., fmax(-1., m13)));
    if (fabs(m13) < .9999999) {
        r[0] = atan2(2 * (x * w - y * z), 1 - 2 * (x * x + y * y));
        r[2] = atan2(2 * (z * w - x * y), 1 - 2 * (y * y + z * z));
    } else {
        r[0] = atan2(2 * (y * z + x * w), 1 - 2 * (x * x + z * z));
        r[2] = 0;
    }
}
bool zeusThreeUpdateTargets(ZeusThreeProperties *lights, const ZeusThree *targets, size_t n) {
    if (!n)
        return true;
    if (!lights || !targets || n > 8192)
        return false;
    float *world = malloc(n * 16 * sizeof(float));
    if (!world)
        return false;
    bool ok = zeusThreeWorldMatrices(targets, n, world);
    if (ok) {
        for (size_t i = 0; i < n; ++i)
            memcpy(lights[i].target, world + i * 16 + 12, 3 * sizeof(float));
        ok = zeusThreeUpdate(lights, n);
    }
    free(world);
    return ok;
}
bool zeusThreeLookAt(ZeusThree h, float x, float y, float z, float out[4]) {
    return out && CALL(19, h, __wgpu_f32(x), __wgpu_f32(y), __wgpu_f32(z), PTR(out));
}
bool zeusThreeWorldMatrices(const ZeusThree *nodes, size_t count, float *out) {
    return !count || (nodes && out && CALL(20, PTR(nodes), count, PTR(out)));
}
bool zeusThreeMatrixWorld(ZeusThree h, float out[16]) { return out && CALL(12, h, PTR(out)); }
bool zeusThreeAnimate(ZeusThree h, uint32_t op, uint32_t clip, uint32_t other, double value) {
    return CALL(13, h, op, clip, other, __wgpu_f64(value));
}
uint32_t zeusThreeClipCount(ZeusThree h) { return CALL(14, h, UINT32_MAX); }
size_t zeusThreeClipName(ZeusThree h, uint32_t i, char *p, size_t n) { return CALL(14, h, i, PTR(p), n); }
bool zeusThreePrepare(WGPUTextureFormat f) { return CALL(15, f); }
bool zeusThreeEncode(ZeusThree scene, ZeusThree camera, WGPUCommandEncoder enc, WGPUTexture target, bool load) {
    return CALL(16, scene, camera, PTR(enc), PTR(target), load);
}
bool zeusThreeBounds(ZeusThree h, float out[6]) { return out && CALL(18, h, PTR(out)); }
bool zeusThreeModelMatrix(ZeusThree h, const char *name, float out[16]) {
    return name && out && CALL(17, h, PTR(name), strlen(name), PTR(out));
}

static void dropModel(uintptr_t model) { zeusThreeRelease(model); }
ZeusThree webPromiseTakeThreeModel(WebPromise p) { return __web_take(p, dropModel); }
WebPromise zeusThreeFromBufferAsync(WebBuffer b) {
    uint64_t id = b;
    return __web_prepare(PREP_THREE_MODEL, &id, 1, dropModel);
}
static void then(WebPromise next, WebCallback cb, void *user) {
    if (!webPromiseThen(next, cb, user))
        cb(NULL, user);
    webPromiseRelease(next);
}
WebPromise zeusThreeLoadAsync(const char *url) {
    if (!url)
        return __web_rejected(WEB_INVALID);
    uint64_t args[] = {PTR(url), strlen(url)};
    return __web_prepare(PREP_THREE_MODEL, args, 2, dropModel);
}

struct ZeusThreeRendererImpl {
    WGPUInstance instance;
    WGPUDevice device;
    WGPUQueue queue;
    WGPUSurface surface;
    unsigned width, height;
    WebPromise init;
};
void zeusThreeDispose(ZeusThreeRenderer r) {
    if (!r)
        return;
    if (r->surface)
        wgpuSurfaceRelease(r->surface);
    if (r->queue)
        wgpuQueueRelease(r->queue);
    if (r->device)
        wgpuDeviceRelease(r->device);
    if (r->instance)
        wgpuInstanceRelease(r->instance);
    free(r);
}
static void dropRenderer(uintptr_t r) { zeusThreeDispose((ZeusThreeRenderer)r); }
WGPUDevice zeusThreeDevice(ZeusThreeRenderer r) { return r ? r->device : NULL; }
ZeusThreeRenderer webPromiseTakeThreeRenderer(WebPromise p) { return (ZeusThreeRenderer)__web_take(p, dropRenderer); }
static void failed(ZeusThreeRenderer r) {
    __web_resolve(r->init, WEB_REFUSED, 0, NULL);
    zeusThreeDispose(r);
}
static void configure(ZeusThreeRenderer r) {
    WGPUSurfaceConfiguration c = WGPU_SURFACE_CONFIGURATION_INIT;
    c.device = r->device;
    c.format = WGPUTextureFormat_RGBA8Unorm;
    c.width = r->width = windowInnerWidth();
    c.height = r->height = windowInnerHeight();
    wgpuSurfaceConfigure(r->surface, &c);
}
static void deviceReady(WGPURequestDeviceStatus status, WGPUDevice dev, WGPUStringView msg, void *a, void *b) {
    ZeusThreeRenderer r = a;
    if (!dev) {
        failed(r);
        return;
    }
    r->device = dev;
    r->queue = wgpuDeviceGetQueue(dev);
    WGPUSurfaceDescriptor d = WGPU_SURFACE_DESCRIPTOR_INIT;
    r->surface = wgpuInstanceCreateSurface(r->instance, &d);
    if (!r->surface || !r->queue || !zeusThreePrepare(WGPUTextureFormat_RGBA8Unorm)) {
        failed(r);
        return;
    }
    configure(r);
    __web_resolve(r->init, WEB_OK, PTR(r), dropRenderer);
    r->init = NULL;
}
static void adapterReady(WGPURequestAdapterStatus status, WGPUAdapter adapter, WGPUStringView msg, void *a, void *b) {
    if (!adapter) {
        failed(a);
        return;
    }
    WGPUFeatureName available[] = {WGPUFeatureName_TextureCompressionBC, WGPUFeatureName_TextureCompressionETC2,
                                   WGPUFeatureName_TextureCompressionASTC};
    WGPUFeatureName features[3];
    WGPUDeviceDescriptor desc = WGPU_DEVICE_DESCRIPTOR_INIT;
    for (size_t i = 0; i < 3; i++)
        if (wgpuAdapterHasFeature(adapter, available[i]))
            features[desc.requiredFeatureCount++] = available[i];
    desc.requiredFeatures = features;
    WGPURequestDeviceCallbackInfo cb = WGPU_REQUEST_DEVICE_CALLBACK_INFO_INIT;
    cb.mode = WGPUCallbackMode_AllowProcessEvents;
    cb.callback = deviceReady;
    cb.userdata1 = a;
    wgpuAdapterRequestDevice(adapter, &desc, cb);
    wgpuAdapterRelease(adapter);
}
WebPromise zeusThreeInit(void) {
    ZeusThreeRenderer r = calloc(1, sizeof *r);
    if (!r)
        return NULL;
    WebPromise p = r->init = __web_new(NULL);
    if (!p) {
        free(r);
        return NULL;
    }
    r->instance = wgpuCreateInstance(NULL);
    if (!r->instance) {
        failed(r);
        return p;
    }
    WGPURequestAdapterCallbackInfo cb = WGPU_REQUEST_ADAPTER_CALLBACK_INFO_INIT;
    cb.mode = WGPUCallbackMode_AllowProcessEvents;
    cb.callback = adapterReady;
    cb.userdata1 = r;
    wgpuInstanceRequestAdapter(r->instance, NULL, cb);
    return p;
}
WGPUTexture zeusThreeRenderTarget(ZeusThreeRenderer r, uint32_t width, uint32_t height) {
    if (!r)
        return NULL;
    WGPUTextureDescriptor d = WGPU_TEXTURE_DESCRIPTOR_INIT;
    d.size = (WGPUExtent3D){width, height, 1};
    /* Store display colours once. Sampling this target returns linear RGB. */
    d.format = WGPUTextureFormat_RGBA8UnormSrgb;
    d.usage = WGPUTextureUsage_RenderAttachment | WGPUTextureUsage_TextureBinding | WGPUTextureUsage_CopySrc;
    return wgpuDeviceCreateTexture(r->device, &d);
}
bool zeusThreeRender(ZeusThreeRenderer r, ZeusThree scene, ZeusThree camera, WGPUTexture target, bool load) {
    if (!r)
        return false;
    WGPUSurfaceTexture current = WGPU_SURFACE_TEXTURE_INIT;
    if (!target) {
        if (r->width != windowInnerWidth() || r->height != windowInnerHeight())
            configure(r);
        wgpuSurfaceGetCurrentTexture(r->surface, &current);
        target = current.texture;
    }
    if (!target)
        return false;
    WGPUCommandEncoder e = wgpuDeviceCreateCommandEncoder(r->device, NULL);
    bool ok = e && zeusThreeEncode(scene, camera, e, target, load);
    WGPUCommandBuffer cmds = ok ? wgpuCommandEncoderFinish(e, NULL) : NULL;
    if (cmds) {
        wgpuQueueSubmit(r->queue, 1, &cmds);
        wgpuCommandBufferRelease(cmds);
    } else
        ok = false;
    if (e)
        wgpuCommandEncoderRelease(e);
    if (current.texture) {
        if (ok)
            ok = wgpuSurfacePresent(r->surface) == WGPUStatus_Success;
        wgpuTextureRelease(current.texture);
    }
    return ok;
}

/* Fetch each mip through Zeus's existing transcoder. The job owns GPU
   references independently of the lifetime of the renderer. */
typedef struct {
    WebPromise result;
    WGPUDevice device;
    WGPUQueue queue;
    WGPUTexture texture;
    TextureInfo info;
    uint32_t level;
    char url[];
} TextureJob;

static void dropTexture(uintptr_t t) { wgpuTextureRelease((WGPUTexture)t); }
WGPUTexture webPromiseTakeThreeTexture(WebPromise p) { return (WGPUTexture)__web_take(p, dropTexture); }
static void finishTexture(TextureJob *j, WebError e) {
    if (e && j->texture)
        wgpuTextureRelease(j->texture);
    __web_resolve(j->result, e, e ? 0 : PTR(j->texture), e ? NULL : dropTexture);
    wgpuDeviceRelease(j->device);
    wgpuQueueRelease(j->queue);
    free(j);
}
static void gotMip(WebPromise p, void *user);
static void nextMip(WebPromise p, void *user) {
    TextureJob *j = user;
    if (webPromiseGetError(p) || j->level == j->info.mipLevelCount) {
        finishTexture(j, webPromiseGetError(p));
        return;
    }
    snprintf(strchr(j->url, '?'), 32, "?level=%u", j->level);
    then(fetchArrayBuffer(j->url), gotMip, j);
}
static void gotMip(WebPromise p, void *user) {
    TextureJob *j = user;
    WebBuffer b = webPromiseTakeBuffer(p);
    if (!b) {
        finishTexture(j, webPromiseGetError(p));
        return;
    }
    uint32_t w = j->info.width >> j->level, h = j->info.height >> j->level;
    if (!w)
        w = 1;
    if (!h)
        h = 1;
    bool blocks = j->info.format >= WGPUTextureFormat_BC1RGBAUnorm;
    if (blocks) {
        w = (w + 3) & ~3u;
        h = (h + 3) & ~3u;
    }
    WGPUTexelCopyBufferLayout layout = WGPU_TEXEL_COPY_BUFFER_LAYOUT_INIT;
    layout.rowsPerImage = blocks ? h / 4 : h;
    layout.bytesPerRow = webBufferSize(b) / layout.rowsPerImage;
    WGPUTexelCopyTextureInfo to = WGPU_TEXEL_COPY_TEXTURE_INFO_INIT;
    to.texture = j->texture;
    to.mipLevel = j->level++;
    WGPUExtent3D size = {w, h, 1};
    then(webQueueWriteTextureAsync(j->queue, &to, b, &layout, &size), nextMip, j);
    webBufferRelease(b);
}
static void gotInfo(WebPromise p, void *user) {
    TextureJob *j = user;
    WebBuffer b = webPromiseTakeBuffer(p);
    if (!b) {
        finishTexture(j, webPromiseGetError(p));
        return;
    }
    size_t n = webBufferRead(b, 0, &j->info, sizeof j->info);
    webBufferRelease(b);
    if (n != sizeof j->info || j->info.layers != 1 || !j->info.mipLevelCount || j->info.mipLevelCount > 32) {
        finishTexture(j, WEB_INVALID);
        return;
    }
    WGPUTextureDescriptor d = WGPU_TEXTURE_DESCRIPTOR_INIT;
    d.size = (WGPUExtent3D){j->info.width, j->info.height, 1};
    d.format = j->info.format;
    d.usage = WGPUTextureUsage_TextureBinding | WGPUTextureUsage_CopyDst;
    d.mipLevelCount = j->info.mipLevelCount;
    j->texture = wgpuDeviceCreateTexture(j->device, &d);
    if (!j->texture) {
        finishTexture(j, WEB_REFUSED);
        return;
    }
    nextMip(p, j);
}
WebPromise zeusThreeTextureAsync(ZeusThreeRenderer r, const char *url) {
    if (!r || !url || strchr(url, '?') || strlen(url) > 4096)
        return __web_rejected(WEB_INVALID);
    const char *ext = strrchr(url, '.');
    if (ext && (!strcmp(ext, ".png") || !strcmp(ext, ".jpg") || !strcmp(ext, ".jpeg"))) {
        uint64_t args[] = {PTR(url), strlen(url)};
        return __web_prepare(PREP_THREE_IMAGE, args, 2, dropTexture);
    }
    TextureJob *j = calloc(1, sizeof *j + strlen(url) + 32);
    if (!j)
        return NULL;
    WebPromise result = j->result = __web_new(NULL);
    if (!result) {
        free(j);
        return NULL;
    }
    wgpuDeviceAddRef(j->device = r->device);
    wgpuQueueAddRef(j->queue = r->queue);
    strcpy(j->url, url);
    strcat(j->url, "?info");
    then(fetchArrayBuffer(j->url), gotInfo, j);
    return result;
}
