static void request_device(void);
/* Play a cartridge WebM on a texture. Space or the bottom button pauses.
 * Left and right seek by one second. One frame handle per pending picture. */
#include <av1.h>
#include <string.h>
#include <stdio.h>
#include <stdlib.h>
#include <web.h>
#include <webgpu/webgpu.h>

enum { WIDTH = 1280, HEIGHT = 720 };
static WGPUAdapter adapter;
static WGPUDevice device;
static WGPUSurface surface;
static WGPUQueue queue;
static WGPURenderPipeline pipeline;
static WGPUBindGroup group;

#include "../load.h"
static void on_adapter(WGPURequestAdapterStatus status, WGPUAdapter a, WGPUStringView message, void *u1, void *u2) {
    (void)status, (void)message, (void)u1, (void)u2;
    adapter = a;

    if (!adapter) { webReady(1); return; }
    request_device();
}
static void on_device(WGPURequestDeviceStatus status, WGPUDevice d, WGPUStringView message, void *u1, void *u2) {
    (void)status, (void)message, (void)u1, (void)u2;
    device = d;

    if (!device) { webReady(1); return; }
    ready_part();
}
static void on_error(WGPUDevice const *d, WGPUErrorType type, WGPUStringView message, void *u1, void *u2) {
    (void)d, (void)type, (void)u1, (void)u2;
    fprintf(stderr, "WebGPU: %.*s\n", (int)message.length, message.data);
    exit(1);
}
static void *fetch(const char *url, size_t *size) {
    void *data = take_asset(url, size);
    if (!data) {
        fprintf(stderr, "%s: not in the cartridge\n", url);
        exit(1);
    }
    return data;
}
static WGPUShaderModule shader(const char *url) {
    size_t size;
    void *code = fetch(url, &size);
    WGPUShaderSourceSPIRV spirv = WGPU_SHADER_SOURCE_SPIRV_INIT;
    spirv.codeSize = (uint32_t)(size / 4);
    spirv.code = code;
    WGPUShaderModuleDescriptor desc = WGPU_SHADER_MODULE_DESCRIPTOR_INIT;
    desc.nextInChain = &spirv.chain;
    WGPUShaderModule module = wgpuDeviceCreateShaderModule(device, &desc);
    free(code);
    return module;
}

static AV1Reader *movie;
static WCVideoDecoder decoder;
static WCVideoDecoderConfig video;
static WGPUTexture texture;
static WCEncodedVideoChunk chunk;
static bool held, flushing, ended, paused, seeking;
static int64_t playhead;
static unsigned ready, submitted;
static struct { WCVideoFrame frame; int64_t time; } pictures[6];

static void check(WCStatus status) {
    if (status == WC_TILES_REQUIRED)
        fprintf(stderr, "Zeus needs at least two tiles per AV1 frame. Encode with -tiles 2x2.\n");
    if (status) {
        fprintf(stderr, "Video error %d\n", status);
        exit(1);
    }
}
static void error(WCStatus status, void *user) {
    (void)user;
    check(status);
}
static bool busy, reposition, uploading;
static int64_t requested;
static void then(WebPromise p, WebCallback callback) {
    if (!webPromiseThen(p, callback, NULL)) exit(1);
    webPromiseRelease(p);
}
static void opened(WebPromise p, void *user) {
    (void)user;
    check(av1Status(p));
    movie = av1TakeReader(p, &video);
    if (!movie) exit(1);
    ready_part();
}
static void flushed(WebPromise p, void *user) {
    (void)user;
    if (webPromiseGetError(p) == WEB_ABORTED) return;
    if (webPromiseGetError(p)) exit(1);
    if (flushing) ended = true;
}
static void read_chunk(WebPromise p, void *user) {
    (void)user;
    busy = false;
    if (reposition) return;
    check(av1Status(p));
    held = av1GetChunk(p, &chunk);
    if (!held) {
        flushing = true;
        then(wcVideoDecoderFlush(decoder), flushed);
    }
}
static void seeked(WebPromise p, void *user) {
    (void)user;
    busy = false;
    if (reposition) return;
    check(av1Status(p));
    playhead = (int64_t)webPromiseGetNumber(p);
    check(wcVideoDecoderConfigure(decoder, &video));
}
static void uploaded(WebPromise p, void *user) {
    (void)user;
    if (webPromiseGetError(p)) exit(1);
    uploading = false;
}
static void output(WCVideoFrame frame, void *user) {
    (void)user;
    WCVideoFrameInfo info;
    check(wcVideoFrameGetInfo(frame, &info));
    if (submitted) submitted--;
    if (ready == 6) check(WC_QUOTA_EXCEEDED);
    pictures[ready].frame = frame;
    pictures[ready++].time = info.timestamp;
}
static void seek(int64_t target) {
    check(wcVideoDecoderReset(decoder));
    while (ready) wcVideoFrameClose(pictures[--ready].frame);
    submitted = 0;
    held = flushing = ended = false;
    requested = target;
    reposition = true;
    seeking = true;
}
static void key(const Event *e) {
    if (e->keyboard.repeat) return;
    switch (e->keyboard.code) {
    case Space: paused = !paused; break;
    case ArrowLeft: seek(playhead - 1000000); break;
    case ArrowRight: seek(playhead + 1000000); break;
    }
}
static void capacity(WebPromise p, void *user) {
    (void)user;
    busy = false;
    if (webPromiseGetError(p) && webPromiseGetError(p) != WEB_ABORTED) exit(1);
}
static void playback(double ms) {
    static double last;
    static bool bottom, left, right;
    Gamepad pads[GAMEPADS];
    navigatorGetGamepads(pads);
    const GamepadButton *b = pads[0].buttons;
    if (b[0].pressed && !bottom) paused = !paused;
    if (b[14].pressed && !left) seek(playhead - 1000000);
    if (b[15].pressed && !right) seek(playhead + 1000000);
    bottom = b[0].pressed;
    left = b[14].pressed;
    right = b[15].pressed;
    if (!paused && !seeking) playhead += (int64_t)((ms - last) * 1000);
    last = ms;
    if (paused && !seeking) return;

    if (reposition) {
        if (!busy) {
            busy = true;
            reposition = false;
            then(av1Seek(movie, requested), seeked);
        }
        return;
    }
    if (!uploading && ready && pictures[0].time <= playhead) {
        WGPUTexelCopyTextureInfo to = WGPU_TEXEL_COPY_TEXTURE_INFO_INIT;
        to.texture = texture;
        uploading = true;
        then(wcVideoFrameCopyToTexture(pictures[0].frame, queue, &to), uploaded);
        wcVideoFrameClose(pictures[0].frame);
        memmove(pictures, pictures + 1, --ready * sizeof(*pictures));
        seeking = false;
    }
    if (!ready && ended) { seek(0); return; }
    while (!busy && !flushing && ready + submitted < 6) {
        if (!held) {
            busy = true;
            then(av1Read(movie), read_chunk);
            break;
        }
        WCStatus status = wcVideoDecoderDecode(decoder, &chunk);
        if (status == WC_BUSY) {
            busy = true;
            then(wcVideoDecoderDecodeReady(decoder), capacity);
            break;
        }
        check(status);
        submitted++;
        held = false;
    }
}

static WGPUTextureView picture(void) {
    WCVideoDecoderInit init = {.output = output, .error = error};
    decoder = wcVideoDecoderCreate(&init);
    if (!decoder) check(WC_QUOTA_EXCEEDED);
    seek(0);
    addEventListener(EVENT_KEYDOWN, key);
    WGPUTextureDescriptor desc = WGPU_TEXTURE_DESCRIPTOR_INIT;
    desc.usage = WGPUTextureUsage_TextureBinding | WGPUTextureUsage_CopyDst;
    desc.format = WGPUTextureFormat_RGBA8UnormSrgb;
    desc.size = (WGPUExtent3D){video.codedWidth, video.codedHeight, 1};
    texture = wgpuDeviceCreateTexture(device, &desc);
    return wgpuTextureCreateView(texture, NULL);
}

static void frame(double ms) {
    playback(ms);
    WGPUSurfaceTexture target = WGPU_SURFACE_TEXTURE_INIT;
    wgpuSurfaceGetCurrentTexture(surface, &target);
    WGPUTextureView view = wgpuTextureCreateView(target.texture, NULL);
    WGPUCommandEncoder encoder = wgpuDeviceCreateCommandEncoder(device, NULL);
    WGPURenderPassColorAttachment colour = WGPU_RENDER_PASS_COLOR_ATTACHMENT_INIT;
    colour.view = view;
    colour.loadOp = WGPULoadOp_Clear;
    colour.storeOp = WGPUStoreOp_Store;
    WGPURenderPassDescriptor pass_desc = WGPU_RENDER_PASS_DESCRIPTOR_INIT;
    pass_desc.colorAttachmentCount = 1;
    pass_desc.colorAttachments = &colour;
    WGPURenderPassEncoder pass = wgpuCommandEncoderBeginRenderPass(encoder, &pass_desc);
    wgpuRenderPassEncoderSetPipeline(pass, pipeline);
    wgpuRenderPassEncoderSetBindGroup(pass, 0, group, 0, NULL);
    wgpuRenderPassEncoderDraw(pass, 3, 1, 0, 0);
    wgpuRenderPassEncoderEnd(pass);
    wgpuRenderPassEncoderRelease(pass);
    WGPUCommandBuffer commands = wgpuCommandEncoderFinish(encoder, NULL);
    wgpuQueueSubmit(queue, 1, &commands);
    wgpuCommandBufferRelease(commands);
    wgpuCommandEncoderRelease(encoder);
    wgpuSurfacePresent(surface);
    wgpuTextureViewRelease(view);
    wgpuTextureRelease(target.texture);
    requestAnimationFrame(frame);
}

static WGPUInstance instance;
void webStartup(void) {
    outstanding=2; /* the device and the movie */
    then(av1Open("clip.webm"), opened);
    preload("quad.frag.spv");
    preload("quad.vert.spv");
    instance = wgpuCreateInstance(NULL);
    WGPURequestAdapterCallbackInfo adapter_info = WGPU_REQUEST_ADAPTER_CALLBACK_INFO_INIT;
    adapter_info.mode = WGPUCallbackMode_AllowSpontaneous;
    adapter_info.callback = on_adapter;
    wgpuInstanceRequestAdapter(instance, NULL, adapter_info);
}
static void request_device(void) {
    WGPUDeviceDescriptor device_desc = WGPU_DEVICE_DESCRIPTOR_INIT;
    device_desc.uncapturedErrorCallbackInfo.callback = on_error;
    WGPURequestDeviceCallbackInfo device_info = WGPU_REQUEST_DEVICE_CALLBACK_INFO_INIT;
    device_info.mode = WGPUCallbackMode_AllowSpontaneous;
    device_info.callback = on_device;
    wgpuAdapterRequestDevice(adapter, &device_desc, device_info);
}
static int setup(void) {
    if (!device) return 1;
    queue = wgpuDeviceGetQueue(device);

    WGPUSurfaceDescriptor surface_desc = WGPU_SURFACE_DESCRIPTOR_INIT;
    surface = wgpuInstanceCreateSurface(instance, &surface_desc);
    WGPUSurfaceConfiguration config = WGPU_SURFACE_CONFIGURATION_INIT;
    config.device = device;
    config.format = WGPUTextureFormat_RGBA8UnormSrgb;
    config.width = WIDTH;
    config.height = HEIGHT;
    wgpuSurfaceConfigure(surface, &config);

    WGPUColorTargetState target = WGPU_COLOR_TARGET_STATE_INIT;
    target.format = WGPUTextureFormat_RGBA8UnormSrgb;
    WGPUFragmentState fragment = WGPU_FRAGMENT_STATE_INIT;
    fragment.module = shader("quad.frag.spv");
    fragment.targetCount = 1;
    fragment.targets = &target;
    WGPURenderPipelineDescriptor pipeline_desc = WGPU_RENDER_PIPELINE_DESCRIPTOR_INIT;
    pipeline_desc.vertex.module = shader("quad.vert.spv");
    pipeline_desc.fragment = &fragment;
    compile_pipeline(device, &pipeline_desc, &pipeline);
    return 0;
}
static int finish_setup(void) {

    WGPUSamplerDescriptor sampler_desc = WGPU_SAMPLER_DESCRIPTOR_INIT;
    sampler_desc.magFilter = WGPUFilterMode_Linear;
    sampler_desc.minFilter = WGPUFilterMode_Linear;
    sampler_desc.mipmapFilter = WGPUMipmapFilterMode_Linear;
    WGPUBindGroupEntry entries[2] = { WGPU_BIND_GROUP_ENTRY_INIT, WGPU_BIND_GROUP_ENTRY_INIT };
    entries[0].binding = 0;
    entries[0].textureView = picture();
    entries[1].binding = 1;
    entries[1].sampler = wgpuDeviceCreateSampler(device, &sampler_desc);
    WGPUBindGroupDescriptor group_desc = WGPU_BIND_GROUP_DESCRIPTOR_INIT;
    group_desc.layout = wgpuRenderPipelineGetBindGroupLayout(pipeline, 0);
    group_desc.entryCount = 2;
    group_desc.entries = entries;
    group = wgpuDeviceCreateBindGroup(device, &group_desc);

    requestAnimationFrame(frame);
    return 0;
}

int main(void) {
    return 0;
}
