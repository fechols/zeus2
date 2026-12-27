/* webaudio.h's functions that call the game back: what JavaScript's event
 * loop and its AudioWorkletGlobalScope would do is done here. The others are
 * in webaudio_stubs.c. */
#include <pthread.h>
#include <stdlib.h>
#include <string.h>
#include <web.h>
#include <webaudio.h>
#include "webaudio_calls.h"

#include "promise.h"
WebPromise waAudioContextClose(WAAudioContext c) {
    return __web_submit(40, (uintptr_t)c, NULL, 0, 0);
}
WebPromise waAudioContextSuspend(WAAudioContext c) {
    return __web_submit(41, (uintptr_t)c, NULL, 0, 0);
}
WebPromise waAudioContextResume(WAAudioContext c) {
    return __web_submit(42, (uintptr_t)c, NULL, 0, 0);
}
static void dropAudio(uintptr_t b) {
    waRelease((void *)b);
}
WebPromise waAudioContextCreateAsync(void) {
    return __web_prepare(PREP_AUDIO_CONTEXT, NULL, 0, dropAudio);
}
WebPromise waBaseAudioContextCreateBufferAsync(WAAudioContext c, uint32_t channels, uint32_t length, float rate) {
    uint64_t a[] = {(uintptr_t)c, channels, length, __wa_f32(rate)};
    return __web_prepare(PREP_AUDIO_BUFFER, a, 4, dropAudio);
}
WebPromise waBaseAudioContextCreatePeriodicWaveAsync(WAAudioContext c, const float *re, const float *im, size_t count, bool disable) {
    uint64_t a[] = {(uintptr_t)c, (uintptr_t)re, (uintptr_t)im, count, disable};
    return __web_prepare(PREP_PERIODIC_WAVE, a, 5, dropAudio);
}
WebPromise waConvolverNodeSetBufferAsync(WAAudioNode n, WAAudioBuffer b) {
    uint64_t a[] = {(uintptr_t)n, (uintptr_t)b};
    return __web_prepare(PREP_SET_IMPULSE, a, 2, NULL);
}
WAAudioContext webPromiseTakeAudioContext(WebPromise p) {
    return p && p->kind == PREP_AUDIO_CONTEXT ? (WAAudioContext)__web_take(p, dropAudio) : NULL;
}
WAPeriodicWave webPromiseTakePeriodicWave(WebPromise p) {
    return p && p->kind == PREP_PERIODIC_WAVE ? (WAPeriodicWave)__web_take(p, dropAudio) : NULL;
}
static bool endedPoll(WebPromise p) {
    if (p->refs == 1 && !p->callback) return true;
    uint64_t v = __web_prepare_call(PREP_SOURCE_ENDED, &p->id, 1);
    if (!v) return false;
    __web_resolve(p, v >> 32, 0, NULL);
    return true;
}
WebPromise waAudioScheduledSourceNodeEnded(WAAudioNode n) {
    WebPromise p = __web_new(endedPoll);
    if (p) { p->id = (uintptr_t)n; p->passive = true; }
    return p;
}
static bool decodePoll(WebPromise p) {
    uint64_t v = p->id ? __audio_call(WA_CALL_DECODE_RESULT, &p->id, 1) : 3;
    if (v == 1)
        return false;
    if (v > 3)
        __web_resolve(p, WEB_OK, v, dropAudio);
    else
        __web_resolve(p, v == 2 ? WEB_ENCODING : v == 3 ? WEB_QUOTA : WEB_ABORTED, 0, NULL);
    return true;
}
WebPromise waBaseAudioContextDecodeAudioData(WAAudioContext c, WebBuffer data) {
    WebPromise p = __web_new(decodePoll);
    uint64_t a[] = {(uintptr_t)c, data};
    if (p)
        p->id = __audio_call(WA_CALL_BASE_AUDIO_CONTEXT_DECODE_AUDIO_DATA_ASYNC, a, 2);
    return p;
}
WAAudioBuffer webPromiseTakeAudioBuffer(WebPromise p) {
    return p && (!p->kind || p->kind == PREP_AUDIO_BUFFER) ? (WAAudioBuffer)__web_take(p, dropAudio) : NULL;
}

/* ---- onended: events, between two frames ------------------------------- */
enum { EVENTS = 8 };
extern void (*__wa_dispatch)(void);
static void events(void) {
    uint64_t event[EVENTS][2], count;
    do {
        const uint64_t a[] = { (uint64_t)(uintptr_t)event, EVENTS };
        count = __audio_call(WA_CALL_EVENTS, a, 2);
        for (uint64_t i = 0; i < count && i < EVENTS; i++)
            ((WAEventHandler)(uintptr_t)event[i][0])((void *)(uintptr_t)event[i][1]);
    } while (count == EVENTS);
}

void waBaseAudioContextSetOnStateChange(WAAudioContext c, WAEventHandler fn, void *userdata) {
    uint64_t a[] = {(uintptr_t)c, (uintptr_t)fn, (uintptr_t)userdata};
    if (__web_prepare_call(PREP_WATCH_AUDIO_STATE, a, 3) == 1 && fn) __wa_dispatch = events;
}

void waAudioScheduledSourceNodeSetOnEnded(WAAudioNode node, WAEventHandler onended, void *userdata) {
    const uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)(uintptr_t)onended, (uint64_t)(uintptr_t)userdata };
    __audio_call(WA_CALL_AUDIO_SCHEDULED_SOURCE_NODE_SET_ON_ENDED, a, 3);
    if (onended) __wa_dispatch = events;
}

/* ---- AudioWorkletNode: the processor's thread -------------------------- */
enum { QUANTUM = 128 };
struct worklet {
    WAAudioNode node;
    WAAudioWorkletProcessCallback process;
    void *userdata;
    void (*destroy)(void *);
    size_t inputs, outputs; /* floats of each in a quantum */
    float samples[];        /* the inputs, then the outputs */
};

/* Waits for each quantum's inputs, and hands in what the processor made of
 * the one before. The console ends the wait when the node is let go. */
static void *worklet_main(void *arg) {
    struct worklet *w = arg;
    float *const outputs = w->samples + w->inputs;
    WAAudioWorkletGlobalScope scope = { .sampleRate = 48000 };
    const uint64_t a[] = { (uint64_t)(uintptr_t)w->node, (uint64_t)(uintptr_t)w->samples, (uint64_t)(uintptr_t)outputs,
                           (uint64_t)(uintptr_t)&scope.currentFrame };
    do {
        if (!__audio_call(WA_CALL_WORKLET_WAIT, a, 4)) break;
        scope.currentTime = (double)scope.currentFrame / scope.sampleRate;
        memset(outputs, 0, w->outputs * sizeof(float));
    } while (w->process(w->samples, outputs, &scope, w->userdata));
    if (w->destroy) w->destroy(w->userdata);
    free(w);
    return NULL;
}

WAAudioNode waAudioWorkletNodeCreate(WAAudioContext context, const WAAudioWorkletNodeOptions *options,
                                     WAAudioWorkletProcessCallback process, void *userdata) {
    return waAudioWorkletNodeCreateOwned(context, options, process, userdata, NULL);
}
WAAudioNode waAudioWorkletNodeCreateOwned(WAAudioContext context, const WAAudioWorkletNodeOptions *options,
    WAAudioWorkletProcessCallback process, void *userdata, void (*destroy)(void *)) {
    if (!process) return NULL;
    const WAAudioWorkletNodeOptions o = options ? *options : (WAAudioWorkletNodeOptions){ 1, 1, 2, 2 };
    const uint64_t a[] = { (uint64_t)(uintptr_t)context, o.numberOfInputs, o.numberOfOutputs, o.channelCount,
                           o.outputChannelCount };
    const WAAudioNode node = (WAAudioNode)(uintptr_t)__audio_call(WA_CALL_AUDIO_WORKLET_NODE_CREATE, a, 5);
    if (!node) return NULL;
    /* The console has checked the counts: neither product is above 32. */
    const size_t inputs = (size_t)o.numberOfInputs * o.channelCount * QUANTUM;
    const size_t outputs = (size_t)o.numberOfOutputs * o.outputChannelCount * QUANTUM;
    struct worklet *w = calloc(1, sizeof *w + (inputs + outputs) * sizeof(float));
    pthread_t thread;
    if (w) {
        *w = (struct worklet){ node, process, userdata, destroy, inputs, outputs };
        if (pthread_create(&thread, NULL, worklet_main, w) == 0) {
            pthread_detach(thread);
            return node;
        }
        free(w);
    }
    waRelease(node);
    return NULL;
}
