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

static void on_adapter(WGPURequestAdapterStatus status, WGPUAdapter a, WGPUStringView msg, void *u, void *v) {
    adapter = a;
}
static void on_device(WGPURequestDeviceStatus status, WGPUDevice d, WGPUStringView msg, void *u, void *v) {
    device = d;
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

static void compare(WCVideoFrame frame) {
    instance = wgpuCreateInstance(NULL);
    WGPURequestAdapterCallbackInfo a = WGPU_REQUEST_ADAPTER_CALLBACK_INFO_INIT;
    a.mode = WGPUCallbackMode_AllowSpontaneous;
    a.callback = on_adapter;
    wgpuInstanceRequestAdapter(instance, NULL, a);
    WGPURequestDeviceCallbackInfo d = WGPU_REQUEST_DEVICE_CALLBACK_INFO_INIT;
    d.mode = WGPUCallbackMode_AllowSpontaneous;
    d.callback = on_device;
    wgpuAdapterRequestDevice(adapter, NULL, d);
    CHECK(device);
    WGPUQueue q = wgpuDeviceGetQueue(device);
    WGPUBufferDescriptor b = WGPU_BUFFER_DESCRIPTOR_INIT;
    b.size = 5 * Y;
    b.usage = WGPUBufferUsage_MapRead | WGPUBufferUsage_CopyDst;
    staging = wgpuDeviceCreateBuffer(device, &b);
    WGPUCommandEncoder encoder = wgpuDeviceCreateCommandEncoder(device, NULL);
    for (unsigned i = 0; i < 2; i++) {
        WGPUTextureDescriptor t = WGPU_TEXTURE_DESCRIPTOR_INIT;
        t.size = (WGPUExtent3D){W, H, 1};
        t.format = i ? WGPUTextureFormat_R8Unorm : WGPUTextureFormat_RGBA8Unorm;
        t.usage = WGPUTextureUsage_CopySrc | WGPUTextureUsage_CopyDst;
        WGPUTexelCopyTextureInfo texture = WGPU_TEXEL_COPY_TEXTURE_INFO_INIT;
        texture.texture = wgpuDeviceCreateTexture(device, &t);
        if (i) {
            CHECK(wcVideoFrameCopyPlaneToTexture(frame, 3, q, &texture) == WC_INVALID);
            CHECK(!wcVideoFrameCopyPlaneToTexture(frame, 0, q, &texture));
        } else {
            CHECK(!wcVideoFrameCopyToTexture(frame, q, &texture));
        }
        WGPUTexelCopyBufferInfo dst = WGPU_TEXEL_COPY_BUFFER_INFO_INIT;
        dst.buffer = staging;
        dst.layout.offset = i ? 4 * Y : 0;
        dst.layout.bytesPerRow = i ? W : 4 * W;
        dst.layout.rowsPerImage = H;
        wgpuCommandEncoderCopyTextureToBuffer(encoder, &texture, &dst, &t.size);
    }
    WGPUCommandBuffer commands = wgpuCommandEncoderFinish(encoder, NULL);
    wgpuQueueSubmit(q, 1, &commands);
    WGPUBufferMapCallbackInfo callback = WGPU_BUFFER_MAP_CALLBACK_INFO_INIT;
    callback.mode = WGPUCallbackMode_AllowProcessEvents;
    callback.callback = mapped;
    wgpuBufferMapAsync(staging, WGPUMapMode_Read, 0, b.size, callback);
    requestAnimationFrame(process);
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
        CHECK(wcVideoFrameCopyTo(frame, rgba, 4, WC_RGBA, NULL) == WC_INVALID);
        CHECK(!wcVideoFrameCopyTo(frame, rgba, sizeof rgba, WC_RGBA, NULL));
        CHECK(!wcVideoFrameCopyTo(frame, yuv, sizeof yuv, WC_NATIVE, planes));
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
static void aborted(WCStatus status, void *user) {
    CHECK(status == WC_ABORTED && user == &aborts);
    aborts++;
}
static void begin(void);
static void flushed(WCStatus status, void *user) {
    CHECK(status == WC_OK && outputs == 36 && dequeues && user == &stream);
    CHECK(!wcVideoDecoderGetDecodeQueueSize(decoder));
    wcVideoDecoderClose(decoder);
    av1Close(reader);
    stream++;
    begin();
}
static void feed(void *user) {
    while (!flushing && wcVideoDecoderGetDecodeQueueSize(decoder) < 6) {
        if (!held) {
            int result = av1Read(reader, &chunk);
            CHECK(result >= 0);
            if (!result) {
                CHECK(!wcVideoDecoderFlush(decoder, flushed, &stream));
                flushing = true;
                return;
            }
            held = true;
        }
        WCStatus status = wcVideoDecoderDecode(decoder, &chunk);
        if (status == WC_BUSY) return;
        CHECK(status == WC_OK);
        held = false;
    }
}
static void dequeue(void *user) {
    dequeues++;
    feed(user);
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
    WCStatus status = av1Open(files[stream], &reader, &config);
    if (status) fprintf(stderr, "%s open error %d\n", files[stream], status);
    CHECK(status == WC_OK && wcVideoDecoderIsConfigSupported(&config));
    config.maxDecodeThreads = 5;
    CHECK(!wcVideoDecoderIsConfigSupported(&config));
    config.maxDecodeThreads = stream + 1;
    config.optimizeForLatency = stream == 1;
    CHECK(!wcVideoDecoderConfigure(decoder, &config));
    int64_t actual;
    CHECK(!av1Seek(reader, 1400000, &actual) && llabs(actual - 1000000) < 2000);
    CHECK(av1Read(reader, &chunk) == 1 && chunk.type == WC_KEY && chunk.timestamp == actual);
    CHECK(!wcVideoDecoderDecode(decoder, &chunk));
    CHECK(!wcVideoDecoderFlush(decoder, aborted, &aborts));
    CHECK(!wcVideoDecoderReset(decoder) && aborts == stream + 1);
    CHECK(!av1Seek(reader, 0, NULL) && !wcVideoDecoderConfigure(decoder, &config));
    outputs = dequeues = 0;
    flushing = held = false;
    feed(&stream);
}

int main(void) {
    CHECK(av1Open("untiled.ivf", &reader, &config) == WC_TILES_REQUIRED && !reader);
    CHECK(!wcVideoDecoderIsConfigSupported(&(WCVideoDecoderConfig){.codec = "av01.0.04M.10"}));
    CHECK(!wcVideoDecoderIsConfigSupported(&(WCVideoDecoderConfig){.codec = "avc1.64001f"}));
    for (unsigned i = 0; i < 4; i++) {
        char url[24];
        snprintf(url, sizeof url, "broken%u", i);
        CHECK(av1Open(url, &reader, &config) && !reader);
    }
    begin();
    return 0;
}
