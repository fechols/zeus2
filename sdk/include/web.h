/* The web platform, for a WebAssembly game with no JavaScript.
 *
 * The web interfaces follow W3C and WHATWG naming. InputTick is a Zeus
 * extension for reading every sample between animation callbacks.
 * Asynchronous operations return WebPromise (WebGPU uses WGPUFuture). WebGPU is <webgpu/webgpu.h>, Web Audio is <webaudio.h>
 * and video decoding is <webcodecs.h>. */
#ifndef WEB_H
#define WEB_H
#include <webpromise.h>
#include <stddef.h>
#include <stdint.h>
#if !defined(__wasm32__) && !defined(__wasm64__)
#error "Zeus 2 requires wasm32 or wasm64"
#endif
#ifdef __cplusplus
extern "C" {
#endif

/* ---- HTML: the frame loop, the window, the console -------------------- */
/* `main` sets the game up, asks for its first frame and returns.
 * Up to 16 frame callbacks can wait at once: one more is not taken, and its
 * id is 0. Callbacks and listeners run on the game's first thread (per rank for Turbo). The lists
 * of them have no lock: ask for frames and add listeners from that thread. */
typedef void (*FrameRequestCallback)(double milliseconds);
uint32_t requestAnimationFrame(FrameRequestCallback callback);
WebPromise webNextAnimationFrame(void);
double webPromiseGetTimestamp(WebPromise);
void cancelAnimationFrame(uint32_t id);
double performanceNow(void);                     /* performance.now() */
void windowClose(void);                          /* window.close() */
/* Zeus extension. True during a shelf demo (including Spectate), false
 * from the first playable tick. Importing this call opts into discarding
 * provisional demo writes on takeover. */
bool zeusIsAttractMode(void);
/* Zeus extension. How far the game's own loading is, from 0 to 1, for the
 * bar under the console's mark until the first picture. It only goes
 * forward. Any rank may call it, as often as it likes. A game that never
 * calls it gets a bar that follows the time its loading took before. */
void zeusLoadingProgress(float fraction);

/* Snapshot in bytes. device is zero when the driver reports no heap size.
 * available accounts for the RAM limit on shared-memory adapters. */
typedef struct ZeusGpuMemory {
    uint64_t budget, used, available, device;
    bool shared;
    uint8_t reserved[7];
} ZeusGpuMemory;
bool zeusGpuMemory(ZeusGpuMemory *out);
bool documentHidden(void);                       /* document.hidden */
/* Suggested surface dimensions in game pixels. renderHeight overrides the
 * console preset. aspectRatio fixes the shape. With maxAspectRatio,
 * re-read these on EVENT_RESIZE.
 * Presenting at a different size is allowed. */
int32_t windowInnerWidth(void);
int32_t windowInnerHeight(void);
/* Select how Zeus displays subsequent pictures. The setting persists
 * until changed or the game exits. Invalid modes leave it unchanged. */
typedef enum ZeusScaling {
    ZEUS_SCALE_DEFAULT, ZEUS_SCALE_INTEGER, ZEUS_SCALE_POINT,
    ZEUS_SCALE_BILINEAR, ZEUS_SCALE_BICUBIC, ZEUS_SCALE_FSR1
} ZeusScaling;
bool zeusSetScaling(ZeusScaling mode);
size_t navigatorLanguage(char *to, size_t room); /* navigator.language */
void consoleLog(const char *text);               /* console.log() */

/* ---- Fetch: a file of the cartridge ------------------------------------ */
WebPromise fetchArrayBuffer(const char *url);
WebPromise fetchByteLength(const char *url);
WebPromise fetchRange(const char *url, uint64_t offset, size_t room);
/* A texture of the manifest (UASTC in KTX2) is one file for every GPU:
 * "name.ktx2?info" fetches this record, and "name.ktx2?level=0&layer=0" one
 * image of it as `format`'s blocks or pixels, ready for wgpuQueueWriteTexture. */
typedef struct TextureInfo {
    uint32_t format; /* a WGPUTextureFormat this console's GPU has */
    uint32_t width, height, mipLevelCount, layers, faces;
} TextureInfo;

/* ---- Compression Streams ----------------------------------------------- */
typedef enum CompressionFormat {
    COMPRESSION_FORMAT_DEFLATE,     /* "deflate": zlib */
    COMPRESSION_FORMAT_DEFLATE_RAW, /* "deflate-raw" */
    COMPRESSION_FORMAT_GZIP,        /* "gzip" */
    COMPRESSION_FORMAT_ZSTD /* "zstd" extension. Every frame has a content checksum.
                               Writes up to 1 MiB, accepts up to 8 MiB per frame and window. */
} CompressionFormat;
/* Stream writes fulfill with the accepted byte count. Reads fulfill
   with a buffer, empty at EOF. Cancel releases the stream. */
typedef uint32_t CompressionStream, DecompressionStream;
CompressionStream compressionStream(CompressionFormat format);
DecompressionStream decompressionStream(CompressionFormat format);
WebPromise streamWrite(uint32_t stream, WebBuffer chunk);
WebPromise streamClose(uint32_t stream);
WebPromise streamRead(uint32_t stream, size_t room);
WebPromise streamCancel(uint32_t stream);
WebPromise compressArrayBuffer(CompressionFormat format, WebBuffer input);
WebPromise decompressArrayBuffer(CompressionFormat format, WebBuffer input);

/* Whole-file atomic OPFS saves. Writes fulfill after broker commit. */
WebPromise getFile(const char *path);
WebPromise createWritable(const char *path, WebBuffer data);
WebPromise removeEntry(const char *path, bool recursive);
WebPromise getDirectoryHandle(const char *path);
WebPromise directoryKeys(const char *path);
typedef struct StorageEstimate { uint64_t usage, quota; } StorageEstimate;
WebPromise storageEstimate(void);
StorageEstimate webPromiseGetEstimate(WebPromise);
typedef struct FontData { char postscriptName[64], fullName[64], family[64], style[32]; } FontData;
/* An array of FontData in a WebBuffer, then each face's bytes. */
WebPromise queryLocalFonts(void);
WebPromise fontDataBlob(size_t index);

/* ---- Gamepad ----------------------------------------------------------- */
typedef struct GamepadButton {
    bool pressed, touched;
    double value;
} GamepadButton;
enum { GAMEPAD_MAPPING_NONE, GAMEPAD_MAPPING_STANDARD };
/* The standard mapping: buttons[0..16] and axes[0..3] as the specification
 * draws them (0 is the bottom face button, 12..15 the D-pad, 16 the centre). */
typedef struct Gamepad {
    char id[64];
    int32_t index;
    bool connected;
    uint8_t mapping;
    double timestamp;
    double axes[4];
    GamepadButton buttons[17];
} Gamepad;
enum { GAMEPADS = 4 };
void navigatorGetGamepads(Gamepad pads[GAMEPADS]);
/* playEffect fulfills with 1 on completion or 0 if preempted.
   A missing or disabled device rejects with WEB_REFUSED. */
typedef enum { GAMEPAD_EFFECT_DUAL_RUMBLE, GAMEPAD_EFFECT_TRIGGER_RUMBLE } GamepadHapticEffectType;
typedef struct GamepadEffectParameters {
    double duration; /* milliseconds */
    double strongMagnitude, weakMagnitude, leftTrigger, rightTrigger;
} GamepadEffectParameters;
WebPromise gamepadReset(int32_t index);
WebPromise gamepadPlayEffect(int32_t index, GamepadHapticEffectType type, const GamepadEffectParameters *params);

/* ---- Generic Sensor: Accelerometer and Gyroscope ------------------------ */
/* The motion sensors of the first controller that has them (or of the
 * console itself, where it is held in the hand), for aiming and tilting. */
typedef enum SensorType {
    SENSOR_ACCELEROMETER, /* metres per second squared, gravity included */
    SENSOR_GYROSCOPE      /* radians per second */
} SensorType;
/* x to the right, y up, z towards the player, as the device is held. */
typedef struct SensorReading {
    double x, y, z;
    double timestamp; /* milliseconds, as performance.now() */
} SensorReading;
void sensorStart(SensorType type); /* new Gyroscope().start() */
void sensorStop(SensorType type);
/* The latest reading (sampled at 120 Hz): false while the sensor is
 * not activated yet, or where there is none. */
bool sensorRead(SensorType type, SensorReading *reading);

/* ---- UI Events, Pointer Events, Pointer Lock --------------------------- */
typedef enum EventType {
    EVENT_KEYDOWN = 1, EVENT_KEYUP,
    EVENT_POINTERDOWN, EVENT_POINTERMOVE, EVENT_POINTERUP, EVENT_POINTERCANCEL,
    EVENT_WHEEL,
    EVENT_GAMEPADCONNECTED, EVENT_GAMEPADDISCONNECTED,
    EVENT_COMPOSITIONSTART, EVENT_COMPOSITIONUPDATE, EVENT_COMPOSITIONEND,
    EVENT_GEOMETRYCHANGE, /* navigator.virtualKeyboard's */
    EVENT_VISIBILITYCHANGE, /* documentHidden() has changed: the player paused, or is back */
    EVENT_PAGEHIDE,         /* the game is being closed: save now, there is a moment for it */
    EVENT_SENSORACTIVATE, EVENT_SENSORREADING, EVENT_SENSORERROR,
    EVENT_POINTERLOCKCHANGE, EVENT_POINTERLOCKERROR,
    EVENT_RESIZE, /* the recommended game picture dimensions changed */
    EVENT_TYPES
} EventType;
enum { MODIFIER_SHIFT = 1, MODIFIER_CTRL = 2, MODIFIER_ALT = 4, MODIFIER_META = 8 };
enum { POINTER_MOUSE, POINTER_TOUCH, POINTER_PEN };
/* One structure for every event: `type` says which member is meant. */
typedef struct Event {
    uint32_t type;
    uint32_t modifiers; /* shiftKey, ctrlKey, altKey, metaKey */
    union {
        struct { /* KeyboardEvent */
            uint32_t code; /* a KeyCode: the physical key */
            bool repeat;
            char key[20]; /* what it types, as UTF-8 */
        } keyboard;
        struct { /* PointerEvent: a mouse, a finger or a pen */
            int32_t pointerId;
            uint8_t pointerType;
            bool isPrimary;
            int8_t button;
            uint8_t buttons;
            float pressure, width, height;
            float movementX, movementY;
            double clientX, clientY;
        } pointer;
        struct { /* WheelEvent, in pixels */
            double deltaX, deltaY;
        } wheel;
        struct { /* GamepadEvent */
            int32_t index;
        } gamepad;
        struct { SensorType type; WebError error; SensorReading reading; } sensor;
        struct { bool locked; } lock;
        struct { /* CompositionEvent */
            char data[56];
        } composition;
        struct { /* geometrychange: virtualKeyboard.boundingRect */
            double x, y, width, height;
        } geometry;
    };
} Event;
_Static_assert(sizeof(Event) == 64, "the console sends events of 64 bytes");
_Static_assert(sizeof(Gamepad) == 384, "the console sends gamepads of 384 bytes");
_Static_assert(sizeof(SensorReading) == 32 && sizeof(FontData) == 224, "the console's records");
/* The console samples input at 120 Hz, independently of presentation.
 * Initialize sequence to zero and reuse the same record for each call.
 * Each reader gets the next retained tick. A gap indicates missed samples.
 * timestamp is the sampling time in milliseconds. Events are also delivered
 * normally to listeners. Neither reader steals events from the other. */
enum { INPUT_HZ = 120, INPUT_EVENTS = 512 };
typedef struct InputTick {
    uint64_t sequence;
    double timestamp;
    Gamepad gamepads[GAMEPADS];
    SensorReading sensors[2];
    uint32_t eventCount;
    Event events[INPUT_EVENTS];
} InputTick;
_Static_assert(offsetof(InputTick, events) == 1624, "input layout");
bool readInputTick(InputTick *tick); /* false if there is no newer sample */
bool waitInputTick(InputTick *tick); /* sleeps during pause, false on shutdown */

/* A kind of event has up to 4 listeners; a fifth is not added. Adding one
 * that is there already does nothing. */
typedef void (*EventListener)(const Event *event);
void addEventListener(EventType type, EventListener listener);
void removeEventListener(EventType type, EventListener listener);
WebPromise keyboardLayoutMapGet(uint32_t code);
/* navigator.virtualKeyboard: the console's own keyboard, for a player with
 * a pad. It is drawn over the game, which goes on running and meanwhile
 * sees no pad. What is typed arrives as a keyboard's does: compositionend
 * with the text, keydown and keyup for Backspace and Enter. The player may
 * put it away; `show` brings it back. */
void virtualKeyboardShow(void);
void virtualKeyboardHide(void);
/* The part of the picture it covers (all zero while it is away); a
 * geometrychange event says when that changes. */
typedef struct DOMRect {
    double x, y, width, height;
} DOMRect;
DOMRect virtualKeyboardBoundingRect(void);
WebPromise requestPointerLock(void);
void exitPointerLock(void);

/* KeyboardEvent.code, by its W3C name. (The numbers are USB usages.) */
typedef enum KeyCode {
    KeyA = 4, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM,
    KeyN, KeyO, KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV, KeyW, KeyX, KeyY, KeyZ,
    Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Digit0,
    Enter, Escape, Backspace, Tab, Space, Minus, Equal, BracketLeft, BracketRight,
    Backslash, IntlHash, Semicolon, Quote, Backquote, Comma, Period, Slash, CapsLock,
    F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12,
    PrintScreen, ScrollLock, Pause, Insert, Home, PageUp, Delete, End, PageDown,
    ArrowRight, ArrowLeft, ArrowDown, ArrowUp,
    NumLock, NumpadDivide, NumpadMultiply, NumpadSubtract, NumpadAdd, NumpadEnter,
    Numpad1, Numpad2, Numpad3, Numpad4, Numpad5, Numpad6, Numpad7, Numpad8, Numpad9,
    Numpad0, NumpadDecimal, IntlBackslash, ContextMenu,
    ControlLeft = 224, ShiftLeft, AltLeft, MetaLeft, ControlRight, ShiftRight, AltRight, MetaRight
} KeyCode;

#ifdef __cplusplus
}
#endif
#endif
