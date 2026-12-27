static void request_device(void);
/* WebGPU with no JavaScript: a triangle that turns once every four seconds.
 * The shaders are SPIR-V files of the cartridge, compiled before it starts. */
#include <math.h>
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
static WGPUBuffer vertices;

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

static WGPUShaderModule shader(const char *url) {
    size_t size;
    void *code = take_asset(url, &size);
    if (!code) {
        fprintf(stderr, "%s: not in the cartridge\n", url);
        exit(1);
    }
    WGPUShaderSourceSPIRV spirv = WGPU_SHADER_SOURCE_SPIRV_INIT;
    spirv.codeSize = (uint32_t)(size / 4);
    spirv.code = code;
    WGPUShaderModuleDescriptor desc = WGPU_SHADER_MODULE_DESCRIPTOR_INIT;
    desc.nextInChain = &spirv.chain;
    WGPUShaderModule module = wgpuDeviceCreateShaderModule(device, &desc);
    free(code);
    return module;
}

static void frame(double ms) {
    /* Position (x, y) and colour (r, g, b) of each corner. */
    const float turn = (float)fmod(ms, 4000) / 4000;
    float corners[15];
    for (int i = 0; i < 3; i++) {
        const float angle = 6.2831853f * (turn + (float)i / 3);
        corners[i * 5 + 0] = 0.8f * sinf(angle) * HEIGHT / WIDTH;
        corners[i * 5 + 1] = 0.8f * cosf(angle);
        corners[i * 5 + 2] = i == 0;
        corners[i * 5 + 3] = i == 1;
        corners[i * 5 + 4] = i == 2;
    }
    wgpuQueueWriteBuffer(queue, vertices, 0, corners, sizeof corners);

    WGPUSurfaceTexture target = WGPU_SURFACE_TEXTURE_INIT;
    wgpuSurfaceGetCurrentTexture(surface, &target);
    WGPUTextureView view = wgpuTextureCreateView(target.texture, NULL);
    WGPUCommandEncoder encoder = wgpuDeviceCreateCommandEncoder(device, NULL);
    WGPURenderPassColorAttachment colour = WGPU_RENDER_PASS_COLOR_ATTACHMENT_INIT;
    colour.view = view;
    colour.loadOp = WGPULoadOp_Clear;
    colour.storeOp = WGPUStoreOp_Store;
    colour.clearValue = (WGPUColor){ 0, 0, 64.0 / 255, 1 };
    WGPURenderPassDescriptor pass_desc = WGPU_RENDER_PASS_DESCRIPTOR_INIT;
    pass_desc.colorAttachmentCount = 1;
    pass_desc.colorAttachments = &colour;
    WGPURenderPassEncoder pass = wgpuCommandEncoderBeginRenderPass(encoder, &pass_desc);
    wgpuRenderPassEncoderSetPipeline(pass, pipeline);
    wgpuRenderPassEncoderSetVertexBuffer(pass, 0, vertices, 0, WGPU_WHOLE_SIZE);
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

#ifdef SPIN_KEYBOARD
/* A build for trying the console's keyboard: what it types is printed. */
#include <stdio.h>
static void typed(const Event *e) {
    if (e->type == EVENT_COMPOSITIONEND) printf("typed \"%s\"\n", e->composition.data);
    else if (e->type == EVENT_KEYDOWN) printf("key %s\n", e->keyboard.key);
    else printf("keyboard at %.0f,%.0f size %.0fx%.0f\n", e->geometry.x, e->geometry.y, e->geometry.width, e->geometry.height);
    fflush(stdout);
}
#endif
static WGPUInstance instance;
void webStartup(void) {
    outstanding=1; /* the device */
    preload("tri.frag.spv");
    preload("tri.vert.spv");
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
    if (!device) {
        fprintf(stderr, "no WebGPU device\n");
        return 1;
    }
    queue = wgpuDeviceGetQueue(device);

    WGPUSurfaceDescriptor surface_desc = WGPU_SURFACE_DESCRIPTOR_INIT;
    surface = wgpuInstanceCreateSurface(instance, &surface_desc);
    WGPUSurfaceConfiguration config = WGPU_SURFACE_CONFIGURATION_INIT;
    config.device = device;
    config.format = WGPUTextureFormat_RGBA8Unorm;
    config.width = WIDTH;
    config.height = HEIGHT;
    wgpuSurfaceConfigure(surface, &config);

    WGPUShaderModule vertex_shader = shader("tri.vert.spv");
    WGPUShaderModule fragment_shader = shader("tri.frag.spv");
    const WGPUVertexAttribute attributes[] = {
        { .format = WGPUVertexFormat_Float32x2, .offset = 0, .shaderLocation = 0 },
        { .format = WGPUVertexFormat_Float32x3, .offset = 8, .shaderLocation = 1 },
    };
    WGPUVertexBufferLayout layout = WGPU_VERTEX_BUFFER_LAYOUT_INIT;
    layout.stepMode = WGPUVertexStepMode_Vertex;
    layout.arrayStride = 20;
    layout.attributeCount = 2;
    layout.attributes = attributes;
    WGPUColorTargetState target = WGPU_COLOR_TARGET_STATE_INIT;
    target.format = WGPUTextureFormat_RGBA8Unorm;
    WGPUFragmentState fragment = WGPU_FRAGMENT_STATE_INIT;
    fragment.module = fragment_shader;
    fragment.targetCount = 1;
    fragment.targets = &target;
    WGPURenderPipelineDescriptor pipeline_desc = WGPU_RENDER_PIPELINE_DESCRIPTOR_INIT;
    pipeline_desc.vertex.module = vertex_shader;
    pipeline_desc.vertex.bufferCount = 1;
    pipeline_desc.vertex.buffers = &layout;
    pipeline_desc.fragment = &fragment;
    compile_pipeline(device, &pipeline_desc, &pipeline);
    return 0;
}
static int finish_setup(void) {
    WGPUBufferDescriptor buffer_desc = WGPU_BUFFER_DESCRIPTOR_INIT;
    buffer_desc.usage = WGPUBufferUsage_Vertex | WGPUBufferUsage_CopyDst;
    buffer_desc.size = 15 * sizeof(float);
    vertices = wgpuDeviceCreateBuffer(device, &buffer_desc);

    requestAnimationFrame(frame);
    return 0;
}

int main(void) {
#ifdef SPIN_KEYBOARD
    addEventListener(EVENT_COMPOSITIONEND, typed);
    addEventListener(EVENT_KEYDOWN, typed);
    addEventListener(EVENT_GEOMETRYCHANGE, typed);
    virtualKeyboardShow();
#endif
    return 0;
}
