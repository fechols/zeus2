/* Packed cartridge test. No animation callback is needed for decoder events. */
#include <av1.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <web.h>
#ifdef ZEUS_TURBO
#include <turbo.h>
#else
static unsigned turboRank(void) { return 0; }
#endif

#define CHECK(test) do { if (!(test)) { fprintf(stderr, "video line %d: %s\n", __LINE__, #test); exit(1); } } while (0)
static AV1Reader *reader;
static WCVideoDecoderConfig config;
static WCVideoDecoder decoder;
static unsigned stream, outputs, dequeues, aborts;
static bool flushing, held;
static WCEncodedVideoChunk chunk;
static const char *files[] = {"clip.webm", "clip.ivf", "clip.mp4", "fragment.mp4"};
static WGPUInstance instance;
static WGPUAdapter adapter;
static WGPUDevice device;
static WGPUBuffer staging;
static bool compared, done;
enum { W = 256, H = 144, Y = W * H };
static uint8_t rgba[4 * Y], yuv[Y + Y / 2];

static void then(WebPromise p, WebCallback cb, void *arg) {
    CHECK(webPromiseGetState(p) == WEB_PENDING);
    CHECK(webPromiseThen(p, cb, arg));
    webPromiseRelease(p);
}
static void on_device(WGPURequestDeviceStatus status, WGPUDevice d, WGPUStringView msg, void *u, void *v) {
    CHECK((device = d));
    webReady(0);
}
static void on_adapter(WGPURequestAdapterStatus status, WGPUAdapter a, WGPUStringView msg, void *u, void *v) {
    CHECK((adapter = a));
    WGPURequestDeviceCallbackInfo d = WGPU_REQUEST_DEVICE_CALLBACK_INFO_INIT;
    d.mode = WGPUCallbackMode_AllowSpontaneous;
    d.callback = on_device;
    wgpuAdapterRequestDevice(adapter, NULL, d);
}
void webStartup(void) {
    if (turboRank()) { webReady(0); return; }
    instance = wgpuCreateInstance(NULL);
    WGPURequestAdapterCallbackInfo a = WGPU_REQUEST_ADAPTER_CALLBACK_INFO_INIT;
    a.mode = WGPUCallbackMode_AllowSpontaneous;
    a.callback = on_adapter;
    wgpuInstanceRequestAdapter(instance, NULL, a);
}
static void mapped(WGPUMapAsyncStatus status, WGPUStringView msg, void *u, void *v) {
    CHECK(status == WGPUMapAsyncStatus_Success);
    const uint8_t *p = wgpuBufferGetConstMappedRange(staging, 0, 5 * Y);
    CHECK(p && !memcmp(p, rgba, 4 * Y) && !memcmp(p + 4 * Y, yuv, Y));
    wgpuBufferUnmap(staging);
    compared = true;
}
static void process(double ms) {
    wgpuInstanceProcessEvents(instance);
    bool finished = compared && done;
#ifdef ZEUS_TURBO
    unsigned token;
    if (finished && turboCount() > 1)
        finished = turboTryRecv(1, 3, &token, sizeof token, NULL) == TURBO_OK;
#endif
    if (!finished) requestAnimationFrame(process);
    else {
        printf("GPU readback matched\n");
        windowClose();
    }
}

static unsigned copies;
static WGPUTexture textures[2];
static void copied(WebPromise p, void *to) {
    CHECK(!webPromiseGetError(p));
    if (to) {
        WebBuffer b = webPromiseTakeBuffer(p);
        size_t n = to == rgba ? sizeof rgba : sizeof yuv;
        CHECK(webBufferSize(b) == n && webBufferRead(b, 0, to, n) == n);
        webBufferRelease(b);
    }
    if (++copies != 4) return;
    WGPUQueue q = wgpuDeviceGetQueue(device);
    WGPUBufferDescriptor b = WGPU_BUFFER_DESCRIPTOR_INIT;
    b.size = 5 * Y;
    b.usage = WGPUBufferUsage_MapRead | WGPUBufferUsage_CopyDst;
    staging = wgpuDeviceCreateBuffer(device, &b);
    WGPUCommandEncoder encoder = wgpuDeviceCreateCommandEncoder(device, NULL);
    for (unsigned i = 0; i < 2; i++) {
        WGPUTexelCopyTextureInfo texture = WGPU_TEXEL_COPY_TEXTURE_INFO_INIT;
        texture.texture = textures[i];
        WGPUExtent3D size = {W, H, 1};
        WGPUTexelCopyBufferInfo dst = WGPU_TEXEL_COPY_BUFFER_INFO_INIT;
        dst.buffer = staging;
        dst.layout.offset = i ? 4 * Y : 0;
        dst.layout.bytesPerRow = i ? W : 4 * W;
        dst.layout.rowsPerImage = H;
        wgpuCommandEncoderCopyTextureToBuffer(encoder, &texture, &dst, &size);
    }
    WGPUCommandBuffer commands = wgpuCommandEncoderFinish(encoder, NULL);
    wgpuQueueSubmit(q, 1, &commands);
    WGPUBufferMapCallbackInfo callback = WGPU_BUFFER_MAP_CALLBACK_INFO_INIT;
    callback.mode = WGPUCallbackMode_AllowProcessEvents;
    callback.callback = mapped;
    wgpuBufferMapAsync(staging, WGPUMapMode_Read, 0, b.size, callback);
    requestAnimationFrame(process);
}

static void rejected(WebPromise p, void *unused) { CHECK(webPromiseGetState(p) == WEB_REJECTED); }
static void compare(WCVideoFrame frame) {
    WGPUQueue q = wgpuDeviceGetQueue(device);
    for (unsigned i = 0; i < 2; i++) {
        WGPUTextureDescriptor t = WGPU_TEXTURE_DESCRIPTOR_INIT;
        t.size = (WGPUExtent3D){W, H, 1};
        t.format = i ? WGPUTextureFormat_R8Unorm : WGPUTextureFormat_RGBA8Unorm;
        t.usage = WGPUTextureUsage_CopySrc | WGPUTextureUsage_CopyDst;
        WGPUTexelCopyTextureInfo texture = WGPU_TEXEL_COPY_TEXTURE_INFO_INIT;
        texture.texture = textures[i] = wgpuDeviceCreateTexture(device, &t);
        if (i) {
            then(wcVideoFrameCopyPlaneToTexture(frame, 3, q, &texture), rejected, NULL);
            then(wcVideoFrameCopyPlaneToTexture(frame, 0, q, &texture), copied, NULL);
        } else then(wcVideoFrameCopyToTexture(frame, q, &texture), copied, NULL);
    }
}
static void output(WCVideoFrame frame, void *user) {
    WCVideoFrameInfo info;
    CHECK(user == &stream && !wcVideoFrameGetInfo(frame, &info));
    CHECK(info.codedWidth == W && info.codedHeight == H && info.format == WC_I420);
    CHECK(llabs(info.timestamp - (int64_t)outputs * 1000000 / 12) < 2000);
    if (!stream && !outputs && !turboRank()) {
        WCVideoFrame clone = wcVideoFrameClone(frame);
        WCPlaneLayout planes[3];
        CHECK(wcVideoFrameAllocationSize(frame, WC_NATIVE) == sizeof yuv);
        CHECK(wcVideoFrameAllocationSize(frame, WC_RGBA) == sizeof rgba);
        then(wcVideoFrameCopyTo(frame, WC_RGBA), copied, rgba);
        then(wcVideoFrameCopyTo(frame, WC_NATIVE), copied, yuv);
        CHECK(!wcVideoFrameLayout(frame, WC_NATIVE, planes));
        CHECK(planes[1].offset == Y && planes[2].stride == W / 2);
        wcVideoFrameClose(frame);
        CHECK(wcVideoFrameGetInfo(frame, &info) == WC_INVALID_STATE);
        frame = clone;
        compare(clone);
    }
    wcVideoFrameClose(frame);
    outputs++;
}

static void error(WCStatus status, void *user) {
    CHECK(stream == 4 && status == WC_DATA_ERROR && wcVideoDecoderGetState(decoder) == WC_CLOSED);
    printf("video passed on rank %u\n", turboRank());
    done = true;
#ifdef ZEUS_TURBO
    if (turboRank()) CHECK(!turboTrySend(0, 3, &stream, sizeof stream));
#endif
}
static void aborted(WebPromise p, void *user) {
    CHECK(webPromiseGetError(p) == WEB_ABORTED && user == &aborts);
    aborts++;
}
static void begin(void);
static void flushed(WebPromise p, void *user) {
    CHECK(!webPromiseGetError(p) && outputs == 36 && dequeues && user == &stream);
    CHECK(!wcVideoDecoderGetDecodeQueueSize(decoder));
    wcVideoDecoderClose(decoder);
    av1Close(reader);
    stream++;
    begin();
}
static bool reading;
static void feed(void *user);
static void read_chunk(WebPromise p, void *user) {
    reading = false;
    CHECK(!av1Status(p));
    held = av1GetChunk(p, &chunk);
    if (!held) {
        flushing = true;
        then(wcVideoDecoderFlush(decoder), flushed, &stream);
    } else feed(user);
}
static void feed(void *user) {
    if (flushing || reading || wcVideoDecoderGetDecodeQueueSize(decoder) >= 6) return;
    if (held) {
        WCStatus status = wcVideoDecoderDecode(decoder, &chunk);
        if (status == WC_BUSY) return;
        CHECK(status == WC_OK);
        held = false;
    }
    reading = true;
    then(av1Read(reader), read_chunk, user);
}
static void dequeue(void *user) {
    dequeues++;
    feed(user);
}
static void rewound(WebPromise p, void *user) {
    CHECK(!av1Status(p) && !wcVideoDecoderConfigure(decoder, &config));
    CHECK(aborts == stream + 1);
    outputs = dequeues = 0;
    flushing = held = false;
    feed(&stream);
}
static int64_t actual;
static void keyframe(WebPromise p, void *user) {
    CHECK(av1GetChunk(p, &chunk) && chunk.type == WC_KEY && chunk.timestamp == actual);
    CHECK(!wcVideoDecoderDecode(decoder, &chunk));
    then(wcVideoDecoderFlush(decoder), aborted, &aborts);
    CHECK(!wcVideoDecoderReset(decoder) && aborts == stream);
    then(av1Seek(reader, 0), rewound, NULL);
}
static void seeked(WebPromise p, void *user) {
    actual = (int64_t)webPromiseGetNumber(p);
    CHECK(!av1Status(p) && llabs(actual - 1000000) < 2000);
    then(av1Read(reader), keyframe, NULL);
}
static void supported(WebPromise p, void *user) {
    CHECK(!webPromiseGetError(p) && webPromiseGetNumber(p) == (user != NULL));
}
static void opened(WebPromise p, void *user) {
    CHECK(!av1Status(p) && (reader = av1TakeReader(p, &config)));
    then(wcVideoDecoderIsConfigSupported(&config), supported, &config);
    config.maxDecodeThreads = 5;
    then(wcVideoDecoderIsConfigSupported(&config), supported, NULL);
    config.maxDecodeThreads = stream + 1;
    config.optimizeForLatency = stream == 1;
    CHECK(!wcVideoDecoderConfigure(decoder, &config));
    then(av1Seek(reader, 1400000), seeked, NULL);
}
static void begin(void) {
    WCVideoDecoderInit init = {output, error, dequeue, &stream};
    decoder = wcVideoDecoderCreate(&init);
    CHECK(decoder && wcVideoDecoderGetState(decoder) == WC_UNCONFIGURED);
    if (stream == 4) {
        config = (WCVideoDecoderConfig){.codec = "av01.0.04M.08"};
        CHECK(!wcVideoDecoderConfigure(decoder, &config));
        WCEncodedVideoChunk bad = {WC_KEY, 0, -1, "bad", 3};
        CHECK(!wcVideoDecoderDecode(decoder, &bad));
        return;
    }
    then(av1Open(files[stream]), opened, NULL);
}
static void broken(WebPromise p, void *untiled) {
    CHECK(av1Status(p) && !av1TakeReader(p, NULL));
    if (untiled) CHECK(av1Status(p) == WC_TILES_REQUIRED);
}
#ifndef ZEUS_TURBO
#include <pthread.h>
/* Only a rank's main thread opens a reader. Any other is refused, and the
 * game goes on. */
static void *elsewhere(void *arg) {
    WebPromise p = av1Open("clip.ivf");
    webProcessEvents();
    CHECK(p && webPromiseGetState(p) == WEB_REJECTED && av1Status(p));
    webPromiseRelease(p);
    return arg;
}
#endif
int main(void) {
#ifndef ZEUS_TURBO
    pthread_t thread;
    CHECK(!pthread_create(&thread, NULL, elsewhere, NULL) && !pthread_join(thread, NULL));
#endif
    then(av1Open("untiled.ivf"), broken, &config);
    then(wcVideoDecoderIsConfigSupported(&(WCVideoDecoderConfig){.codec = "av01.0.04M.10"}), supported, NULL);
    then(wcVideoDecoderIsConfigSupported(&(WCVideoDecoderConfig){.codec = "avc1.64001f"}), supported, NULL);
    for (unsigned i = 0; i < 4; i++) {
        char url[24];
        snprintf(url, sizeof url, "broken%u", i);
        then(av1Open(url), broken, NULL);
    }
    begin();
    return 0;
}
