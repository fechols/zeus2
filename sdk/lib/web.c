/* web.h on the console's few calls: what JavaScript's event loop would do
 * is done here, in the game's own memory. */
#include <stdlib.h>
#include <string.h>
#include <web.h>
#include "promise.h"

#define WEB(name) __attribute__((import_module("web"), import_name(#name)))
WEB(now) double web_now(void);
WEB(log) void web_log(const char *text, size_t length);
WEB(close) _Noreturn void web_close(void);
WEB(hidden) int web_hidden(void);
__attribute__((import_module("zeus"), import_name("attract"))) int zeus_attract(void);
bool zeusIsAttractMode(void) { return zeus_attract(); }
__attribute__((import_module("zeus"), import_name("loading"))) void zeus_loading(int permille);
__attribute__((import_module("zeus"), import_name("gpu_memory"))) int zeus_gpu_memory(ZeusGpuMemory *);
bool zeusGpuMemory(ZeusGpuMemory *out) { return out && zeus_gpu_memory(out); }
void zeusLoadingProgress(float fraction) {
    /* What is no fraction (negative, not a number) is none. */
    zeus_loading(fraction >= 1 ? 1000 : fraction > 0 ? (int)(fraction * 1000) : 0);
}
WEB(inner) int web_inner(int height);
WEB(language) size_t web_language(char *to, size_t room);
#define WEB2(name) __attribute__((import_module("web.v2"), import_name(#name)))
WEB(input_tick) int web_input_tick(InputTick *tick, int wait);
WEB(gamepads) size_t web_gamepads(Gamepad *to, size_t room);
WEB(event) int web_event(Event *to);
WEB2(effect) uint32_t web_effect(int32_t pad, uint32_t ms, double strong, double weak, double left, double right);
WEB2(pointer_lock) uint32_t web_pointer_lock(int on);
WEB(keyboard) void web_keyboard(int on);
WEB(sensor) void web_sensor(uint32_t type, int on);
WEB(sensor_read) int web_sensor_read(uint32_t type, SensorReading *to);

double performanceNow(void) { return web_now(); }
void windowClose(void) { if (!__web_defer_close()) web_close(); }
bool documentHidden(void) { return web_hidden(); }
int32_t windowInnerWidth(void) { return web_inner(0); }
int32_t windowInnerHeight(void) { return web_inner(1); }
__attribute__((import_module("zeus"), import_name("scaling"))) int zeus_scaling(int mode);
bool zeusSetScaling(ZeusScaling mode) { return zeus_scaling(mode) != 0; }
void consoleLog(const char *text) { web_log(text, strlen(text)); }
size_t navigatorLanguage(char *to, size_t room) {
    size_t n = web_language(to, room ? room - 1 : 0);
    if (room) to[n < room ? n : room - 1] = 0;
    return n;
}

extern uint32_t __web_stream(unsigned, unsigned);
WebPromise fetchArrayBuffer(const char *url) {
    return __web_submit(10, 0, url, 0, 0);
}
WebPromise fetchByteLength(const char *url) {
    return __web_submit(11, 0, url, 0, 0);
}
WebPromise fetchRange(const char *url, uint64_t offset, size_t room) {
    return __web_submit(12, 0, url, offset, room);
}
WebPromise queryLocalFonts(void) {
    return __web_submit(13, 0, NULL, 0, 0);
}
WebPromise fontDataBlob(size_t index) {
    return __web_submit(14, index, NULL, 0, 0);
}
WebPromise keyboardLayoutMapGet(uint32_t code) {
    return __web_submit(15, code, NULL, 0, 0);
}
WebPromise getFile(const char *path) {
    return __web_submit(20, 0, path, 0, 0);
}
WebPromise createWritable(const char *path, WebBuffer b) {
    return __web_submit(21, b, path, 0, 0);
}
WebPromise removeEntry(const char *path, bool recursive) {
    return __web_submit(22, 0, path, 0, recursive);
}
WebPromise getDirectoryHandle(const char *path) {
    return __web_submit(23, 0, path, 0, 0);
}
WebPromise directoryKeys(const char *path) {
    return __web_submit(24, 0, path, 0, 0);
}
WebPromise storageEstimate(void) {
    return __web_submit(25, 0, NULL, 0, 0);
}
StorageEstimate webPromiseGetEstimate(WebPromise p) {
    return (StorageEstimate){webPromiseGetNumber(p), 64ull << 20};
}
CompressionStream compressionStream(CompressionFormat f) {
    return __web_stream(30, f);
}
DecompressionStream decompressionStream(CompressionFormat f) {
    return __web_stream(31, f);
}
WebPromise streamWrite(uint32_t s, WebBuffer b) {
    return __web_submit(32, b, NULL, 0, s);
}
WebPromise streamClose(uint32_t s) {
    return __web_submit(33, 0, NULL, 0, s);
}
WebPromise streamRead(uint32_t s, size_t n) {
    return __web_submit(34, 0, NULL, n, s);
}
WebPromise streamCancel(uint32_t s) {
    return __web_submit(35, 0, NULL, 0, s);
}
WebPromise compressArrayBuffer(CompressionFormat f, WebBuffer b) {
    return __web_submit(36, b, NULL, 0, f);
}
WebPromise decompressArrayBuffer(CompressionFormat f, WebBuffer b) {
    return __web_submit(37, b, NULL, 0, f);
}

bool readInputTick(InputTick *tick) {
    return web_input_tick(tick, 0);
}
bool waitInputTick(InputTick *tick) {
    return web_input_tick(tick, 1);
}
void navigatorGetGamepads(Gamepad pads[GAMEPADS]) {
    memset(pads, 0, GAMEPADS * sizeof *pads);
    web_gamepads(pads, GAMEPADS * sizeof *pads);
}
WebPromise gamepadReset(int32_t index) {
    if (index < 0 || index >= GAMEPADS) return __web_rejected(WEB_INVALID);
    uint64_t pad = index;
    return __web_prepare(PREP_RESET_GAMEPAD, &pad, 1, NULL);
}
WebPromise gamepadPlayEffect(int32_t index, GamepadHapticEffectType type, const GamepadEffectParameters *p) {
    if (!p || index < 0 || index >= GAMEPADS || type > GAMEPAD_EFFECT_TRIGGER_RUMBLE)
        return __web_rejected(WEB_INVALID);
    const bool triggers = type == GAMEPAD_EFFECT_TRIGGER_RUMBLE;
    /* What is no count of milliseconds (negative, not a number) is none. */
    const double ms = p->duration > 0 ? p->duration : 0;
    uint32_t id =
        web_effect(index, ms < 4294967295.0 ? (uint32_t)ms : UINT32_MAX, triggers ? 0 : p->strongMagnitude,
                   triggers ? 0 : p->weakMagnitude, triggers ? p->leftTrigger : 0, triggers ? p->rightTrigger : 0);
    return __web_ticket(id);
}
void sensorStart(SensorType type) {
    web_sensor(type, 1);
}
void sensorStop(SensorType type) {
    web_sensor(type, 0);
}
bool sensorRead(SensorType type, SensorReading *reading) {
    return web_sensor_read(type, reading);
}

static DOMRect keyboard;
void virtualKeyboardShow(void) {
    web_keyboard(1);
}
void virtualKeyboardHide(void) {
    web_keyboard(0);
}
DOMRect virtualKeyboardBoundingRect(void) { return keyboard; }
WebPromise requestPointerLock(void) { return __web_ticket(web_pointer_lock(1)); }
void exitPointerLock(void) { web_pointer_lock(0); }

enum { LISTENERS = 4, FRAMES = 16 };
static EventListener listeners[EVENT_TYPES][LISTENERS];
void addEventListener(EventType type, EventListener listener) {
    if (type >= EVENT_TYPES) return;
    for (int i = 0; i < LISTENERS; i++)
        if (!listeners[type][i] || listeners[type][i] == listener) {
            listeners[type][i] = listener;
            return;
        }
}
void removeEventListener(EventType type, EventListener listener) {
    if (type >= EVENT_TYPES) return;
    for (int i = 0; i < LISTENERS; i++)
        if (listeners[type][i] == listener) listeners[type][i] = NULL;
}

static struct { uint32_t id; FrameRequestCallback callback; } frames[FRAMES], now[FRAMES];
static uint32_t frame_ids;
uint32_t requestAnimationFrame(FrameRequestCallback callback) {
    for (int i = 0; i < FRAMES; i++)
        if (!frames[i].callback) {
            frames[i].callback = callback;
            return frames[i].id = ++frame_ids;
        }
    return 0;
}
void cancelAnimationFrame(uint32_t id) {
    /* One that waits, or one of this frame's that has not run yet. */
    for (int i = 0; i < FRAMES; i++) {
        if (frames[i].id == id) frames[i].callback = NULL;
        if (now[i].id == id) now[i].callback = NULL;
    }
}

/* Installed by webcodecs.c only when a decoder exists. Keeping the
 * dependency in that direction lets wasm-ld discard unused imports. */
void (*__wc_dispatch)(void);
void (*__wa_dispatch)(void);
extern int __web_gpu_active(void) __attribute__((weak));
extern int __web_tasks_active(void) __attribute__((weak));
extern int __web_tasks_runnable(void) __attribute__((weak));
extern void webStartup(void) __attribute__((weak));
static int starting;
static bool leaving;
static bool animationPoll(WebPromise p) {
    return p->refs == 1 && !p->callback;
}
WebPromise webNextAnimationFrame(void) {
    if (starting || leaving) return __web_rejected(WEB_ABORTED);
    WebPromise p = __web_new(animationPoll);
    if (p) p->passive = true;
    return p;
}
double webPromiseGetTimestamp(WebPromise p) {
    double ms = 0;
    if (p && p->poll == animationPoll && p->state == WEB_FULFILLED)
        memcpy(&ms, &p->value, sizeof ms);
    return ms;
}
void webReady(int status) {
    starting = status ? -1 : 0;
}
__attribute__((export_name("__web_start"))) int __web_start(void) {
    if (webStartup) {
        starting = 1;
        webStartup();
    }
    return starting;
}
__attribute__((export_name("__web_pump"))) int __web_pump(void) {
    webProcessEvents();
    return starting;
}
__attribute__((export_name("__web_pending"))) int __web_pending(void) {
    for (WebPromise p = __web_first; p; p = p->next)
        if (!p->passive || p->ready)
            return 1;
    return (__web_tasks_runnable && __web_tasks_runnable()) || (__web_gpu_active && __web_gpu_active());
}

/* A Turbo main with no listeners or animation callbacks can retire. */
__attribute__((export_name("__web_active"))) int __web_active(void) {
    if (__web_first || __wc_dispatch || __wa_dispatch || (__web_tasks_active && __web_tasks_active()) || __web_pending())
        return 1;
    for (int i = 0; i < FRAMES; i++)
        if (frames[i].callback)
            return 1;
    for (int i = 0; i < EVENT_TYPES; i++)
        for (int j = 0; j < LISTENERS; j++)
            if (listeners[i][j])
                return 1;
    return 0;
}

/* One turn of the event loop: the console calls this for each frame. */
__attribute__((export_name("__web_frame"))) void __web_frame(double milliseconds) {
    Event event;
    while (web_event(&event)) {
        if (event.type == EVENT_PAGEHIDE) leaving = true;
        if (event.type == EVENT_GEOMETRYCHANGE)
            keyboard = (DOMRect){ event.geometry.x, event.geometry.y, event.geometry.width, event.geometry.height };
        if (event.type < EVENT_TYPES)
            for (int i = 0; i < LISTENERS; i++)
                if (listeners[event.type][i]) listeners[event.type][i](&event);
    }
    /* Snapshot before running tasks so a resumed task can ask for the next turn. */
    if (leaving || !documentHidden()) {
        uint64_t bits;
        memcpy(&bits, &milliseconds, sizeof bits);
        for (WebPromise p = __web_first; p; p = p->next)
            if (!p->ready && p->poll == animationPoll)
                __web_resolve(p, leaving ? WEB_ABORTED : WEB_OK, bits, NULL);
    }
    /* Pause and pagehide dispatch their events without advancing the game. */
    webProcessEvents();
    if (documentHidden()) return;
    /* A callback asks for the frame after this one, not this one again. */
    for (int i = 0; i < FRAMES; i++) {
        now[i] = frames[i];
        frames[i].callback = NULL;
        frames[i].id = 0;
    }
    for (int i = 0; i < FRAMES; i++) {
        const FrameRequestCallback callback = now[i].callback;
        now[i].callback = NULL;
        now[i].id = 0;
        if (callback) callback(milliseconds);
    }
}
