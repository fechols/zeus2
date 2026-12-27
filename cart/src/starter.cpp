#include <zeus.hpp>
#include <cmath>

using namespace zeus::gpu;
static Instance instance;
static Adapter adapter;
static Device device;
static Queue queue;
static Surface surface;

static zeus::Task load() {
    instance = Instance(wgpuCreateInstance(nullptr));
    auto a = co_await request_adapter(instance);
    if (!a) {
        webReady(1);
        co_return;
    }
    adapter = std::move(*a);
    auto d = co_await request_device(adapter);
    if (!d) {
        webReady(1);
        co_return;
    }
    device = std::move(*d);
    queue = Queue(wgpuDeviceGetQueue(device.get()));
    WGPUSurfaceDescriptor desc = WGPU_SURFACE_DESCRIPTOR_INIT;
    surface = Surface(wgpuInstanceCreateSurface(instance.get(), &desc));
    WGPUSurfaceConfiguration cfg = WGPU_SURFACE_CONFIGURATION_INIT;
    cfg.device = device.get();
    cfg.width = windowInnerWidth();
    cfg.height = windowInnerHeight();
    cfg.format = WGPUTextureFormat_RGBA8Unorm;
    auto configured = co_await configure_async(surface, cfg);
    webReady(configured ? 0 : 1);
}
extern "C" void webStartup() {
    load();
}

static void frame(double ms) {
    WGPUSurfaceTexture target = WGPU_SURFACE_TEXTURE_INIT;
    wgpuSurfaceGetCurrentTexture(surface.get(), &target);
    Texture texture(target.texture);
    if (!texture)
        return;
    TextureView view(wgpuTextureCreateView(texture.get(), nullptr));
    CommandEncoder encoder(wgpuDeviceCreateCommandEncoder(device.get(), nullptr));
    WGPURenderPassColorAttachment color = WGPU_RENDER_PASS_COLOR_ATTACHMENT_INIT;
    color.view = view.get();
    color.loadOp = WGPULoadOp_Clear;
    color.storeOp = WGPUStoreOp_Store;
    color.clearValue = {0.04, 0.5 + 0.3 * std::cos(ms * 0.002), 0.85, 1.0};
    WGPURenderPassDescriptor desc = WGPU_RENDER_PASS_DESCRIPTOR_INIT;
    desc.colorAttachmentCount = 1;
    desc.colorAttachments = &color;
    RenderPassEncoder pass(wgpuCommandEncoderBeginRenderPass(encoder.get(), &desc));
    wgpuRenderPassEncoderEnd(pass.get());
    CommandBuffer commands(wgpuCommandEncoderFinish(encoder.get(), nullptr));
    auto command = commands.get();
    wgpuQueueSubmit(queue.get(), 1, &command);
    wgpuSurfacePresent(surface.get());
}
static zeus::Task play() {
    while (auto ms = co_await zeus::next_animation_frame()) frame(*ms);
}
int main() {
    play();
    return 0;
}
