/* Small startup batch for the graphics examples. Device creation and asset
   loading overlap. Nothing reads a buffer before its completion. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static struct Asset {
    char name[96];
    WebBuffer bytes;
} assets[32];
static unsigned total, outstanding;
static int setup(void);
static void ready_part(void) {
    if (!--outstanding && setup())
        webReady(1);
}
static void preload(const char *name);
static void loaded(WebPromise p, void *userdata) {
    struct Asset *a = userdata;
    a->bytes = webPromiseTakeBuffer(p);
    if (!a->bytes && strcmp(a->name, "config.txt")) {
        webReady(1);
        return;
    }
    if (strstr(a->name, "?info")) {
        TextureInfo info;
        if (webBufferRead(a->bytes, 0, &info, sizeof info) != sizeof info) {
            webReady(1);
            return;
        }
        for (unsigned i = 0; i < info.mipLevelCount; i++) {
            char name[64];
            snprintf(name, sizeof name, "picture.ktx2?level=%u", i);
            preload(name);
        }
    }
    ready_part();
}
static void preload(const char *name) {
    if (total == 32)
        exit(1);
    struct Asset *a = &assets[total++];
    snprintf(a->name, sizeof a->name, "%s", name);
    outstanding++;
    WebPromise p = fetchArrayBuffer(name);
    if (!webPromiseThen(p, loaded, a))
        exit(1);
    webPromiseRelease(p);
}
static void *take_asset(const char *url, size_t *size) {
    *size = 0;
    for (unsigned i = 0; i < total; i++)
        if (!strcmp(url, assets[i].name)) {
            WebBuffer b = assets[i].bytes;
            if (!b)
                return NULL;
            *size = webBufferSize(b);
            void *data = malloc(*size);
            webBufferRead(b, 0, data, *size);
            webBufferRelease(b);
            assets[i].bytes = 0;
            return data;
        }
    return NULL;
}
static unsigned compiling;
static int finish_setup(void);
static void built(WGPUCreatePipelineAsyncStatus status, WGPURenderPipeline p, WGPUStringView msg, void *out,
                  void *unused) {
    (void)unused;
    if (status != WGPUCreatePipelineAsyncStatus_Success) {
        fprintf(stderr, "pipeline: %.*s\n", (int)msg.length, msg.data);
        webReady(1);
        return;
    }
    *(WGPURenderPipeline *)out = p;
    if (!--compiling)
        webReady(finish_setup());
}
static void compile_pipeline(WGPUDevice d, const WGPURenderPipelineDescriptor *desc, WGPURenderPipeline *out) {
    WGPUCreateRenderPipelineAsyncCallbackInfo cb = WGPU_CREATE_RENDER_PIPELINE_ASYNC_CALLBACK_INFO_INIT;
    cb.mode = WGPUCallbackMode_AllowProcessEvents;
    cb.callback = built;
    cb.userdata1 = out;
    compiling++;
    if (!wgpuDeviceCreateRenderPipelineAsync(d, desc, cb).id)
        exit(1);
}
