/* Packed, sandboxed test. The display rank must make progress while
 * another rank sleeps across several frames in its first callback. */
#include <stdio.h>
#include <stdlib.h>
#include <turbo.h>
#include <web.h>
#include <webaudio.h>

static volatile unsigned marker;
static unsigned keys, fingers, pens;
static InputTick tick;
static int activated, readings, changes, errors, commands;
static double timestamp = -1;
static void completed(WebPromise p, void *expected) {
    if (webPromiseGetError(p) || webPromiseGetNumber(p) != (uintptr_t)expected) exit(20);
    commands++;
}
static void next(WebPromise p, void *unused) {
    (void)unused;
    if (!webPromiseGetError(p)) timestamp = webPromiseGetTimestamp(p);
}
static void watch(WebPromise p, WebCallback cb, uintptr_t expected) {
    if (!webPromiseThen(p, cb, (void *)expected)) exit(21);
    webPromiseRelease(p);
}

static bool process(const float *in, float *out, const WAAudioWorkletGlobalScope *s, void *arg) {
    (void)in; (void)s; (void)arg;
    for (int i = 0; i < 128; i++) out[i] = out[i+128] = .0625f;
    return true;
}
static void ended(void *arg) {
    if (arg != (void *)&marker || marker != 100 + turboRank()) exit(9);
    printf("audio ended on rank %u\n", turboRank());
}

static void event(const Event *e) {
    if (e->type == EVENT_KEYDOWN) ++keys;
    if (e->type == EVENT_POINTERDOWN && e->pointer.pointerType == POINTER_TOUCH) ++fingers;
    if (e->type == EVENT_POINTERDOWN && e->pointer.pointerType == POINTER_PEN) ++pens;
    if (e->type == EVENT_SENSORACTIVATE) activated++;
    if (e->type == EVENT_SENSORREADING) {
        if (e->sensor.type != SENSOR_GYROSCOPE || !e->sensor.reading.timestamp || e->sensor.error) exit(22);
        if (++readings == 1) sensorStop(SENSOR_GYROSCOPE);
    }
    if (e->type == EVENT_POINTERLOCKERROR) errors++;
    if (e->type == EVENT_POINTERLOCKCHANGE) {
        if (e->lock.locked != (changes == 0)) exit(23);
        changes++;
        if (e->lock.locked && turboRank() == turboCount()-1) exitPointerLock();
    }
    if (e->type == EVENT_PAGEHIDE)
        printf("devices rank %u sensors %d/%d lock %d errors %d results %d\n",
               turboRank(), activated, readings, changes, errors, commands);
    if (e->type == EVENT_PAGEHIDE)
        printf("pagehide rank %u keys %u touch %u pen %u\n", turboRank(), keys, fingers, pens);
}

static void frame(double ms) {
    static bool issued;
    if (issued && timestamp != ms) exit(24);
    watch(webNextAnimationFrame(), next, 0);
    if (!issued && turboRank() == turboCount()-1) {
        webPromiseRelease(requestPointerLock()); // superseded before the player gets it
        watch(requestPointerLock(), completed, 1);
        GamepadEffectParameters e = { .duration = 1000, .strongMagnitude = 1 };
        watch(gamepadPlayEffect(0, GAMEPAD_EFFECT_DUAL_RUMBLE, &e), completed, 0);
        watch(gamepadReset(0), completed, 1);
    }
    issued = true;
    if (turboRank() == 0 && turboCount() > 1 && !tick.sequence) {
        unsigned count = 0;
        while (tick.sequence < 9) {
            if (!waitInputTick(&tick)) return;
            if (tick.sequence != ++count) exit(5);
        }
        if (turboSend(turboCount()-1, 2, &count, sizeof count)) exit(6);
    }
    if (turboRank() == turboCount()-1 && ms >= 80 && !tick.sequence) {
        unsigned count;
        if (turboCount() > 1 && (turboRecv(0, 2, &count, sizeof count, NULL) || count != 9)) exit(7);
        while (readInputTick(&tick)) {}
        if (tick.sequence < 9 || !tick.gamepads[0].buttons[0].pressed) exit(8);
        printf("rank %u paced independently\n", turboRank());
    }
    requestAnimationFrame(frame);
}

int main(void) {
    unsigned rank = turboRank(), n = turboCount();
    if (turboSetFrameRank(n-1) || turboSetFrameRank(n) != TURBO_INVALID) return 1;
    marker = 100 + rank;
    size_t pages = __builtin_wasm_memory_size(0);
    if (__builtin_wasm_memory_grow(0, rank+1) != pages) return 12;
    unsigned token = rank;
    if (n > 1 && turboTrySend((rank+1)%n, 5, &token, sizeof token)) return 13;
    if (turboBarrier() || marker != 100 + rank || __builtin_wasm_memory_size(0) != pages + rank + 1) return 2;
    if (n > 1) {
        static unsigned send[2048], recv[2048];
        send[2047] = marker;
        unsigned from = (rank+n-1) % n;
        if (turboSendRecv((rank+1)%n, 1, send, sizeof send, from, 1, recv, sizeof recv, NULL)
            || recv[2047] != 100 + from) return 3;
        /* A withdrawn request and one that had already been matched. */
        unsigned got = ~0u;
        turboRequest idle = turboIRecv(from, 6, &got, sizeof got);
        if (idle <= 0 || turboCancel(idle) != TURBO_OK || turboTest(idle, NULL) != TURBO_INVALID) return 13;
        turboRequest matched = turboIRecv(from, 5, &got, sizeof got);
        if (matched <= 0 || turboCancel(matched) != TURBO_COMPLETED || got != from) return 14;
    }
    /* The presenter creates the context. Another rank can use it, create a
     * worklet, and receive its own completion in its own address space. */
    WAAudioContext context = rank == n-1 ? waAudioContextCreate() : NULL;
    if (turboBroadcast(n-1, 3, &context, sizeof context) || !context) return 10;
    if (rank == (n > 1 ? 1u : 0u)) {
        WAAudioNode dest = waBaseAudioContextGetDestination(context);
        WAAudioNode source = waBaseAudioContextCreateOscillator(context);
        waAudioScheduledSourceNodeSetOnEnded(source, ended, (void *)&marker);
        WAAudioNode gain = waBaseAudioContextCreateGain(context);
        waAudioParamSetValue(waGainNodeGetGain(gain), 0.1f);
        waAudioNodeConnect(source, gain, 0, 0);
        waAudioNodeConnect(gain, dest, 0, 0);
        waAudioScheduledSourceNodeStart(source, 0);
        waAudioScheduledSourceNodeStop(source, waBaseAudioContextGetCurrentTime(context) + 0.05);
        const WAAudioWorkletNodeOptions options = { 0, 1, 2, 2 };
        WAAudioNode node = waAudioWorkletNodeCreate(context, &options, process, NULL);
        if (!node) return 11;
        waAudioNodeConnect(node, dest, 0, 0);
    }
    addEventListener(EVENT_SENSORACTIVATE, event);
    addEventListener(EVENT_SENSORREADING, event);
    addEventListener(EVENT_POINTERLOCKCHANGE, event);
    addEventListener(EVENT_POINTERLOCKERROR, event);
    sensorStart(SENSOR_GYROSCOPE);
    addEventListener(EVENT_KEYDOWN, event);
    addEventListener(EVENT_POINTERDOWN, event);
    addEventListener(EVENT_PAGEHIDE, event);
    if (turboBarrier()) return 4;
    printf("rank %u of %u ready\n", rank, n);
    requestAnimationFrame(frame);
    return 0;
}
