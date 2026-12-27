static void request_device(void);
/* A texture of the cartridge on the screen: one UASTC file, fetched as the
 * compressed blocks this console's GPU reads (BC7 on a desktop, ASTC or
 * ETC2 on a Pi), every mipmap level of it. */
#include <stdio.h>
#include <stdlib.h>
#include <web.h>
#include <webgpu_ext.h>

enum { WIDTH = 1280, HEIGHT = 720 };
static WGPUAdapter adapter;
static WGPUDevice device;
static WGPUSurface surface;
static WGPUQueue queue;
static WGPURenderPipeline pipeline;
static WGPUBindGroup group;
static WGPUTextureView image_view;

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

static WGPUTextureView picture(void) {
    size_t size;
    TextureInfo *info = fetch("picture.ktx2?info", &size);
    const int blocks = info->format >= WGPUTextureFormat_BC1RGBAUnorm;
    printf("picture: %u by %u, %u levels, format %#x\n", (unsigned)info->width, (unsigned)info->height,
           (unsigned)info->mipLevelCount, (unsigned)info->format);
    WGPUTextureDescriptor desc = WGPU_TEXTURE_DESCRIPTOR_INIT;
    desc.usage = WGPUTextureUsage_TextureBinding | WGPUTextureUsage_CopyDst;
    desc.format = (WGPUTextureFormat)info->format;
    desc.size = (WGPUExtent3D){ info->width, info->height, 1 };
    desc.mipLevelCount = info->mipLevelCount;
    WGPUTexture texture = wgpuDeviceCreateTexture(device, &desc);
    for (uint32_t level = 0; level < info->mipLevelCount; level++) {
        char url[64];
        snprintf(url, sizeof url, "picture.ktx2?level=%u", (unsigned)level);
        WebBuffer image = take_buffer(url);
        size = webBufferSize(image);
        uint32_t w = info->width >> level, h = info->height >> level;
        w = w ? w : 1, h = h ? h : 1;
        /* Blocks are 4 by 4 texels, and a part of one is a whole one. */
        const uint32_t across = blocks ? (w + 3) / 4 : w, down = blocks ? (h + 3) / 4 : h;
        WGPUTexelCopyTextureInfo to = WGPU_TEXEL_COPY_TEXTURE_INFO_INIT;
        to.texture = texture;
        to.mipLevel = level;
        WGPUTexelCopyBufferLayout layout = WGPU_TEXEL_COPY_BUFFER_LAYOUT_INIT;
        layout.bytesPerRow = (uint32_t)(size / down);
        layout.rowsPerImage = down;
        const WGPUExtent3D extent = { blocks ? across * 4 : w, blocks ? down * 4 : h, 1 };
        prepare(webQueueWriteTextureAsync(queue, &to, image, &layout, &extent));
        webBufferRelease(image);
    }
    free(info);
    return wgpuTextureCreateView(texture, NULL);
}

static void frame(double ms) {
    (void)ms;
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
    outstanding=1; /* the device */
    preload("picture.ktx2?info");
    preload("quad.frag.spv");
    preload("quad.vert.spv");
    instance = wgpuCreateInstance(NULL);
    WGPURequestAdapterCallbackInfo adapter_info = WGPU_REQUEST_ADAPTER_CALLBACK_INFO_INIT;
    adapter_info.mode = WGPUCallbackMode_AllowSpontaneous;
    adapter_info.callback = on_adapter;
    wgpuInstanceRequestAdapter(instance, NULL, adapter_info);
}
static void request_device(void) {
    /* Whichever compressed formats this console's GPU has. */
    WGPUFeatureName wanted[3];
    size_t count = 0;
    const WGPUFeatureName all[] = { WGPUFeatureName_TextureCompressionBC, WGPUFeatureName_TextureCompressionETC2, WGPUFeatureName_TextureCompressionASTC };
    for (int i = 0; i < 3; i++)
        if (wgpuAdapterHasFeature(adapter, all[i])) wanted[count++] = all[i];
    WGPUDeviceDescriptor device_desc = WGPU_DEVICE_DESCRIPTOR_INIT;
    device_desc.requiredFeatureCount = count;
    device_desc.requiredFeatures = wanted;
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
    prepare(webSurfaceConfigureAsync(surface, &config));
    image_view = picture();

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
    entries[0].textureView = image_view;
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
