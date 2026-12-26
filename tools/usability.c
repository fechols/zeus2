/* A test cartridge for check-usability.sh. The ordinary run has no picture. */
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#define main start_graphics
#include "../cart/src/starter.c"
#undef main

static bool fail_close;
static void closing(const Event *event) {
    assert(documentHidden());
    if (fail_close) __builtin_trap();
    unsigned char build = BUILD;
    assert(createWritable("slot", &build, 1));
    consoleLog("saved on pagehide");
}
static void visibility(const Event *event) {
    consoleLog(documentHidden() ? "hidden" : "visible");
}
static void tick(double ms) {
    assert(!documentHidden());
    Gamepad pads[GAMEPADS];
    navigatorGetGamepads(pads);
    if (pads[0].buttons[0].pressed) windowClose();
    if (pads[0].buttons[1].pressed) fail_close = true;
    if (pads[0].buttons[2].pressed) {
        GamepadEffectParameters effect = { .duration = 10, .weakMagnitude = 0.25 };
        gamepadPlayEffect(0, GAMEPAD_EFFECT_DUAL_RUMBLE, &effect);
        const size_t size = 64 * 1024 * 1024 + 1;
        void *bytes = malloc(size);
        assert(bytes && !createWritable("slot", bytes, size));
        free(bytes);
        consoleLog("quota ok");
    }
    if (pads[0].buttons[3].pressed) {
        assert(start_graphics() == 0);
        WGPUFuture lost = wgpuDeviceGetLostFuture(device);
        assert(lost.id);
        for (int i = 0; i < 300; i++) assert(wgpuDeviceGetLostFuture(device).id == lost.id);
        WGPUQueueWorkDoneCallbackInfo cb = WGPU_QUEUE_WORK_DONE_CALLBACK_INFO_INIT;
        cb.mode = WGPUCallbackMode_AllowProcessEvents;
        assert(wgpuQueueOnSubmittedWorkDone(queue, cb).id);
        consoleLog("futures ok");
        return;
    }
    if (pads[0].buttons[4].pressed) {
        /* More than the console repeats of a log, and then a fault. */
        for (int i = 0; i < 40000; i++) fprintf(stderr, "filler line %05d of a long log\n", i);
        fprintf(stderr, "last words\n");
        __builtin_trap();
    }
    if (ms <= 50) fprintf(stderr, "tick %.0f\n", ms);
    requestAnimationFrame(tick);
}
#ifdef TEST_KEYBOARD
static void geometry(const Event *event) {
    if (event->geometry.height > 0) {
        consoleLog("keyboard open");
    } else {
        consoleLog("keyboard dismissed");
        virtualKeyboardHide();
        virtualKeyboardShow();
    }
}
#endif
int main(void) {
    unsigned char previous = 0;
    getFile("slot", &previous, 1);
    fprintf(stderr, "build %d, previous %d\n", BUILD, previous);
    addEventListener(EVENT_VISIBILITYCHANGE, visibility);
    addEventListener(EVENT_PAGEHIDE, closing);
#ifdef TEST_KEYBOARD
    addEventListener(EVENT_GEOMETRYCHANGE, geometry);
    virtualKeyboardShow();
    return start_graphics();
#else
    requestAnimationFrame(tick);
    return 0;
#endif
}
