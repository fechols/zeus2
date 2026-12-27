/* Every device the web gives a game, printed as it arrives. */
#include <stdio.h>
#include <web.h>

static void key(const Event *e) {
    printf("%s code=%u key=\"%s\" repeat=%d shift=%d\n", e->type == EVENT_KEYDOWN ? "keydown" : "keyup",
           (unsigned)e->keyboard.code, e->keyboard.key, e->keyboard.repeat, !!(e->modifiers & MODIFIER_SHIFT));
    if (e->type == EVENT_KEYDOWN && e->keyboard.code == Escape) windowClose();
}
static void pointer(const Event *e) {
    static const char *const names[] = { "", "", "", "pointerdown", "pointermove", "pointerup", "pointercancel" };
    static const char *const kinds[] = { "mouse", "touch", "pen" };
    printf("%s %s id=%d primary=%d button=%d buttons=%u at %.0f,%.0f moved %.0f,%.0f pressure=%.2f\n", names[e->type],
           kinds[e->pointer.pointerType], (int)e->pointer.pointerId, e->pointer.isPrimary, e->pointer.button,
           (unsigned)e->pointer.buttons, e->pointer.clientX, e->pointer.clientY, (double)e->pointer.movementX,
           (double)e->pointer.movementY, (double)e->pointer.pressure);
}
static void wheel(const Event *e) { printf("wheel %.0f,%.0f\n", e->wheel.deltaX, e->wheel.deltaY); }
static void pad(const Event *e) {
    printf("%s index=%d\n", e->type == EVENT_GAMEPADCONNECTED ? "gamepadconnected" : "gamepaddisconnected", (int)e->gamepad.index);
}
static void text(const Event *e) { printf("compositionend \"%s\"\n", e->composition.data); }

static void frame(double ms) {
    (void)ms;
    static Gamepad before[GAMEPADS];
    Gamepad pads[GAMEPADS];
    navigatorGetGamepads(pads);
    for (int i = 0; i < GAMEPADS; i++) {
        const Gamepad *p = &pads[i];
        if (!p->connected) continue;
        for (int b = 0; b < 17; b++)
            if (p->buttons[b].pressed != before[i].buttons[b].pressed)
                printf("gamepad %d \"%s\" mapping=%d button %d %s value=%.2f\n", (int)p->index, p->id, p->mapping, b,
                       p->buttons[b].pressed ? "pressed" : "released", p->buttons[b].value);
        if (p->axes[0] != before[i].axes[0] || p->axes[1] != before[i].axes[1])
            printf("gamepad %d left stick %.2f,%.2f\n", (int)p->index, p->axes[0], p->axes[1]);
        if (p->buttons[0].pressed && !before[i].buttons[0].pressed) {
            const GamepadEffectParameters rumble = { .duration = 200, .strongMagnitude = 1, .weakMagnitude = 0.5 };
            webPromiseRelease(gamepadPlayEffect(p->index, GAMEPAD_EFFECT_DUAL_RUMBLE, &rumble));
        }
        if (p->buttons[1].pressed && !before[i].buttons[1].pressed)
            webPromiseRelease(gamepadReset(p->index));
        before[i] = *p;
    }
    fflush(stdout);
    requestAnimationFrame(frame);
}

static void sensor_event(const Event *e) {
    static const char *const names[] = {"accelerometer", "gyroscope"};
    static SensorReading last[2];
    SensorType i = e->sensor.type;
    SensorReading r = e->sensor.reading;
    if (e->type != EVENT_SENSORREADING)
        printf("%s %s\n", names[i], e->sensor.error ? "unavailable" : "active");
    else if (r.x != last[i].x || r.y != last[i].y || r.z != last[i].z) {
        printf("%s %.2f,%.2f,%.2f at %.0f ms\n", names[i], r.x, r.y, r.z, r.timestamp);
        last[i] = r;
    }
}
static void lock_event(const Event *e) {
    printf("pointer %s\n", e->type == EVENT_POINTERLOCKERROR ? "refused" : e->lock.locked ? "locked" : "unlocked");
}
int main(void) {
    addEventListener(EVENT_POINTERLOCKCHANGE, lock_event);
    addEventListener(EVENT_POINTERLOCKERROR, lock_event);
    addEventListener(EVENT_SENSORACTIVATE, sensor_event);
    addEventListener(EVENT_SENSORREADING, sensor_event);
    addEventListener(EVENT_SENSORERROR, sensor_event);
    addEventListener(EVENT_KEYDOWN, key);
    addEventListener(EVENT_KEYUP, key);
    addEventListener(EVENT_POINTERDOWN, pointer);
    addEventListener(EVENT_POINTERMOVE, pointer);
    addEventListener(EVENT_POINTERUP, pointer);
    addEventListener(EVENT_WHEEL, wheel);
    addEventListener(EVENT_GAMEPADCONNECTED, pad);
    addEventListener(EVENT_GAMEPADDISCONNECTED, pad);
    addEventListener(EVENT_COMPOSITIONEND, text);
    sensorStart(SENSOR_ACCELEROMETER);
    sensorStart(SENSOR_GYROSCOPE);
    requestAnimationFrame(frame);
    return 0;
}
