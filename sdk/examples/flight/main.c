static void request_device(void);
static void configure_display(void);
/* A 120 Hz attitude indicator. Fly with the left stick or arrow keys.
 * With two or more ranks the instrument can draw at any rate while the
 * flight model keeps running. With one, drain the same history every frame. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <turbo.h>
#include <web.h>
#include <webgpu/webgpu.h>

typedef struct { double roll, pitch, p, q; } Attitude;
static Attitude state;
static InputTick tick;
static void integrate(void) {
    static bool left, right, up, down;
    for (unsigned i = 0; i < tick.eventCount; ++i) {
        const Event *e = &tick.events[i];
        bool held = e->type == EVENT_KEYDOWN;
        if (!held && e->type != EVENT_KEYUP) continue;
        switch (e->keyboard.code) {
        case ArrowLeft:  left = held; break;
        case ArrowRight: right = held; break;
        case ArrowUp:    up = held; break;
        case ArrowDown:  down = held; break;
        default: break;
        }
    }
    const Gamepad *pad = &tick.gamepads[0];
    double x = pad->axes[0] + right - left + pad->buttons[15].pressed - pad->buttons[14].pressed;
    double y = pad->axes[1] + down - up + pad->buttons[13].pressed - pad->buttons[12].pressed;
    /* A banking autopilot until Play hands the very same plane to the pilot. */
    if (zeusIsAttractMode()) {
        double t = tick.timestamp * 0.001;
        x = 0.84*sin(t*1.4);
        y = 0.42*cos(t*1.1);
    }
    /* Damped, self-levelling controls. Rates in radians per second. */
    const double dt = 1.0 / INPUT_HZ;
    state.p += (9*x - 5*state.p - 8*state.roll) * dt;
    state.q += (4*y - 5*state.q - 8*state.pitch) * dt;
    state.roll += state.p * dt;
    state.pitch += state.q * dt;
}

enum { W = 320, H = 180, PORT = 7 };
static uint32_t pixels[H][W];
static WGPUAdapter adapter;
static WGPUDevice device;
static WGPUSurface surface;
static WGPUQueue queue;
static void on_adapter(WGPURequestAdapterStatus status, WGPUAdapter a, WGPUStringView msg, void *u, void *v) {
    if (status == WGPURequestAdapterStatus_Success) adapter = a;

    if (!adapter) { webReady(1); return; }
    request_device();
}
static void on_device(WGPURequestDeviceStatus status, WGPUDevice d, WGPUStringView msg, void *u, void *v) {
    if (status == WGPURequestDeviceStatus_Success) device = d;

    if (!device) { webReady(1); return; }
    configure_display();
}

static void draw(double ms) {
    (void)ms;
    if (turboCount() == 1) {
        while (readInputTick(&tick)) integrate();
    } else {
        /* Only the latest complete attitude is needed to draw the dial. */
        while (turboTryRecv(0, PORT, &state, sizeof state, NULL) == TURBO_OK) {}
    }
    float s = sin(state.roll), c = cos(state.roll), pitch = 100*state.pitch;
    for (int j = 0; j < H; ++j) for (int i = 0; i < W; ++i) {
        int x = i - W/2, y = j - H/2;
        int r = x*x + y*y;
        uint32_t colour = r < 79*79 ? 0xff625241 : 0xff241a12;
        if (r <= 76*76) {
            float u = c*x - s*y, v = s*x + c*y + pitch;
            colour = v < 0 ? 0xffbd7523 : 0xff245c94;
            if (fabsf(v) < 1 || (fabsf(u) < 16 && fabsf(v - 16 * roundf(v/16)) < 1))
                colour = 0xfff8fafa;
        }
        if ((abs(y) < 2 && abs(x) >= 9 && abs(x) <= 46) || (abs(x) == 9 && y >= 0 && y < 9)
            || r < 9 || (y < -77 && y > -87 && abs(x) <= -y-78)) colour = 0xff15caff;
        pixels[j][i] = colour;
    }
    /* Bank marks every 15 degrees. */
    for (int mark = -5; mark <= 5; ++mark) {
        double angle = mark * (3.14159265 / 12) - state.roll;
        float dx = sin(angle), dy = -cos(angle);
        for (int r = mark % 2 ? 70 : 66; r < 75; ++r) {
            int x = W/2 + r*dx, y = H/2 + r*dy;
            pixels[y][x] = pixels[y][x+1] = 0xfff8fafa;
        }
    }
    WGPUSurfaceTexture target = WGPU_SURFACE_TEXTURE_INIT;
    wgpuSurfaceGetCurrentTexture(surface, &target);
    WGPUTexelCopyTextureInfo to = WGPU_TEXEL_COPY_TEXTURE_INFO_INIT;
    to.texture = target.texture;
    WGPUTexelCopyBufferLayout layout = WGPU_TEXEL_COPY_BUFFER_LAYOUT_INIT;
    layout.bytesPerRow = W * 4;
    layout.rowsPerImage = H;
    WGPUExtent3D extent = { W, H, 1 };
    wgpuQueueWriteTexture(queue, &to, pixels, sizeof pixels, &layout, &extent);
    wgpuQueueSubmit(queue, 0, NULL);
    wgpuSurfacePresent(surface);
    wgpuTextureRelease(target.texture);
    requestAnimationFrame(draw);
}

static WGPUInstance instance;
void webStartup(void) {
    if (turboRank() != (turboCount()>1 ? 1u : 0u)) { webReady(0); return; }
    instance = wgpuCreateInstance(NULL);
    WGPURequestAdapterCallbackInfo ai = WGPU_REQUEST_ADAPTER_CALLBACK_INFO_INIT;
    ai.mode = WGPUCallbackMode_AllowSpontaneous;
    ai.callback = on_adapter;
    wgpuInstanceRequestAdapter(instance, NULL, ai);
}
static void request_device(void) {
    WGPURequestDeviceCallbackInfo di = WGPU_REQUEST_DEVICE_CALLBACK_INFO_INIT;
    di.mode = WGPUCallbackMode_AllowSpontaneous;
    di.callback = on_device;
    wgpuAdapterRequestDevice(adapter, NULL, di);
}
static void configure_display(void) {
    queue = wgpuDeviceGetQueue(device);
    WGPUSurfaceDescriptor desc = WGPU_SURFACE_DESCRIPTOR_INIT;
    surface = wgpuInstanceCreateSurface(instance, &desc);
    WGPUSurfaceConfiguration cfg = WGPU_SURFACE_CONFIGURATION_INIT;
    cfg.device = device;
    cfg.format = WGPUTextureFormat_RGBA8Unorm;
    cfg.usage = WGPUTextureUsage_CopyDst;
    cfg.width = W;
    cfg.height = H;
    wgpuSurfaceConfigure(surface, &cfg);
    requestAnimationFrame(draw);
    webReady(0);
}

int main(void) {
    unsigned rank = turboRank(), n = turboCount();
    if (rank > 1) return 0;
    if (rank == 0 && n > 1) {
        if (turboSetFrameRank(1)) return 1;
        while (waitInputTick(&tick)) {
            integrate();
            /* Never delay a control update waiting for the display. */
            int rc = turboTrySend(1, PORT, &state, sizeof state);
            if (rc == TURBO_CLOSED) break;
            if (rc && rc != TURBO_AGAIN) return 2;
        }
        return 0;
    }
    printf("Flight: rendering on rank %u of %u, controls at %d Hz\n", rank, n, INPUT_HZ);
    return 0;
}
