static void request_device(void);
static void configure_display(void);
/* A first picture without shaders. Change the clear colour, then build and
   pack again: a console started with --watch plays the new cartridge. */
#include <math.h>
#include <web.h>
#include <webgpu/webgpu.h>

static WGPUAdapter adapter;
static WGPUDevice device;
static WGPUQueue queue;
static WGPUSurface surface;

static void got_adapter(WGPURequestAdapterStatus status, WGPUAdapter value,
                        WGPUStringView message, void *a, void *b) {
    (void)status; (void)message; (void)a; (void)b;
    adapter = value;

    if (!adapter) { webReady(1); return; }
    request_device();
}

static void got_device(WGPURequestDeviceStatus status, WGPUDevice value,
                       WGPUStringView message, void *a, void *b) {
    (void)status; (void)message; (void)a; (void)b;
    device = value;

    if (!device) { webReady(1); return; }
    configure_display();
}

static void frame(double ms) {
    WGPUSurfaceTexture target = WGPU_SURFACE_TEXTURE_INIT;
    wgpuSurfaceGetCurrentTexture(surface, &target);
    WGPUTextureView view = wgpuTextureCreateView(target.texture, NULL);
    WGPUCommandEncoder encoder = wgpuDeviceCreateCommandEncoder(device, NULL);
    WGPURenderPassColorAttachment colour = WGPU_RENDER_PASS_COLOR_ATTACHMENT_INIT;
    colour.view = view;
    colour.loadOp = WGPULoadOp_Clear;
    colour.storeOp = WGPUStoreOp_Store;
    colour.clearValue = (WGPUColor){ 0.04, 0.5 + 0.3 * cos(ms * 0.002), 0.85, 1.0 };

    WGPURenderPassDescriptor desc = WGPU_RENDER_PASS_DESCRIPTOR_INIT;
    desc.colorAttachments = &colour;
    desc.colorAttachmentCount = 1;
    WGPURenderPassEncoder pass = wgpuCommandEncoderBeginRenderPass(encoder, &desc);
    /* Add your drawing commands here. See sdk/examples/spin for a triangle. */
    wgpuRenderPassEncoderEnd(pass);
    wgpuRenderPassEncoderRelease(pass);
    WGPUCommandBuffer commands = wgpuCommandEncoderFinish(encoder, NULL);
    wgpuQueueSubmit(queue, 1, &commands);
    wgpuSurfacePresent(surface);
    wgpuCommandBufferRelease(commands);
    wgpuCommandEncoderRelease(encoder);
    wgpuTextureViewRelease(view);
    wgpuTextureRelease(target.texture);
    requestAnimationFrame(frame);
}

static WGPUInstance instance;
void webStartup(void) {
    instance = wgpuCreateInstance(NULL);
    WGPURequestAdapterCallbackInfo a = WGPU_REQUEST_ADAPTER_CALLBACK_INFO_INIT;
    a.mode = WGPUCallbackMode_AllowSpontaneous;
    a.callback = got_adapter;
    wgpuInstanceRequestAdapter(instance, NULL, a);
}
static void request_device(void) {
    WGPURequestDeviceCallbackInfo d = WGPU_REQUEST_DEVICE_CALLBACK_INFO_INIT;
    d.mode = WGPUCallbackMode_AllowSpontaneous;
    d.callback = got_device;
    wgpuAdapterRequestDevice(adapter, NULL, d);
}
static void configure_display(void) {
    queue = wgpuDeviceGetQueue(device);
    WGPUSurfaceDescriptor desc = WGPU_SURFACE_DESCRIPTOR_INIT;
    surface = wgpuInstanceCreateSurface(instance, &desc);
    WGPUSurfaceConfiguration config = WGPU_SURFACE_CONFIGURATION_INIT;
    config.device = device;
    config.format = WGPUTextureFormat_RGBA8Unorm;
    config.width = windowInnerWidth();
    config.height = windowInnerHeight();
    wgpuSurfaceConfigure(surface, &config);
    requestAnimationFrame(frame);
    webReady(0);
}

int main(void) {
    return 0;
}
