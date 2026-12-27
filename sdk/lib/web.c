/* web.h on the console's few calls: what JavaScript's event loop would do
 * is done here, in the game's own memory. */
#include <stdlib.h>
#include <string.h>
#include <web.h>

#define WEB(name) __attribute__((import_module("web"), import_name(#name)))
WEB(now) double web_now(void);
WEB(log) void web_log(const char *text, size_t length);
WEB(close) _Noreturn void web_close(void);
WEB(hidden) int web_hidden(void);
WEB(inner) int web_inner(int height);
WEB(language) size_t web_language(char *to, size_t room);
WEB(asset) int64_t web_asset(const char *name, size_t length, uint64_t offset, void *to, size_t room);
WEB(fonts) size_t web_fonts(FontData *to, size_t room);
WEB(font) int64_t web_font(size_t index, uint64_t offset, void *to, size_t room);
WEB(estimate) void web_estimate(StorageEstimate *to);
WEB(key_label) size_t web_key_label(uint32_t code, char *to, size_t room);
/* 0 and 1: a new stream that compresses or decompresses `stream`, a format.
 * 2: write. 3: close. 4: read. 5: cancel. */
WEB(compression) int64_t web_compression(uint32_t op, uint32_t stream, const void *at, size_t size);
WEB(file_read) int64_t web_file_read(const char *path, size_t length, void *to, size_t room);
WEB(file_write) int web_file_write(const char *path, size_t length, const void *data, size_t size);
WEB(file_remove) int web_file_remove(const char *path, size_t length, int recursive);
WEB(file_mkdir) int web_file_mkdir(const char *path, size_t length);
WEB(file_list) int64_t web_file_list(const char *path, size_t length, char *to, size_t room);
WEB(input_tick) int web_input_tick(InputTick *tick, int wait);
WEB(gamepads) size_t web_gamepads(Gamepad *to, size_t room);
WEB(event) int web_event(Event *to);
WEB(effect) void web_effect(int32_t pad, uint32_t ms, double strong, double weak, double left, double right);
WEB(pointer_lock) void web_pointer_lock(int on);
WEB(keyboard) void web_keyboard(int on);
WEB(sensor) void web_sensor(uint32_t type, int on);
WEB(sensor_read) int web_sensor_read(uint32_t type, SensorReading *to);

double performanceNow(void) { return web_now(); }
void windowClose(void) { web_close(); }
bool documentHidden(void) { return web_hidden(); }
int32_t windowInnerWidth(void) { return web_inner(0); }
int32_t windowInnerHeight(void) { return web_inner(1); }
void consoleLog(const char *text) { web_log(text, strlen(text)); }
size_t navigatorLanguage(char *to, size_t room) {
    size_t n = web_language(to, room ? room - 1 : 0);
    if (room) to[n < room ? n : room - 1] = 0;
    return n;
}

void *fetchArrayBuffer(const char *url, size_t *byteLength) {
    const size_t name = strlen(url);
    const int64_t size = web_asset(url, name, 0, NULL, 0);
    void *data = size < 0 || (uint64_t)size > SIZE_MAX ? NULL : malloc(size ? (size_t)size : 1);
    if (data) web_asset(url, name, 0, data, (size_t)size);
    if (byteLength) *byteLength = data ? (size_t)size : 0;
    return data;
}

int64_t fetchByteLength(const char *url) { return web_asset(url, strlen(url), 0, NULL, 0); }
int64_t fetchRange(const char *url, uint64_t offset, void *to, size_t room) {
    const int64_t size = web_asset(url, strlen(url), offset, to, room);
    if (size < 0) return -1;
    const uint64_t left = offset < (uint64_t)size ? (uint64_t)size - offset : 0;
    return (int64_t)(left < room ? left : room);
}

CompressionStream compressionStream(CompressionFormat format) { return (uint32_t)web_compression(0, format, NULL, 0); }
DecompressionStream decompressionStream(CompressionFormat format) { return (uint32_t)web_compression(1, format, NULL, 0); }
size_t streamWrite(uint32_t stream, const void *chunk, size_t size) { return (size_t)web_compression(2, stream, chunk, size); }
void streamClose(uint32_t stream) { web_compression(3, stream, NULL, 0); }
int64_t streamRead(uint32_t stream, void *to, size_t room) { return web_compression(4, stream, to, room); }
void streamCancel(uint32_t stream) { web_compression(5, stream, NULL, 0); }
/* Write it all and read it all, a turn of each at a time. */
static void *through(uint32_t stream, const uint8_t *data, size_t size, size_t *byteLength) {
    uint8_t *to = NULL;
    size_t length = 0, room = 0, sent = 0;
    int64_t n = stream ? 0 : -1;
    for (bool closed = false; n >= 0 && !closed;) {
        if (sent < size) sent += streamWrite(stream, data + sent, size - sent);
        else streamClose(stream), closed = true;
        do {
            if (room - length < 65536) {
                const size_t larger = room ? room * 2 : size + 65536;
                uint8_t *more = realloc(to, larger);
                if (!more) {
                    n = -1;
                    break;
                }
                to = more, room = larger;
            }
            if ((n = streamRead(stream, to + length, room - length)) > 0) length += (size_t)n;
        } while (n > 0);
    }
    streamCancel(stream);
    if (n < 0) free(to), to = NULL, length = 0;
    if (byteLength) *byteLength = length;
    return to;
}
void *compressArrayBuffer(CompressionFormat format, const void *data, size_t size, size_t *byteLength) {
    return through(compressionStream(format), data, size, byteLength);
}
void *decompressArrayBuffer(CompressionFormat format, const void *data, size_t size, size_t *byteLength) {
    return through(decompressionStream(format), data, size, byteLength);
}

int64_t getFile(const char *path, void *to, size_t room) { return web_file_read(path, strlen(path), to, room); }
bool createWritable(const char *path, const void *data, size_t size) {
    return web_file_write(path, strlen(path), data, size);
}
bool removeEntry(const char *path, bool recursive) { return web_file_remove(path, strlen(path), recursive); }
bool getDirectoryHandle(const char *path) { return web_file_mkdir(path, strlen(path)); }
int64_t directoryKeys(const char *path, char *to, size_t room) { return web_file_list(path, strlen(path), to, room); }
StorageEstimate storageEstimate(void) {
    StorageEstimate e = { 0, 0 };
    web_estimate(&e);
    return e;
}

size_t queryLocalFonts(FontData *fonts, size_t room) { return web_fonts(fonts, room * sizeof *fonts) / sizeof *fonts; }
int64_t fontDataBlob(size_t index, uint64_t offset, void *to, size_t room) { return web_font(index, offset, to, room); }
size_t keyboardLayoutMapGet(uint32_t code, char *to, size_t room) {
    const size_t n = web_key_label(code, to, room ? room - 1 : 0);
    if (room) to[n < room ? n : room - 1] = 0;
    return n;
}

bool readInputTick(InputTick *tick) { return web_input_tick(tick, 0); }
bool waitInputTick(InputTick *tick) { return web_input_tick(tick, 1); }
void navigatorGetGamepads(Gamepad pads[GAMEPADS]) {
    memset(pads, 0, GAMEPADS * sizeof *pads);
    web_gamepads(pads, GAMEPADS * sizeof *pads);
}
void gamepadPlayEffect(int32_t index, GamepadHapticEffectType type, const GamepadEffectParameters *p) {
    const bool triggers = type == GAMEPAD_EFFECT_TRIGGER_RUMBLE;
    /* What is no count of milliseconds (negative, not a number) is none. */
    const double ms = p->duration > 0 ? p->duration : 0;
    web_effect(index, ms < 4294967295.0 ? (uint32_t)ms : UINT32_MAX, triggers ? 0 : p->strongMagnitude, triggers ? 0 : p->weakMagnitude,
               triggers ? p->leftTrigger : 0, triggers ? p->rightTrigger : 0);
}
void sensorStart(SensorType type) { web_sensor(type, 1); }
void sensorStop(SensorType type) { web_sensor(type, 0); }
bool sensorRead(SensorType type, SensorReading *reading) { return web_sensor_read(type, reading); }

static DOMRect keyboard;
void virtualKeyboardShow(void) { web_keyboard(1); }
void virtualKeyboardHide(void) { web_keyboard(0); }
DOMRect virtualKeyboardBoundingRect(void) { return keyboard; }
void requestPointerLock(void) { web_pointer_lock(1); }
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
/* Web Audio completions belong to the submitting thread of this rank. */
_Thread_local void (*__wa_dispatch)(void);

/* A Turbo main with no listeners or animation callbacks can retire. */
__attribute__((export_name("__web_active"))) int __web_active(void) {
    if (__wc_dispatch || __wa_dispatch) return 1;
    for (int i = 0; i < FRAMES; i++) if (frames[i].callback) return 1;
    for (int i = 0; i < EVENT_TYPES; i++)
        for (int j = 0; j < LISTENERS; j++) if (listeners[i][j]) return 1;
    return 0;
}

/* One turn of the event loop: the console calls this for each frame. */
__attribute__((export_name("__web_frame"))) void __web_frame(double milliseconds) {
    Event event;
    while (web_event(&event)) {
        if (event.type == EVENT_GEOMETRYCHANGE)
            keyboard = (DOMRect){ event.geometry.x, event.geometry.y, event.geometry.width, event.geometry.height };
        if (event.type < EVENT_TYPES)
            for (int i = 0; i < LISTENERS; i++)
                if (listeners[event.type][i]) listeners[event.type][i](&event);
    }
    /* Pause and pagehide dispatch their events without advancing the game. */
    if (documentHidden()) return;
    if (__wa_dispatch) __wa_dispatch();
    if (__wc_dispatch) __wc_dispatch();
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
