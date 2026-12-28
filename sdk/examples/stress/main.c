static void request_device(void);
/* A stand-in for a 3D game, to measure a console with: a field of turning
 * cubes, each its own draw call, drawn twice a frame (into a shadow map,
 * then lit, textured and shadowed on the screen), four more threads at work
 * every frame, and sixteen oscillators and a worklet sounding.
 * Keys 1-4 or gamepad buttons 0-3 choose the load (250, 1000, 2500 or 5000
 * cubes); keys 5, 6 and 7 the picture (540, 720 or 1080 lines). A cartridge
 * may start otherwise with a config.txt of "<level> <lines>". */
#include <math.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <web.h>
#include <webaudio.h>
#include <webgpu_ext.h>

enum { MOST = 5000, STRIDE = 256, SHADOW = 2048, THREADS = 4, WORK = 1 << 20, VOICES = 16 };
static const int loads[] = { 250, 1000, 2500, MOST };
static int level = 1, lines = 720, wanted_level, wanted_lines;
static WGPUAdapter adapter;
static WGPUDevice device;
static WGPUSurface surface;
static WGPUQueue queue;
static WGPURenderPipeline shadow_pipeline, scene_pipeline;
static WGPUBindGroup uniforms, textures;
static WGPUBuffer frame_buffer, object_buffer, vertices, indices;
static WGPUTextureView shadow_view, depth_view;
static uint8_t objects[MOST * STRIDE];
static pthread_barrier_t begin, end;
static uint32_t sums[THREADS];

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
/* The cartridge's one texture, as sdk/examples/texture loads it. */
static WGPUTextureView picture(void) {
    size_t size;
    TextureInfo *info = fetch("picture.ktx2?info", &size);
    const int blocks = info->format >= WGPUTextureFormat_BC1RGBAUnorm;
    WGPUTextureDescriptor desc = WGPU_TEXTURE_DESCRIPTOR_INIT;
    desc.usage = WGPUTextureUsage_TextureBinding | WGPUTextureUsage_CopyDst;
    desc.format = (WGPUTextureFormat)info->format;
    desc.size = (WGPUExtent3D){ info->width, info->height, 1 };
    desc.mipLevelCount = info->mipLevelCount;
    WGPUTexture texture = wgpuDeviceCreateTexture(device, &desc);
    for (uint32_t mip = 0; mip < info->mipLevelCount; mip++) {
        char url[64];
        snprintf(url, sizeof url, "picture.ktx2?level=%u", (unsigned)mip);
        WebBuffer image = take_buffer(url);
        size = webBufferSize(image);
        uint32_t w = info->width >> mip, h = info->height >> mip;
        w = w ? w : 1, h = h ? h : 1;
        const uint32_t across = blocks ? (w + 3) / 4 : w, down = blocks ? (h + 3) / 4 : h;
        WGPUTexelCopyTextureInfo to = WGPU_TEXEL_COPY_TEXTURE_INFO_INIT;
        to.texture = texture;
        to.mipLevel = mip;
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
static WGPUTextureView depth(uint32_t width, uint32_t height) {
    WGPUTextureDescriptor desc = WGPU_TEXTURE_DESCRIPTOR_INIT;
    desc.usage = WGPUTextureUsage_RenderAttachment | WGPUTextureUsage_TextureBinding;
    desc.format = WGPUTextureFormat_Depth32Float;
    desc.size = (WGPUExtent3D){ width, height, 1 };
    WGPUTexture texture = wgpuDeviceCreateTexture(device, &desc);
    WGPUTextureView view = wgpuTextureCreateView(texture, NULL);
    wgpuTextureRelease(texture);
    return view;
}
static WGPUBuffer buffer(WGPUBufferUsage usage, const void *data, size_t size) {
    WGPUBufferDescriptor desc = WGPU_BUFFER_DESCRIPTOR_INIT;
    desc.usage = usage | WGPUBufferUsage_CopyDst;
    desc.size = size;
    WGPUBuffer b = wgpuDeviceCreateBuffer(device, &desc);
    if (data) {
        WebBuffer bytes = webBufferCopy(data, size);
        prepare(webQueueWriteBufferAsync(queue, b, 0, bytes, 0, size));
        webBufferRelease(bytes);
    }
    return b;
}
/* The keys change the height, the window determines the aspect. */
static int width, pending_width, pending_lines;
static int picture_width(int height) {
    int h = windowInnerHeight();
    return (height * windowInnerWidth() + h / 2) / h;
}
static void resized(const Event *e) {
    (void)e;
    if (!wanted_lines) wanted_lines = pending_lines ? pending_lines : lines;
}
static void configured(WebPromise p, void *user) {
    (void)user;
    bool initial = !depth_view;
    if (!webPromiseGetError(p)) {
        lines = pending_lines;
        width = pending_width;
        if (depth_view) wgpuTextureViewRelease(depth_view);
        depth_view = depth(width, lines);
        printf("stress: %d cubes at %d by %d\n", loads[level - 1], width, lines);
    } else {
        fprintf(stderr, "resize refused (%d), keeping the current size\n", webPromiseGetError(p));
    }
    pending_lines = 0;
    if (initial) prepared(p, NULL);
}
static void configure(int height) {
    WGPUSurfaceConfiguration config = WGPU_SURFACE_CONFIGURATION_INIT;
    config.device = device;
    config.format = WGPUTextureFormat_RGBA8UnormSrgb;
    config.width = pending_width = picture_width(height);
    config.height = (uint32_t)height;
    if (!depth_view) compiling++;
    pending_lines = height;
    WebPromise p = webSurfaceConfigureAsync(surface, &config);
    if (!webPromiseThen(p, configured, NULL)) exit(1);
    webPromiseRelease(p);
}

/* Matrices are sixteen floats, a column after a column. */
static void multiply(float *to, const float *a, const float *b) {
    float m[16];
    for (int c = 0; c < 4; c++)
        for (int r = 0; r < 4; r++)
            m[c * 4 + r] = a[r] * b[c * 4] + a[4 + r] * b[c * 4 + 1] + a[8 + r] * b[c * 4 + 2] + a[12 + r] * b[c * 4 + 3];
    memcpy(to, m, sizeof m);
}
/* Seen from `eye` towards the middle of the field, with +y up. */
static void look(float *m, const float *eye) {
    const float d = sqrtf(eye[0] * eye[0] + eye[1] * eye[1] + eye[2] * eye[2]);
    const float f[3] = { -eye[0] / d, -eye[1] / d, -eye[2] / d };
    const float sl = sqrtf(f[0] * f[0] + f[2] * f[2]);
    const float s[3] = { -f[2] / sl, 0, f[0] / sl };
    const float u[3] = { s[1] * f[2] - s[2] * f[1], s[2] * f[0] - s[0] * f[2], s[0] * f[1] - s[1] * f[0] };
    const float v[16] = { s[0], u[0], -f[0], 0, s[1], u[1], -f[1], 0, s[2], u[2], -f[2], 0, 0, 0, -d, 1 };
    memcpy(m, v, sizeof v);
}

static void *worker(void *arg) {
    const uintptr_t id = (uintptr_t)arg;
    for (uint32_t x = (uint32_t)id;;) {
        pthread_barrier_wait(&begin);
        for (int i = 0; i < WORK; i++) x = (x * 1664525u + 1013904223u) ^ x >> 13;
        sums[id] = x;
        pthread_barrier_wait(&end);
    }
    return NULL;
}
static bool process(const float *inputs, float *outputs, const WAAudioWorkletGlobalScope *scope, void *userdata) {
    (void)inputs;
    double *phase = userdata;
    for (int i = 0; i < 128; i++) {
        outputs[i] = outputs[128 + i] = 0.05f * (float)sin(*phase);
        *phase = fmod(*phase + 6.283185307179586 * 660 / scope->sampleRate, 6.283185307179586);
    }
    return true;
}
static void on_key(const Event *e) {
    const uint32_t code = e->keyboard.code;
    if (code >= Digit1 && code <= Digit4) wanted_level = (int)(code - Digit1) + 1;
    if (code >= Digit5 && code <= Digit7) wanted_lines = (const int[]){ 540, 720, 1080 }[code - Digit5];
}

static void draw(WGPUCommandEncoder encoder, WGPURenderPipeline pipeline, WGPUTextureView colour_view, WGPUTextureView depth_view_, int count) {
    WGPURenderPassColorAttachment colour = WGPU_RENDER_PASS_COLOR_ATTACHMENT_INIT;
    colour.view = colour_view;
    colour.loadOp = WGPULoadOp_Clear;
    colour.storeOp = WGPUStoreOp_Store;
    colour.clearValue = (WGPUColor){ 0.02, 0.03, 0.08, 1 };
    WGPURenderPassDepthStencilAttachment deep = WGPU_RENDER_PASS_DEPTH_STENCIL_ATTACHMENT_INIT;
    deep.view = depth_view_;
    deep.depthLoadOp = WGPULoadOp_Clear;
    deep.depthStoreOp = colour_view ? WGPUStoreOp_Discard : WGPUStoreOp_Store;
    deep.depthClearValue = 1;
    WGPURenderPassDescriptor desc = WGPU_RENDER_PASS_DESCRIPTOR_INIT;
    desc.colorAttachmentCount = colour_view ? 1 : 0;
    desc.colorAttachments = &colour;
    desc.depthStencilAttachment = &deep;
    WGPURenderPassEncoder pass = wgpuCommandEncoderBeginRenderPass(encoder, &desc);
    wgpuRenderPassEncoderSetPipeline(pass, pipeline);
    wgpuRenderPassEncoderSetVertexBuffer(pass, 0, vertices, 0, WGPU_WHOLE_SIZE);
    wgpuRenderPassEncoderSetIndexBuffer(pass, indices, WGPUIndexFormat_Uint16, 0, WGPU_WHOLE_SIZE);
    if (colour_view) wgpuRenderPassEncoderSetBindGroup(pass, 1, textures, 0, NULL);
    for (int i = 0; i < count; i++) {
        const uint32_t offset = (uint32_t)i * STRIDE;
        wgpuRenderPassEncoderSetBindGroup(pass, 0, uniforms, 1, &offset);
        wgpuRenderPassEncoderDrawIndexed(pass, 36, 1, 0, 0, 0);
    }
    wgpuRenderPassEncoderEnd(pass);
    wgpuRenderPassEncoderRelease(pass);
}

static void frame(double ms) {
    Gamepad pads[GAMEPADS];
    navigatorGetGamepads(pads);
    for (int p = 0; p < GAMEPADS; p++)
        for (int b = 0; b < 4; b++)
            if (pads[p].connected && pads[p].buttons[b].pressed) wanted_level = b + 1;
    if (wanted_level) level = wanted_level;
    if (!pending_lines && wanted_lines) {
        if (wanted_lines != lines || picture_width(wanted_lines) != width) configure(wanted_lines);
        wanted_lines = 0;
    }
    const int count = loads[level - 1], side = (int)ceilf(sqrtf((float)count));
    const float t = (float)ms / 1000, reach = (float)side * 1.25f + 2;

    pthread_barrier_wait(&begin); /* the other threads work while this one does */
    /* The ground, then the cubes: a matrix and a colour each. */
    for (int i = 0; i < count; i++) {
        float *o = (float *)(objects + (size_t)i * STRIDE);
        const float turn = i ? t + (float)i : 0, c = cosf(turn), s = sinf(turn);
        const float x = (float)(i % side) * 2.5f - reach + 3.25f, z = (float)(i / side) * 2.5f - reach + 3.25f;
        const float sx = i ? 1 : reach * 2, sy = i ? 1 : 0.2f;
        const float m[20] = { c * sx, 0, -s * sx, 0, 0, sy, 0, 0, s * sx, 0, c * sx, 0,
                              i ? x : 0, i ? 1 + 0.5f * sinf(t * 2 + (float)i) : -0.1f, i ? z : 0, 1,
                              i ? 0.6f + 0.4f * sinf((float)i) : 0.5f, i ? 0.6f + 0.4f * sinf((float)i * 1.7f) : 0.55f, i ? 0.6f + 0.4f * sinf((float)i * 2.9f) : 0.5f, 1 };
        memcpy(o, m, sizeof m);
    }
    /* The camera circles slowly; the sun stands still. Clip space is WebGPU's: y up, z from 0 to 1. */
    const float eye[3] = { reach * 1.1f * sinf(t * 0.1f), reach * 0.7f, reach * 1.1f * cosf(t * 0.1f) };
    const float sun[3] = { 0.37f, 0.84f, 0.4f }, far_ = reach * 4, f = 1 / tanf(0.4f), r = reach * 1.5f;
    const float above[3] = { sun[0] * reach * 2, sun[1] * reach * 2, sun[2] * reach * 2 };
    const float lens[16] = { f * lines / width, 0, 0, 0, 0, f, 0, 0, 0, 0, far_ / (1 - far_), -1, 0, 0, far_ / (1 - far_), 0 };
    const float flat[16] = { 1 / r, 0, 0, 0, 0, 1 / r, 0, 0, 0, 0, -1 / far_, 0, 0, 0, 0, 1 };
    float uniform[36] = { [32] = sun[0], sun[1], sun[2], 0 }, view[16];
    look(view, eye);
    multiply(uniform, lens, view);
    look(view, above);
    multiply(uniform + 16, flat, view);
    pthread_barrier_wait(&end);

    wgpuQueueWriteBuffer(queue, frame_buffer, 0, uniform, sizeof uniform);
    wgpuQueueWriteBuffer(queue, object_buffer, 0, objects, (size_t)count * STRIDE);
    WGPUSurfaceTexture target = WGPU_SURFACE_TEXTURE_INIT;
    wgpuSurfaceGetCurrentTexture(surface, &target);
    WGPUTextureView view_ = wgpuTextureCreateView(target.texture, NULL);
    WGPUCommandEncoder encoder = wgpuDeviceCreateCommandEncoder(device, NULL);
    draw(encoder, shadow_pipeline, NULL, shadow_view, count);
    draw(encoder, scene_pipeline, view_, depth_view, count);
    WGPUCommandBuffer commands = wgpuCommandEncoderFinish(encoder, NULL);
    wgpuQueueSubmit(queue, 1, &commands);
    wgpuCommandBufferRelease(commands);
    wgpuCommandEncoderRelease(encoder);
    wgpuSurfacePresent(surface);
    wgpuTextureViewRelease(view_);
    wgpuTextureRelease(target.texture);
    requestAnimationFrame(frame);
}

static WGPUInstance instance;
void webStartup(void) {
    outstanding=1; /* the device */
    preload("config.txt");
    preload("picture.ktx2?info");
    preload("scene.frag.spv");
    preload("scene.vert.spv");
    preload("shadow.vert.spv");
    instance = wgpuCreateInstance(NULL);
    WGPURequestAdapterCallbackInfo adapter_info = WGPU_REQUEST_ADAPTER_CALLBACK_INFO_INIT;
    adapter_info.mode = WGPUCallbackMode_AllowSpontaneous;
    adapter_info.callback = on_adapter;
    wgpuInstanceRequestAdapter(instance, NULL, adapter_info);
}
static void request_device(void) {
    WGPUFeatureName wanted[3];
    size_t features = 0;
    const WGPUFeatureName all[] = { WGPUFeatureName_TextureCompressionBC, WGPUFeatureName_TextureCompressionETC2, WGPUFeatureName_TextureCompressionASTC };
    for (int i = 0; i < 3; i++)
        if (wgpuAdapterHasFeature(adapter, all[i])) wanted[features++] = all[i];
    WGPUDeviceDescriptor device_desc = WGPU_DEVICE_DESCRIPTOR_INIT;
    device_desc.requiredFeatureCount = features;
    device_desc.requiredFeatures = wanted;
    device_desc.uncapturedErrorCallbackInfo.callback = on_error;
    WGPURequestDeviceCallbackInfo device_info = WGPU_REQUEST_DEVICE_CALLBACK_INFO_INIT;
    device_info.mode = WGPUCallbackMode_AllowSpontaneous;
    device_info.callback = on_device;
    wgpuAdapterRequestDevice(adapter, &device_desc, device_info);
}
static int setup(void) {
    size_t size;
    lines = windowInnerHeight();
    char *config = take_asset("config.txt", &size);
    if (config && size < 32) {
        char text[32] = { 0 };
        memcpy(text, config, size);
        sscanf(text, "%d %d", &level, &lines);
    }
    if (level < 1 || level > 4 || lines < 360 || lines > 2160) level = 1, lines = 720;

    free(config);

    if (!device) return 1;
    queue = wgpuDeviceGetQueue(device);
    WGPUSurfaceDescriptor surface_desc = WGPU_SURFACE_DESCRIPTOR_INIT;
    surface = wgpuInstanceCreateSurface(instance, &surface_desc);
    addEventListener(EVENT_RESIZE, resized);
    configure(lines);
    shadow_view = depth(SHADOW, SHADOW);

    /* A cube: each face's four corners as position, normal and texture coordinate. */
    float corners[24 * 8];
    uint16_t order[36];
    for (int face = 0; face < 6; face++) {
        const int axis = face / 2, u = (axis + 1) % 3, v = (axis + 2) % 3;
        const float out = face % 2 ? -1 : 1;
        for (int i = 0; i < 4; i++) {
            float *c = corners + (face * 4 + i) * 8;
            memset(c, 0, 8 * sizeof *c);
            c[6] = i == 1 || i == 2, c[7] = i >= 2;
            c[axis] = out * 0.5f, c[u] = (c[6] - 0.5f) * out, c[v] = c[7] - 0.5f;
            c[3 + axis] = out;
        }
        for (int i = 0; i < 6; i++) order[face * 6 + i] = (uint16_t)(face * 4 + (const int[]){ 0, 1, 2, 0, 2, 3 }[i]);
    }
    vertices = buffer(WGPUBufferUsage_Vertex, corners, sizeof corners);
    indices = buffer(WGPUBufferUsage_Index, order, sizeof order);
    frame_buffer = buffer(WGPUBufferUsage_Uniform, NULL, 144);
    object_buffer = buffer(WGPUBufferUsage_Uniform, NULL, sizeof objects);

    /* Group 0 is the frame's uniforms and one cube's, at an offset; group 1 the textures. */
    WGPUBindGroupLayoutEntry slots[4] = { WGPU_BIND_GROUP_LAYOUT_ENTRY_INIT, WGPU_BIND_GROUP_LAYOUT_ENTRY_INIT, WGPU_BIND_GROUP_LAYOUT_ENTRY_INIT, WGPU_BIND_GROUP_LAYOUT_ENTRY_INIT };
    for (uint32_t i = 0; i < 4; i++) slots[i].binding = i, slots[i].visibility = WGPUShaderStage_Vertex | WGPUShaderStage_Fragment;
    slots[0].buffer.type = slots[1].buffer.type = WGPUBufferBindingType_Uniform;
    slots[1].buffer.hasDynamicOffset = true;
    WGPUBindGroupLayoutDescriptor layout_desc = WGPU_BIND_GROUP_LAYOUT_DESCRIPTOR_INIT;
    layout_desc.entryCount = 2;
    layout_desc.entries = slots;
    WGPUBindGroupLayout layouts[2];
    layouts[0] = wgpuDeviceCreateBindGroupLayout(device, &layout_desc);
    slots[0].buffer.type = slots[1].buffer.type = WGPUBufferBindingType_BindingNotUsed;
    slots[1].buffer.hasDynamicOffset = false;
    slots[0].texture.sampleType = WGPUTextureSampleType_Float;
    slots[1].sampler.type = WGPUSamplerBindingType_Filtering;
    slots[2].texture.sampleType = WGPUTextureSampleType_Depth;
    slots[3].sampler.type = WGPUSamplerBindingType_Comparison;
    slots[0].texture.viewDimension = slots[2].texture.viewDimension = WGPUTextureViewDimension_2D;
    layout_desc.entryCount = 4;
    layouts[1] = wgpuDeviceCreateBindGroupLayout(device, &layout_desc);

    WGPUBindGroupEntry entries[4] = { WGPU_BIND_GROUP_ENTRY_INIT, WGPU_BIND_GROUP_ENTRY_INIT, WGPU_BIND_GROUP_ENTRY_INIT, WGPU_BIND_GROUP_ENTRY_INIT };
    for (uint32_t i = 0; i < 4; i++) entries[i].binding = i;
    entries[0].buffer = frame_buffer, entries[0].size = 144;
    entries[1].buffer = object_buffer, entries[1].size = 80;
    WGPUBindGroupDescriptor group_desc = WGPU_BIND_GROUP_DESCRIPTOR_INIT;
    group_desc.layout = layouts[0];
    group_desc.entryCount = 2;
    group_desc.entries = entries;
    uniforms = wgpuDeviceCreateBindGroup(device, &group_desc);
    WGPUSamplerDescriptor sampler_desc = WGPU_SAMPLER_DESCRIPTOR_INIT;
    sampler_desc.magFilter = sampler_desc.minFilter = WGPUFilterMode_Linear;
    sampler_desc.mipmapFilter = WGPUMipmapFilterMode_Linear;
    entries[0] = entries[1] = (WGPUBindGroupEntry)WGPU_BIND_GROUP_ENTRY_INIT;
    entries[1].binding = 1;
    entries[0].textureView = picture();
    entries[1].sampler = wgpuDeviceCreateSampler(device, &sampler_desc);
    sampler_desc.mipmapFilter = WGPUMipmapFilterMode_Nearest;
    sampler_desc.compare = WGPUCompareFunction_Less;
    entries[2].textureView = shadow_view;
    entries[3].sampler = wgpuDeviceCreateSampler(device, &sampler_desc);
    group_desc.layout = layouts[1];
    group_desc.entryCount = 4;
    textures = wgpuDeviceCreateBindGroup(device, &group_desc);

    const WGPUVertexAttribute attributes[] = {
        { .format = WGPUVertexFormat_Float32x3, .offset = 0, .shaderLocation = 0 },
        { .format = WGPUVertexFormat_Float32x3, .offset = 12, .shaderLocation = 1 },
        { .format = WGPUVertexFormat_Float32x2, .offset = 24, .shaderLocation = 2 },
    };
    WGPUVertexBufferLayout vertex_layout = WGPU_VERTEX_BUFFER_LAYOUT_INIT;
    vertex_layout.stepMode = WGPUVertexStepMode_Vertex;
    vertex_layout.arrayStride = 32;
    vertex_layout.attributeCount = 1;
    vertex_layout.attributes = attributes;
    WGPUPipelineLayoutDescriptor pipeline_layout = WGPU_PIPELINE_LAYOUT_DESCRIPTOR_INIT;
    pipeline_layout.bindGroupLayoutCount = 1;
    pipeline_layout.bindGroupLayouts = layouts;
    WGPUDepthStencilState deep = WGPU_DEPTH_STENCIL_STATE_INIT;
    deep.format = WGPUTextureFormat_Depth32Float;
    deep.depthWriteEnabled = WGPUOptionalBool_True;
    deep.depthCompare = WGPUCompareFunction_Less;
    WGPURenderPipelineDescriptor desc = WGPU_RENDER_PIPELINE_DESCRIPTOR_INIT;
    desc.layout = wgpuDeviceCreatePipelineLayout(device, &pipeline_layout);
    desc.vertex.module = shader("shadow.vert.spv");
    desc.vertex.bufferCount = 1;
    desc.vertex.buffers = &vertex_layout;
    desc.primitive.cullMode = WGPUCullMode_Back;
    desc.depthStencil = &deep;
    compile_pipeline(device, &desc, &shadow_pipeline);
    WGPUColorTargetState target = WGPU_COLOR_TARGET_STATE_INIT;
    target.format = WGPUTextureFormat_RGBA8UnormSrgb;
    WGPUFragmentState fragment = WGPU_FRAGMENT_STATE_INIT;
    fragment.module = shader("scene.frag.spv");
    fragment.targetCount = 1;
    fragment.targets = &target;
    vertex_layout.attributeCount = 3;
    pipeline_layout.bindGroupLayoutCount = 2;
    desc.layout = wgpuDeviceCreatePipelineLayout(device, &pipeline_layout);
    desc.vertex.module = shader("scene.vert.spv");
    desc.fragment = &fragment;
    compile_pipeline(device, &desc, &scene_pipeline);
    return 0;
}
static int finish_setup(void) {

    pthread_barrier_init(&begin, NULL, THREADS + 1);
    pthread_barrier_init(&end, NULL, THREADS + 1);
    for (uintptr_t i = 0; i < THREADS; i++) {
        pthread_t thread;
        if (pthread_create(&thread, NULL, worker, (void *)i)) return 1;
    }

    static double phase;
    const WAAudioContext context = waAudioContextCreate();
    if (!context) return 1;
    const WAAudioNode destination = waBaseAudioContextGetDestination(context);
    for (int i = 0; i < VOICES; i++) {
        const WAAudioNode oscillator = waBaseAudioContextCreateOscillator(context);
        const WAAudioNode gain = waBaseAudioContextCreateGain(context);
        waOscillatorNodeSetType(oscillator, (WAOscillatorType)(i % 4));
        waAudioParamSetValue(waOscillatorNodeGetFrequency(oscillator), 110 * powf(2, (float)i / 4));
        waAudioParamSetValue(waGainNodeGetGain(gain), 0.01f);
        waAudioNodeConnect(oscillator, gain, 0, 0);
        waAudioNodeConnect(gain, destination, 0, 0);
        waAudioScheduledSourceNodeStart(oscillator, 0);
    }
    const WAAudioWorkletNodeOptions options = { .numberOfInputs = 0, .numberOfOutputs = 1, .channelCount = 2, .outputChannelCount = 2 };
    waAudioNodeConnect(waAudioWorkletNodeCreate(context, &options, process, &phase), destination, 0, 0);

    addEventListener(EVENT_KEYDOWN, on_key);
    requestAnimationFrame(frame);
    return 0;
}

int main(void) {
    return 0;
}
