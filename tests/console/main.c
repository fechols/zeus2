/* Exercise the SDK through the real worker, including a final OPFS write.
 * This cartridge deliberately never presents an image. */
#include <stdio.h>
#include <stdlib.h>
#include <web.h>
#include <webgpu/webgpu.h>

static WGPUInstance instance;
static WGPUAdapter adapter;
static WGPUDevice device;
static WGPUBuffer staging;
static unsigned saved;
static char mode;
static int ready;

static void mapped(WGPUMapAsyncStatus status, WGPUStringView msg, void *u, void *v) {
    if (status != WGPUMapAsyncStatus_Success) exit(2);
    const unsigned *answer = wgpuBufferGetConstMappedRange(staging, 0, 4);
    if (!answer || *answer != 42) exit(3);
    wgpuBufferUnmap(staging);
    printf("compute ok\n");
    ready = 1;
    webReady(0);
}
static void closing(const Event *event) {
    if (mode == 'f') exit(7);
    if (mode == 'h') for (;;) { __asm__ volatile(""); }
    if (!ready) exit(4);
    ++saved;
    WebBuffer b = webBufferCopy(&saved, sizeof saved);
    if (!b) exit(5);
    webPromiseRelease(createWritable("count", b));
    webBufferRelease(b);
    printf("pagehide %u\n", saved);
}
static void run(WGPUCreatePipelineAsyncStatus status, WGPUComputePipeline pipeline,
                WGPUStringView message, void *u, void *v) {
    if (!pipeline) exit(3);
    WGPUBufferDescriptor b = WGPU_BUFFER_DESCRIPTOR_INIT;
    b.size = 4;
    b.usage = WGPUBufferUsage_Storage | WGPUBufferUsage_CopySrc;
    WGPUBuffer buffer = wgpuDeviceCreateBuffer(device, &b);
    b.usage = WGPUBufferUsage_MapRead | WGPUBufferUsage_CopyDst;
    staging = wgpuDeviceCreateBuffer(device, &b);
    WGPUBindGroupEntry entry = WGPU_BIND_GROUP_ENTRY_INIT;
    entry.buffer = buffer;
    entry.size = 4;
    WGPUBindGroupDescriptor group = WGPU_BIND_GROUP_DESCRIPTOR_INIT;
    group.layout = wgpuComputePipelineGetBindGroupLayout(pipeline, 0);
    group.entryCount = 1;
    group.entries = &entry;
    WGPUBindGroup bind = wgpuDeviceCreateBindGroup(device, &group);
    WGPUCommandEncoder encoder = wgpuDeviceCreateCommandEncoder(device, NULL);
    WGPUComputePassEncoder pass = wgpuCommandEncoderBeginComputePass(encoder, NULL);
    wgpuComputePassEncoderSetPipeline(pass, pipeline);
    wgpuComputePassEncoderSetBindGroup(pass, 0, bind, 0, NULL);
    wgpuComputePassEncoderDispatchWorkgroups(pass, 1, 1, 1);
    wgpuComputePassEncoderEnd(pass);
    wgpuCommandEncoderCopyBufferToBuffer(encoder, buffer, 0, staging, 0, 4);
    WGPUCommandBuffer command = wgpuCommandEncoderFinish(encoder, NULL);
    wgpuQueueSubmit(wgpuDeviceGetQueue(device), 1, &command);
    WGPUBufferMapCallbackInfo callback = WGPU_BUFFER_MAP_CALLBACK_INFO_INIT;
    callback.mode = WGPUCallbackMode_AllowProcessEvents;
    callback.callback = mapped;
    wgpuBufferMapAsync(staging, WGPUMapMode_Read, 0, 4, callback);
}

static void then(WebPromise p, WebCallback cb) {
    if (!webPromiseThen(p, cb, NULL)) exit(1);
    webPromiseRelease(p);
}
static void shader(WebPromise p, void *user) {
    WebBuffer bytes = webPromiseTakeBuffer(p);
    size_t n = webBufferSize(bytes);
    uint32_t *code = malloc(n);
    if (!code || n < 12 || webBufferRead(bytes, 0, code, n) != n) exit(2);
    webBufferRelease(bytes);
    if (mode == 'u') code[2] ^= 1; /* Different generator, still valid SPIR-V. */
    WGPUShaderSourceSPIRV source = WGPU_SHADER_SOURCE_SPIRV_INIT;
    source.code = code;
    source.codeSize = n / 4;
    WGPUShaderModuleDescriptor module = WGPU_SHADER_MODULE_DESCRIPTOR_INIT;
    module.nextInChain = &source.chain;
    WGPUComputePipelineDescriptor compute = WGPU_COMPUTE_PIPELINE_DESCRIPTOR_INIT;
    compute.compute.module = wgpuDeviceCreateShaderModule(device, &module);
    free(code);
    if (!compute.compute.module) exit(3);
    WGPUCreateComputePipelineAsyncCallbackInfo cb = WGPU_CREATE_COMPUTE_PIPELINE_ASYNC_CALLBACK_INFO_INIT;
    cb.mode = WGPUCallbackMode_AllowProcessEvents;
    cb.callback = run;
    wgpuDeviceCreateComputePipelineAsync(device, &compute, cb);
    wgpuShaderModuleRelease(compute.compute.module);
}
static void on_device(WGPURequestDeviceStatus status, WGPUDevice d, WGPUStringView msg, void *u, void *v) {
    if (!(device = d)) exit(1);
    then(fetchArrayBuffer("answer.spv"), shader);
}
static void on_adapter(WGPURequestAdapterStatus status, WGPUAdapter a, WGPUStringView msg, void *u, void *v) {
    if (!(adapter = a)) exit(1);
    WGPURequestDeviceCallbackInfo d = WGPU_REQUEST_DEVICE_CALLBACK_INFO_INIT;
    d.mode = WGPUCallbackMode_AllowSpontaneous;
    d.callback = on_device;
    wgpuAdapterRequestDevice(adapter, NULL, d);
}
static void resume(WebPromise p, void *user) {
    WebBuffer bytes = webPromiseTakeBuffer(p);
    webBufferRead(bytes, 0, &saved, sizeof saved);
    webBufferRelease(bytes);
    printf("saved %u\n", saved);
    addEventListener(EVENT_PAGEHIDE, closing);
    instance = wgpuCreateInstance(NULL);
    WGPURequestAdapterCallbackInfo a = WGPU_REQUEST_ADAPTER_CALLBACK_INFO_INIT;
    a.mode = WGPUCallbackMode_AllowSpontaneous;
    a.callback = on_adapter;
    wgpuInstanceRequestAdapter(instance, NULL, a);
}
static CompressionFormat fmt;
static void corrupt(WebPromise p, void *user) {
    WebBuffer bytes = webPromiseTakeBuffer(p);
    uint8_t frame[256];
    size_t n = webBufferRead(bytes, 0, frame, sizeof frame);
    webBufferRelease(bytes);
    if (n < 8) exit(8);
    if (mode == 'm') {
        frame[4] &= ~4;
        n -= 4;
    } else frame[n - (mode == 'g' ? 8 : 1)] ^= 1;
    /* Ignoring the promise must not let the game continue. */
    bytes = webBufferCopy(frame, n);
    webPromiseRelease(streamWrite(decompressionStream(fmt), bytes));
    webBufferRelease(bytes);
}
/* More operations in one turn than one rank once had room for. */
enum { BURST = 300 };
static unsigned burst;
static void counted(WebPromise p, void *user) {
    if (webPromiseGetState(p) != WEB_FULFILLED) exit(9);
    webBufferRelease(webPromiseTakeBuffer(p));
    if (++burst == BURST) then(getFile("count"), resume);
}
static void start(WebPromise p, void *user) {
    WebBuffer bytes = webPromiseTakeBuffer(p);
    webBufferRead(bytes, 0, &mode, 1);
    webBufferRelease(bytes);
    if (mode == 'z' || mode == 'g' || mode == 'a' || mode == 'm') {
        fmt = mode == 'g' ? COMPRESSION_FORMAT_GZIP :
            mode == 'a' ? COMPRESSION_FORMAT_DEFLATE : COMPRESSION_FORMAT_ZSTD;
        bytes = webBufferCopy("data", 4);
        then(compressArrayBuffer(fmt, bytes), corrupt);
        webBufferRelease(bytes);
    } else for (int i = 0; i < BURST; i++) then(fetchRange("answer.spv", 0, 1), counted);
}
void webStartup(void) {
    if (!zeusSetScaling(ZEUS_SCALE_POINT) || zeusSetScaling((ZeusScaling)256)
        || !zeusSetScaling(ZEUS_SCALE_DEFAULT)) exit(10);
    then(fetchRange("mode", 0, 1), start);
}
int main(void) { return 0; }
