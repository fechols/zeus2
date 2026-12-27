/* Build with -DASYNC=0 and 1. One operation per animation turn, always
   rendering, with the previous surface kept live during a resize. */
#include <web.h>
#include <webgpu_ext.h>
#include <webaudio.h>
#include <stdio.h>
#include <stdlib.h>
#include <assert.h>

enum { TRIALS = 21, SIDE = 1024, BYTES = SIDE * SIDE * 4, OPS = 7 };
static const char *names[] = {"buffer", "texture", "surface", "context", "samples", "wave", "impulse"};
static struct { double submit[TRIALS], complete[TRIALS]; } times[OPS];
static int trial, op;
static double start;
static WGPUInstance instance;
static WGPUDevice device;
static WGPUQueue queue;
static WGPUSurface surface;
static WGPUBuffer dest;
static WGPUTexture texture;
static WebBuffer source;
static unsigned char data[BYTES];
static WAAudioContext context;
static WAAudioBuffer samples, impulse;
static WAPeriodicWave wave;
static WAAudioNode convolver;
static WebPromise pending;
static unsigned height = 360;
static float imag[256] = {0, 1};

static void on_device(WGPURequestDeviceStatus status, WGPUDevice d, WGPUStringView msg, void *x, void *y) {
    (void)status, (void)msg, (void)x, (void)y;
    device = d;
    webReady(!device);
}
static void on_adapter(WGPURequestAdapterStatus status, WGPUAdapter a, WGPUStringView msg, void *x, void *y) {
    (void)status, (void)msg, (void)x, (void)y;
    assert(a);
    WGPURequestDeviceCallbackInfo cb = WGPU_REQUEST_DEVICE_CALLBACK_INFO_INIT;
    cb.mode = WGPUCallbackMode_AllowProcessEvents;
    cb.callback = on_device;
    wgpuAdapterRequestDevice(a, NULL, cb);
    wgpuAdapterRelease(a);
}
void webStartup(void) {
    instance = wgpuCreateInstance(NULL);
    WGPURequestAdapterCallbackInfo cb = WGPU_REQUEST_ADAPTER_CALLBACK_INFO_INIT;
    cb.mode = WGPUCallbackMode_AllowProcessEvents;
    cb.callback = on_adapter;
    wgpuInstanceRequestAdapter(instance, NULL, cb);
}
static WGPUSurfaceConfiguration config(unsigned h) {
    WGPUSurfaceConfiguration c = WGPU_SURFACE_CONFIGURATION_INIT;
    c.device = device;
    c.format = WGPUTextureFormat_RGBA8Unorm;
    c.width = h * 16 / 9;
    c.height = h;
    return c;
}
static void render(void) {
    WGPUSurfaceTexture t = WGPU_SURFACE_TEXTURE_INIT;
    wgpuSurfaceGetCurrentTexture(surface, &t);
    assert(t.texture && wgpuTextureGetHeight(t.texture) == height);
    WGPUTextureView v = wgpuTextureCreateView(t.texture, NULL);
    WGPUCommandEncoder enc = wgpuDeviceCreateCommandEncoder(device, NULL);
    WGPURenderPassColorAttachment color = WGPU_RENDER_PASS_COLOR_ATTACHMENT_INIT;
    color.view = v;
    color.loadOp = WGPULoadOp_Clear;
    color.storeOp = WGPUStoreOp_Store;
    color.clearValue = (WGPUColor){0.04, 0.08, 0.12, 1};
    WGPURenderPassDescriptor desc = WGPU_RENDER_PASS_DESCRIPTOR_INIT;
    desc.colorAttachmentCount = 1;
    desc.colorAttachments = &color;
    WGPURenderPassEncoder pass = wgpuCommandEncoderBeginRenderPass(enc, &desc);
    wgpuRenderPassEncoderEnd(pass);
    wgpuRenderPassEncoderRelease(pass);
    WGPUCommandBuffer cmd = wgpuCommandEncoderFinish(enc, NULL);
    wgpuQueueSubmit(queue, 1, &cmd);
    wgpuCommandBufferRelease(cmd);
    wgpuCommandEncoderRelease(enc);
    wgpuSurfacePresent(surface);
    wgpuTextureViewRelease(v);
    wgpuTextureRelease(t.texture);
}
static void finish(void) {
    times[op].complete[trial] = (performanceNow() - start) * 1000;
    if (pending && webPromiseGetError(pending)) {
        fprintf(stderr, "%s failed %d\n", names[op], webPromiseGetError(pending));
        exit(1);
    }
    switch (op) {
    case 2:
        height = trial % 2 ? 360 : 720;
        break;
    case 3:
        if (ASYNC) context = webPromiseTakeAudioContext(pending);
        assert(context && !webPromiseTakeAudioContext(pending));
        break;
    case 4:
        if (ASYNC) samples = webPromiseTakeAudioBuffer(pending);
        assert(samples && waAudioBufferGetLength(samples) == 1048576);
        waRelease(samples);
        break;
    case 5:
        if (ASYNC) wave = webPromiseTakePeriodicWave(pending);
        assert(wave && !webPromiseTakeAudioBuffer(pending));
        waRelease(wave);
        impulse = waBaseAudioContextCreateBuffer(context, 2, 48000, 48000);
        convolver = waBaseAudioContextCreateConvolver(context);
        assert(impulse && convolver);
        break;
    case 6:
        waRelease(convolver);
        waRelease(impulse);
        waRelease(context);
        break;
    }
    webPromiseRelease(pending);
    pending = NULL;
    if (++op == OPS) { op = 0; trial++; }
}
static void issue(void) {
    WGPUTexelCopyTextureInfo to = WGPU_TEXEL_COPY_TEXTURE_INFO_INIT;
    to.texture = texture;
    WGPUTexelCopyBufferLayout layout = WGPU_TEXEL_COPY_BUFFER_LAYOUT_INIT;
    layout.bytesPerRow = SIDE * 4;
    layout.rowsPerImage = SIDE;
    WGPUExtent3D extent = {SIDE, SIDE, 1};
    WGPUSurfaceConfiguration c = config(trial % 2 ? 360 : 720);
    start = performanceNow();
    switch (op) {
    case 0:
        if (ASYNC) pending = webQueueWriteBufferAsync(queue, dest, 0, source, 0, BYTES);
        else wgpuQueueWriteBuffer(queue, dest, 0, data, BYTES);
        break;
    case 1:
        if (ASYNC) pending = webQueueWriteTextureAsync(queue, &to, source, &layout, &extent);
        else wgpuQueueWriteTexture(queue, &to, data, BYTES, &layout, &extent);
        break;
    case 2:
        if (ASYNC) pending = webSurfaceConfigureAsync(surface, &c);
        else wgpuSurfaceConfigure(surface, &c);
        break;
    case 3:
        if (ASYNC) pending = waAudioContextCreateAsync();
        else context = waAudioContextCreate();
        break;
    case 4:
        if (ASYNC) pending = waBaseAudioContextCreateBufferAsync(context, 2, 1048576, 48000);
        else samples = waBaseAudioContextCreateBuffer(context, 2, 1048576, 48000);
        break;
    case 5:
        if (ASYNC) pending = waBaseAudioContextCreatePeriodicWaveAsync(context, NULL, imag, 256, false);
        else wave = waBaseAudioContextCreatePeriodicWave(context, NULL, imag, 256, false);
        break;
    case 6:
        if (ASYNC) pending = waConvolverNodeSetBufferAsync(convolver, impulse);
        else waConvolverNodeSetBuffer(convolver, impulse);
        break;
    }
    times[op].submit[trial] = (performanceNow() - start) * 1000;
    if (ASYNC) assert(pending);
    else finish();
}
static int compare(const void *pa, const void *pb) {
    double a = *(const double *)pa, b = *(const double *)pb;
    return (a > b) - (a < b);
}
#ifdef TEST_SHUTDOWN
static void saved(WebPromise p, void *unused) {
    (void)unused;
    assert(!webPromiseGetError(p));
    consoleLog("resize save committed");
}
static void closing(const Event *e) {
    (void)e;
    WebBuffer checkpoint = webBufferCopy("ok", 2);
    WebPromise p = createWritable("done", checkpoint);
    webBufferRelease(checkpoint);
    assert(webPromiseThen(p, saved, NULL));
    webPromiseRelease(p);
}
static void cancelled(WebPromise p, void *unused) {
    (void)unused;
    assert(webPromiseGetError(p) == WEB_ABORTED);
    consoleLog("resize aborted");
}
#endif

static void frame(double ms) {
#ifdef TEST_SHUTDOWN
    // Leave the allocation waiting for the platform while pagehide needs
    // the same broker connection to commit a checkpoint.
    addEventListener(EVENT_PAGEHIDE, closing);
    WGPUSurfaceConfiguration replacement = config(720);
    WebPromise resizing = webSurfaceConfigureAsync(surface, &replacement);
    assert(webPromiseThen(resizing, cancelled, NULL));
    webPromiseRelease(resizing);
    windowClose();
    return;
#endif
    // Presentation statistics exclude the first two seconds. Bound the
    // warmup for very fast uncapped headless runs.
    static unsigned warmup;
    if (ms < 2100 && ++warmup < 2500) {
        render();
        requestAnimationFrame(frame);
        return;
    }
    if (pending && webPromiseGetState(pending) != WEB_PENDING) finish();
    if (trial == TRIALS) {
        for (int i = 0; i < OPS; i++) {
            double *a = times[i].submit, *b = times[i].complete;
            qsort(a, TRIALS, sizeof(double), compare);
            qsort(b, TRIALS, sizeof(double), compare);
            printf("prep %s %.1f %.1f %.1f %.1f\n", names[i], a[10], a[19], b[10], b[19]);
        }
        fflush(stdout);
        windowClose();
        return;
    }
    if (!pending) issue();
    render();
    requestAnimationFrame(frame);
}
int main(void) {
    queue = wgpuDeviceGetQueue(device);
    WGPUSurfaceDescriptor sd = WGPU_SURFACE_DESCRIPTOR_INIT;
    surface = wgpuInstanceCreateSurface(instance, &sd);
    WGPUSurfaceConfiguration c = config(height);
    wgpuSurfaceConfigure(surface, &c);
    WGPUBufferDescriptor b = WGPU_BUFFER_DESCRIPTOR_INIT;
    b.size = BYTES;
    b.usage = WGPUBufferUsage_CopyDst;
    dest = wgpuDeviceCreateBuffer(device, &b);
    WGPUTextureDescriptor t = WGPU_TEXTURE_DESCRIPTOR_INIT;
    t.format = WGPUTextureFormat_RGBA8Unorm;
    t.usage = WGPUTextureUsage_CopyDst;
    t.size = (WGPUExtent3D){SIDE, SIDE, 1};
    texture = wgpuDeviceCreateTexture(device, &t);
    for (unsigned i = 0; i < BYTES; i++) data[i] = (unsigned char)i;
    source = webBufferCopy(data, BYTES);
    assert(source && texture && dest);
    requestAnimationFrame(frame);
    return 0;
}
