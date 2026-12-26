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

static void on_adapter(WGPURequestAdapterStatus status, WGPUAdapter a, WGPUStringView msg, void *u, void *v) {
    adapter = a;
}
static void on_device(WGPURequestDeviceStatus status, WGPUDevice d, WGPUStringView msg, void *u, void *v) {
    device = d;
}
static void mapped(WGPUMapAsyncStatus status, WGPUStringView msg, void *u, void *v) {
    if (status != WGPUMapAsyncStatus_Success) exit(2);
    const unsigned *answer = wgpuBufferGetConstMappedRange(staging, 0, 4);
    if (!answer || *answer != 42) exit(3);
    wgpuBufferUnmap(staging);
    printf("compute ok\n");
    ready = 1;
}
static void frame(double ms) {
    wgpuInstanceProcessEvents(instance);
    if (!ready) requestAnimationFrame(frame);
}
static void closing(const Event *event) {
    if (mode == 'f') exit(7);
    if (mode == 'h') for (;;) { __asm__ volatile(""); }
    if (!ready) exit(4);
    ++saved;
    if (!createWritable("count", &saved, sizeof saved)) exit(5);
    printf("pagehide %u\n", saved);
}

int main(void) {
    fetchRange("mode", 0, &mode, 1);
    if (mode == 'z' || mode == 'g' || mode == 'a' || mode == 'm') {
        const CompressionFormat fmt = mode == 'g' ? COMPRESSION_FORMAT_GZIP :
            mode == 'a' ? COMPRESSION_FORMAT_DEFLATE : COMPRESSION_FORMAT_ZSTD;
        size_t n;
        uint8_t *frame = compressArrayBuffer(fmt, "data", 4, &n);
        if (!frame || n < 8) return 8;
        if (mode == 'm') {
            frame[4] &= ~4;
            n -= 4;
        } else {
            frame[n - (mode == 'g' ? 8 : 1)] ^= 1;
        }
        /* Ignoring the return value must not let the game continue. */
        streamWrite(decompressionStream(fmt), frame, n);
        return 9;
    }
    getFile("count", &saved, sizeof saved);
    printf("saved %u\n", saved);
    addEventListener(EVENT_PAGEHIDE, closing);
    instance = wgpuCreateInstance(NULL);
    WGPURequestAdapterCallbackInfo a = WGPU_REQUEST_ADAPTER_CALLBACK_INFO_INIT;
    a.mode = WGPUCallbackMode_AllowSpontaneous;
    a.callback = on_adapter;
    wgpuInstanceRequestAdapter(instance, NULL, a);
    WGPURequestDeviceCallbackInfo d = WGPU_REQUEST_DEVICE_CALLBACK_INFO_INIT;
    d.mode = WGPUCallbackMode_AllowSpontaneous;
    d.callback = on_device;
    wgpuAdapterRequestDevice(adapter, NULL, d);
    if (!device) return 1;

    size_t n;
    uint32_t *code = fetchArrayBuffer("answer.spv", &n);
    if (!code) return 2;
    if (mode == 'u') code[2] ^= 1; /* Different generator, still valid SPIR-V. */
    WGPUShaderSourceSPIRV source = WGPU_SHADER_SOURCE_SPIRV_INIT;
    source.code = code;
    source.codeSize = n / 4;
    WGPUShaderModuleDescriptor module = WGPU_SHADER_MODULE_DESCRIPTOR_INIT;
    module.nextInChain = &source.chain;
    WGPUComputePipelineDescriptor compute = WGPU_COMPUTE_PIPELINE_DESCRIPTOR_INIT;
    compute.compute.module = wgpuDeviceCreateShaderModule(device, &module);
    free(code);
    if (!compute.compute.module) return 3;
    WGPUComputePipeline pipeline = wgpuDeviceCreateComputePipeline(device, &compute);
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
    requestAnimationFrame(frame);
    return 0;
}
