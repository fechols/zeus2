/* Three passes at game resolution. Only the world goes through FXAA.
 * Zeus scales the complete picture after wgpuSurfacePresent. */
#include <stdio.h>
#include <stdlib.h>
#include <web.h>
#include <webgpu_ext.h>

static void request_device(void);
static WGPUAdapter adapter;
static WGPUDevice device;
static WGPUSurface surface;
static WGPUQueue queue;
static WGPURenderPipeline scene, resolve, hud;
static WGPUBindGroup scene_group, resolve_group, hud_group;
static WGPUTextureView world;
static WGPUSampler linear_clamp;
static WGPUBuffer uniforms;

#include "../load.h"
#include "../surface.h"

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

static WGPUInstance instance;
void webStartup(void) {
    outstanding=1; /* the device */
    preload("quad.vert.spv");
    preload("scene.frag.spv");
    preload("resolve.frag.spv");
    preload("hud.frag.spv");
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

enum { SPLIT, OFF, ON };
static int mode = SPLIT;
static ZeusScaling scaling = ZEUS_SCALE_POINT;
static const char *filters[] = { "", "INTEGER", "POINT", "BILINEAR", "BICUBIC", "FSR1" };

static void next_filter(void) {
    ZeusScaling next = scaling == ZEUS_SCALE_FSR1 ? ZEUS_SCALE_INTEGER : scaling + 1;
    if (zeusSetScaling(next)) scaling = next;
}
static void key(const Event *event) {
    if (event->keyboard.repeat) return;
    if (event->keyboard.code == Space) mode = (mode + 1) % 3;
    if (event->keyboard.code == KeyF) next_filter();
}
static void controls(void) {
    static bool last_a, last_y;
    bool a = false, y = false;
    Gamepad pads[GAMEPADS];
    navigatorGetGamepads(pads);
    for (int i = 0; i < GAMEPADS; ++i) {
        if (!pads[i].connected) continue;
        a |= pads[i].buttons[0].pressed;
        y |= pads[i].buttons[3].pressed;
    }
    if (a && !last_a) mode = (mode + 1) % 3;
    if (y && !last_y) next_filter();
    last_a = a;
    last_y = y;
}

/* A small bitmap HUD. Each hex digit encodes one row of four pixels. */
static const uint32_t font[128] = {
    ['A']=0x699f999, ['B']=0xe99e99e, ['C']=0x7888887, ['E']=0xf88e88f,
    ['F']=0xf88e888, ['G']=0x788b997, ['I']=0x7222227, ['L']=0x888888f,
    ['N']=0x9ddbb99, ['O']=0x6999996, ['P']=0xe99e888, ['R']=0xe99ea99,
    ['S']=0x788611e, ['T']=0x7222222, ['U']=0x9999996, ['W']=0x9999ff9,
    ['X']=0x9996999, ['Y']=0x9996222, ['1']=0x2622227, ['/']=0x1122448,
};
typedef struct Frame {
    float width, height, seconds, mode;
    uint32_t labels[4][16];
} Frame;
static void label(uint32_t row[16], const char *text) {
    for (int i = 0; text[i] && i < 16; ++i) row[i] = font[(unsigned char)text[i]];
}

static WGPUBindGroup bindings(WGPURenderPipeline pipeline, WGPUTextureView input) {
    WGPUBindGroupEntry entries[] = {
        WGPU_BIND_GROUP_ENTRY_INIT, WGPU_BIND_GROUP_ENTRY_INIT, WGPU_BIND_GROUP_ENTRY_INIT
    };
    entries[0].binding = 0;
    entries[0].buffer = uniforms;
    entries[0].size = sizeof(Frame);
    entries[1].binding = 1;
    entries[1].textureView = input;
    entries[2].binding = 2;
    entries[2].sampler = linear_clamp;
    WGPUBindGroupDescriptor desc = WGPU_BIND_GROUP_DESCRIPTOR_INIT;
    desc.layout = wgpuRenderPipelineGetBindGroupLayout(pipeline, 0);
    desc.entryCount = input ? 3 : 1;
    desc.entries = entries;
    WGPUBindGroup group = wgpuDeviceCreateBindGroup(device, &desc);
    wgpuBindGroupLayoutRelease(desc.layout);
    return group;
}

/* Called at startup and each time a new surface size takes effect. */
static void resized_targets(void) {
    if (resolve_group) wgpuBindGroupRelease(resolve_group);
    if (world) wgpuTextureViewRelease(world);
    WGPUTextureDescriptor desc = WGPU_TEXTURE_DESCRIPTOR_INIT;
    desc.size = (WGPUExtent3D){ width, height, 1 };
    desc.format = WGPUTextureFormat_RGBA8Unorm;
    desc.usage = WGPUTextureUsage_RenderAttachment | WGPUTextureUsage_TextureBinding;
    WGPUTexture texture = wgpuDeviceCreateTexture(device, &desc);
    world = wgpuTextureCreateView(texture, NULL);
    wgpuTextureRelease(texture);
    resolve_group = bindings(resolve, world);
}

static void draw(WGPUCommandEncoder encoder, WGPUTextureView target, WGPULoadOp load,
                 WGPURenderPipeline pipeline, WGPUBindGroup group) {
    WGPURenderPassColorAttachment colour = WGPU_RENDER_PASS_COLOR_ATTACHMENT_INIT;
    colour.view = target;
    colour.loadOp = load;
    colour.storeOp = WGPUStoreOp_Store;
    colour.clearValue = (WGPUColor){ 0, 0, 0, 1 };
    WGPURenderPassDescriptor desc = WGPU_RENDER_PASS_DESCRIPTOR_INIT;
    desc.colorAttachmentCount = 1;
    desc.colorAttachments = &colour;
    WGPURenderPassEncoder pass = wgpuCommandEncoderBeginRenderPass(encoder, &desc);
    wgpuRenderPassEncoderSetPipeline(pass, pipeline);
    wgpuRenderPassEncoderSetBindGroup(pass, 0, group, 0, NULL);
    wgpuRenderPassEncoderDraw(pass, 3, 1, 0, 0);
    wgpuRenderPassEncoderEnd(pass);
    wgpuRenderPassEncoderRelease(pass);
}

static void frame(double ms) {
    controls();
    update_surface();
    Frame data = { width, height, (float)(ms / 1000.0), mode, {{0}} };
    label(data.labels[0], "RAW");
    label(data.labels[1], "FXAA");
    label(data.labels[2], "SPACE/A  FXAA");
    char filter[17];
    snprintf(filter, sizeof filter, "F/Y  %s", filters[scaling]);
    label(data.labels[3], filter);
    wgpuQueueWriteBuffer(queue, uniforms, 0, &data, sizeof data);

    WGPUSurfaceTexture target = WGPU_SURFACE_TEXTURE_INIT;
    wgpuSurfaceGetCurrentTexture(surface, &target);
    WGPUTextureView screen = wgpuTextureCreateView(target.texture, NULL);
    WGPUCommandEncoder encoder = wgpuDeviceCreateCommandEncoder(device, NULL);

    /* 1. Render the world without any interface elements. */
    draw(encoder, world, WGPULoadOp_Clear, scene, scene_group);
    /* 2. Read the world and write the raw or filtered result to the surface. */
    draw(encoder, screen, WGPULoadOp_Clear, resolve, resolve_group);
    /* 3. Keep that result. Draw crisp labels, divider and reticle over it. */
    draw(encoder, screen, WGPULoadOp_Load, hud, hud_group);

    WGPUCommandBuffer commands = wgpuCommandEncoderFinish(encoder, NULL);
    wgpuQueueSubmit(queue, 1, &commands);
    wgpuCommandBufferRelease(commands);
    wgpuCommandEncoderRelease(encoder);
    wgpuSurfacePresent(surface);
    wgpuTextureViewRelease(screen);
    wgpuTextureRelease(target.texture);
    requestAnimationFrame(frame);
}

static int setup(void) {
    queue = wgpuDeviceGetQueue(device);
    WGPUSurfaceDescriptor desc = WGPU_SURFACE_DESCRIPTOR_INIT;
    surface = wgpuInstanceCreateSurface(instance, &desc);
    configure_surface();

    WGPUColorTargetState target = WGPU_COLOR_TARGET_STATE_INIT;
    target.format = WGPUTextureFormat_RGBA8Unorm;
    WGPUFragmentState fragment = WGPU_FRAGMENT_STATE_INIT;
    fragment.targetCount = 1;
    fragment.targets = &target;
    WGPURenderPipelineDescriptor pipeline = WGPU_RENDER_PIPELINE_DESCRIPTOR_INIT;
    pipeline.vertex.module = shader("quad.vert.spv");
    pipeline.fragment = &fragment;
    fragment.module = shader("scene.frag.spv");
    compile_pipeline(device, &pipeline, &scene);
    fragment.module = shader("resolve.frag.spv");
    compile_pipeline(device, &pipeline, &resolve);
    fragment.module = shader("hud.frag.spv");
    compile_pipeline(device, &pipeline, &hud);
    return 0;
}
static int finish_setup(void) {
    WGPUBufferDescriptor buffer = WGPU_BUFFER_DESCRIPTOR_INIT;
    buffer.usage = WGPUBufferUsage_Uniform | WGPUBufferUsage_CopyDst;
    buffer.size = sizeof(Frame);
    uniforms = wgpuDeviceCreateBuffer(device, &buffer);
    WGPUSamplerDescriptor sampler = WGPU_SAMPLER_DESCRIPTOR_INIT;
    sampler.minFilter = sampler.magFilter = WGPUFilterMode_Linear;
    sampler.addressModeU = sampler.addressModeV = WGPUAddressMode_ClampToEdge;
    linear_clamp = wgpuDeviceCreateSampler(device, &sampler);
    scene_group = bindings(scene, NULL);
    hud_group = bindings(hud, NULL);
    resized_targets();
    addEventListener(EVENT_KEYDOWN, key);
    requestAnimationFrame(frame);
    return 0;
}
int main(void) { return 0; }
