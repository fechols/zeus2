/* Ionwake: the SVG Vector Graphics Co-Processor in three scenes.
 * Space or the bottom face button changes scene, C or the right one the
 * phosphor, G or the left one the glow, and Tab or the top one how the
 * laboratory sends its triangles: a cached drawing (0), immediate
 * polygons (1) or a new SVG document every frame (2). Up and Down double
 * and halve the laboratory's triangles.
 *
 * An optional config.txt in the cartridge starts elsewhere: "flight", or
 * "lab <method> <triangles>". The drawings are art/NAME.svg compiled with
 * `zeus-cart vector`. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <web.h>
#include <webgpu_ext.h>
#include <zeus_vector.h>

static WGPUAdapter adapter;
static WGPUDevice device;
static WGPUSurface surface;
static WGPUQueue queue;
static WGPUInstance instance;

#include "../load.h"

#define TAU 6.28318530718f
enum { ARCADE, FLIGHT, LAB };
enum { CACHED, IMMEDIATE, LIVE };
static ZeusVector dart, sky, cloud, ridge, lake, pine, airship, scope, shape, page;
static uint32_t rotor;
static char document[1024 * 1024];
static unsigned count = 128, scene = ARCADE, method = CACHED, phosphor, glow = 1;

static void check(bool ok) {
    if (!ok) {
        fprintf(stderr, "Ionwake: %s\n", zeusVectorError());
        exit(1);
    }
}

static void draw(ZeusVector scene, float x, float y, float scale, float angle, uint32_t color) {
    float s = sinf(angle) * scale, c = cosf(angle) * scale;
    ZeusVectorTransform t = {c, s, -s, c, x, y};
    zeusVectorDrawTransform(scene, &t, color);
}

/* A live oscilloscope. The cartridge creates new XML on every frame. */
static void trace(unsigned frame) {
    char text[1024];
    int n = snprintf(text, sizeof text,
                     "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"190\" height=\"48\">"
                     "<path fill=\"none\" stroke=\"#93ffe9\" stroke-width=\"2\" d=\"M");
    for (int i = 0; i < 46; ++i) {
        float a = frame * .104f - i * .42f;
        int y = 24 + (int)(sinf(a) * (10 + 7 * cosf(.42f * a)) + 3 * sinf(3 * a));
        n += snprintf(text + n, sizeof text - n, "%d %d ", 4 * i + 4, y);
    }
    n += snprintf(text + n, sizeof text - n, "\"/><circle cx=\"%d\" cy=\"24\" r=\"3\" fill=\"#ffd788\"/></svg>",
                  4 * (frame % 46) + 4);
    if (scope)
        check(zeusVectorReplaceSVG(scope, text, n));
    else
        check((scope = zeusVectorFromSVG(text, n)) != 0);
    zeusVectorDraw(scope, 42, 628, 0, 1);
    for (int i = 0; i <= 8; ++i)
        zeusVectorLine(46 + 22 * i, 681, 46 + 22 * i, 686 - (i % 4 ? 2 : 0), 1, 0x93ffe9c0);
}

static void arcade(float t) {
    const uint32_t ink[] = {0x27ddfcff, 0x40ffd3ff, 0xff8662ff, 0xff4388ff};
    /* Concentric telemetry reticle and a rotating formation. */
    for (int k = 0; k < 3; ++k)
        zeusVectorCircle(640, 360, 71 + 20 * k, 1.3f, 0x457dc9b0);
    for (int i = 0; i < 96; ++i) {
        float a = TAU * i / 96 + t * .02f, r = (i % 8) ? 119 : 115;
        zeusVectorLine(640 + r * cosf(a), 360 + r * sinf(a), 640 + 124 * cosf(a), 360 + 124 * sinf(a), 1.7f, 0x5fc2fff0);
    }
    for (int i = 0; i < 128; ++i) {
        int ring = i / 32;
        float a = i * TAU / 32 + t * (ring % 2 ? -.19f : .24f) + ring * .64f;
        float r = 176 + ring * 45 + 13 * sinf(3 * a + t + ring);
        float s = .68f + .06f * ring, angle = a + (ring % 2 ? -1.57f : 1.57f);
        float x = 640 + 1.75f * r * cosf(a), y = 360 + r * sinf(a);
        draw(dart, x - s * 16 * (cosf(angle) - sinf(angle)), y - s * 16 * (sinf(angle) + cosf(angle)), s, angle, ink[ring]);
    }
    for (int i = 0; i < 256; ++i) {
        float a = i * 2.399963f + .13f * t;
        float r = 32 + fmodf(137 * i + t * (99 + 7 * (i % 9)), 306);
        float dx = 1.8f * cosf(a), dy = sinf(a);
        float length = 3 + 8 * r / 338;
        zeusVectorLine(640 + r * dx, 360 + r * dy, 640 + (r + length) * dx, 360 + (r + length) * dy, 1.9f, ink[i % 4]);
    }
    float a = -t * .68f;
    draw(dart, 640 - 45 * (cosf(a) - sinf(a)), 360 - 45 * (sinf(a) + cosf(a)), 2.8125f, a, 0xffe097ff);
}

static void flight(float t) {
    zeusVectorDraw(sky, 0, 0, 0, 1);
    for (int i = 0; i < 8; ++i)
        draw(cloud, fmodf(181 * i + 40 + 7 * t, 1720) - 340, 89 + ((97 * i) % 240), .5f + .15f * (i % 5), 0, 0xfff4dd99);
    for (int i = 0; i < 3; ++i)
        draw(ridge, i * 800 - fmodf(t * 9, 800), 191, 1, 0, 0xffd7d9ff);
    for (int i = 0; i < 4; ++i)
        draw(ridge, i * 640 - fmodf(t * 19 + 217, 640), 273, .8f, 0, 0x99c4eaff);
    zeusVectorDraw(lake, 0, 444, 0, 1);
    for (int i = 0; i < 60; ++i) {
        float x = 330 + (i * 233) % 761 + 12 * sinf(t * 1.4f + i), y = 469 + (i * 43) % 200;
        zeusVectorLine(x, y, x + 10 + 8 * cosf(t + i), y, 1.5f, 0xffc3949f);
    }
    for (int i = 0; i < 12; ++i) {
        float x = 880 + fmodf(i * 73 + t * 13, 490) - 80, y = 175 + ((i * 31) % 70);
        float d = 5 * sinf(t * 3 + i);
        zeusVectorBezier(x - 8, y + d, x - 3, y - 3, x - 1, y, x, y + 2, 1.6f, 0x492b46ff);
        zeusVectorBezier(x, y + 2, x + 2, y, x + 3, y - 3, x + 8, y + d, 1.6f, 0x492b46ff);
    }
    float a = t * 8, c = cosf(a), s = sinf(a);
    ZeusVectorTransform spin = {c, s, -s, c, 120 - 120 * c + 199 * s, 199 - 120 * s - 199 * c};
    zeusVectorPart(airship, rotor, &spin, 0xffffffff);
    zeusVectorDraw(airship, 228 + 94 * sinf(t * .46f), 154 + 34 * sinf(t * .9f), .035f * sinf(t), 1.09f);
    /* 96 pine trees with six painted paths each, in two parallax bands. */
    for (int i = 0; i < 66; ++i) {
        float x = i * 22 - fmodf(t * 38, 22) - 46;
        float h = 99 + 35 * cosf(x * .004f + t * .16f) + 12 * cosf(x * .08f + 3.04f * t);
        draw(pine, x, 738 - h, h / 180, 0, 0x99bdcfff);
    }
    for (int i = 0; i < 30; ++i) {
        float x = i * 50 - fmodf(t * 98, 50) - 100;
        float h = 228 - 136 * sinf((x + 58) * .0024f) + 22 * cosf((x + 98 * t) * .047f);
        draw(pine, x, 761 - h, h / 180, 0, 0x4a6078ff);
    }
}

/* Same moving triangles, same coordinates, three ways to send them. */
static void lab(unsigned method, unsigned frame) {
    int n = 0;
    if (method == LIVE)
        n = snprintf(document, sizeof document,
                     "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1280\" height=\"720\" fill=\"#52fbcb\">");
    for (unsigned i = 0; i < count; ++i) {
        int x = 12 + (i * 137 + frame * 3) % 1250, y = 12 + (i * 53 + frame) % 696;
        if (method == CACHED)
            zeusVectorDraw(shape, x, y, 0, 1);
        if (method == IMMEDIATE) {
            ZeusVectorPoint pts[] = {{x, y}, {x + 12, y + 6}, {x, y + 12}};
            zeusVectorPolygon(pts, 3, 0x52fbcbff);
        }
        if (method == LIVE)
            n += snprintf(document + n, sizeof document - n, "<path d=\"M%d %dl12 6-12 6z\"/>", x, y);
    }
    if (method == LIVE) {
        n += snprintf(document + n, sizeof document - n, "</svg>");
        if (page)
            check(zeusVectorReplaceSVG(page, document, n));
        else
            check((page = zeusVectorFromSVG(document, n)) != 0);
        zeusVectorDraw(page, 0, 0, 0, 1);
    }
}

static void on_error(WGPUDevice const *d, WGPUErrorType type, WGPUStringView message, void *u1, void *u2) {
    (void)d, (void)type, (void)u1, (void)u2;
    fprintf(stderr, "WebGPU: %.*s\n", (int)message.length, message.data);
    exit(1);
}
static void on_device(WGPURequestDeviceStatus status, WGPUDevice d, WGPUStringView message, void *u1, void *u2) {
    (void)status, (void)message, (void)u1, (void)u2;
    device = d;
    if (!device) { webReady(1); return; }
    ready_part();
}

static void next(unsigned what) {
    if (what == 0) scene = (scene + 1) % 3;
    if (what == 1) phosphor = (phosphor + 1) % 4;
    if (what == 2) glow ^= 1;
    if (what == 3) method = (method + 1) % 3;
}
static void key(const Event *e) {
    const char *k = e->keyboard.key;
    if (e->keyboard.repeat) return;
    if (!strcmp(k, " ")) next(0);
    else if (!strcmp(k, "c")) next(1);
    else if (!strcmp(k, "g")) next(2);
    else if (!strcmp(k, "Tab")) next(3);
    else if (!strcmp(k, "ArrowUp") && count < 8192) count *= 2;
    else if (!strcmp(k, "ArrowDown") && count > 1) count /= 2;
}

static void frame(double ms) {
    (void)ms;
    static unsigned n, held;
    static double build, xml;
    Gamepad pads[GAMEPADS];
    navigatorGetGamepads(pads);
    unsigned down = 0;
    for (unsigned b = 0; b < 4; ++b)
        if (pads[0].connected && pads[0].buttons[b].pressed) down |= 1u << b;
    for (unsigned b = 0; b < 4; ++b)
        if (down & ~held & 1u << b) next(b);
    held = down;

    ZeusVectorStyle style = ZEUS_VECTOR_STYLE_INIT;
    if (scene == ARCADE) {
        style.flags = ZEUS_VECTOR_ADDITIVE | (phosphor << 4);
        style.intensity = 1.3f;
        style.persistence = glow ? .78f : 0;
        style.bloom = glow ? 1.25f : 0;
        style.jitter = .15f;
        style.falloff = .48f;
    }
    style.seed = n;
    check(zeusVectorBeginBatch(&style, 0x030922ff));
    double start = performanceNow();
    if (scene == ARCADE) arcade(n / 60.f);
    if (scene == FLIGHT) flight(n / 60.f);
    if (scene == LAB) lab(method, n);
    double mid = performanceNow();
    if (scene != LAB) trace(n);
    build += mid - start;
    xml += performanceNow() - mid;

    /* The batch goes into the game's own encoder: passes of the game's
     * may come before and after it. */
    WGPUSurfaceTexture target = WGPU_SURFACE_TEXTURE_INIT;
    wgpuSurfaceGetCurrentTexture(surface, &target);
    WGPUCommandEncoder encoder = wgpuDeviceCreateCommandEncoder(device, NULL);
    check(zeusVectorEncode(encoder, target.texture));
    WGPUCommandBuffer commands = wgpuCommandEncoderFinish(encoder, NULL);
    wgpuQueueSubmit(queue, 1, &commands);
    wgpuCommandBufferRelease(commands);
    wgpuCommandEncoderRelease(encoder);
    wgpuSurfacePresent(surface);
    wgpuTextureRelease(target.texture);

    if (++n % 180 == 0) {
        printf("Ionwake frame=%u scene=%u method=%u count=%u scene_us=%.0f svg_us=%.0f\n", n, scene, method, count,
               build / 180 * 1000, xml / 180 * 1000);
        fflush(stdout);
        build = xml = 0;
    }
    requestAnimationFrame(frame);
}

static ZeusVector drawing(const char *url) {
    size_t size;
    void *file = take_asset(url, &size);
    if (!file) {
        fprintf(stderr, "%s: not in the cartridge\n", url);
        exit(1);
    }
    ZeusVector v = zeusVectorFromFile(file, size);
    free(file);
    check(v != 0);
    return v;
}

static int finish_setup(void) { return 0; }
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
    config.width = windowInnerWidth();
    config.height = windowInnerHeight();
    wgpuSurfaceConfigure(surface, &config);
    /* The device's pipelines, made before the first frame needs them. */
    check(zeusVectorPrepare(config.format));

    dart = drawing("dart.zvg");
    sky = drawing("sky.zvg");
    lake = drawing("lake.zvg");
    pine = drawing("pine.zvg");
    ridge = drawing("ridge.zvg");
    cloud = drawing("cloud.zvg");
    airship = drawing("airship.zvg");
    check((rotor = zeusVectorFindPart(airship, "rotor")) != 0);
    static const char triangle[] = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"12\" height=\"12\"><path "
                                   "fill=\"#52fbcb\" d=\"M0 0l12 6-12 6z\"/></svg>";
    check((shape = zeusVectorFromSVG(triangle, sizeof triangle - 1)) != 0);
    /* SVG that is not one is refused, and the drawing stays as it was. */
    check(!zeusVectorReplaceSVG(shape, "<bad>", 5));

    size_t size;
    char *config_text = take_asset("config.txt", &size);
    if (config_text) {
        char word[16] = "";
        unsigned m = 0, c = count;
        char text[64] = "";
        memcpy(text, config_text, size < sizeof text - 1 ? size : sizeof text - 1);
        sscanf(text, "%15s %u %u", word, &m, &c);
        if (!strcmp(word, "flight")) scene = FLIGHT;
        if (!strcmp(word, "lab")) {
            scene = LAB;
            method = m % 3;
            if (c >= 1 && c <= 8192) count = c;
        }
        free(config_text);
    }
    printf("Ionwake OK scene=%u method=%u count=%u\n", scene, method, count);
    fflush(stdout);
    addEventListener(EVENT_KEYDOWN, key);
    requestAnimationFrame(frame);
    webReady(0);
    return 0;
}

static void on_adapter(WGPURequestAdapterStatus status, WGPUAdapter a, WGPUStringView message, void *u1, void *u2) {
    (void)status, (void)message, (void)u1, (void)u2;
    adapter = a;
    if (!adapter) { webReady(1); return; }
    WGPUDeviceDescriptor device_desc = WGPU_DEVICE_DESCRIPTOR_INIT;
    device_desc.uncapturedErrorCallbackInfo.callback = on_error;
    WGPURequestDeviceCallbackInfo device_info = WGPU_REQUEST_DEVICE_CALLBACK_INFO_INIT;
    device_info.mode = WGPUCallbackMode_AllowSpontaneous;
    device_info.callback = on_device;
    wgpuAdapterRequestDevice(adapter, &device_desc, device_info);
}

void webStartup(void) {
    outstanding = 1; /* the device */
    preload("dart.zvg");
    preload("sky.zvg");
    preload("lake.zvg");
    preload("pine.zvg");
    preload("ridge.zvg");
    preload("cloud.zvg");
    preload("airship.zvg");
    preload("config.txt");
    instance = wgpuCreateInstance(NULL);
    WGPURequestAdapterCallbackInfo adapter_info = WGPU_REQUEST_ADAPTER_CALLBACK_INFO_INIT;
    adapter_info.mode = WGPUCallbackMode_AllowSpontaneous;
    adapter_info.callback = on_adapter;
    wgpuInstanceRequestAdapter(instance, NULL, adapter_info);
}

int main(void) { return 0; }
