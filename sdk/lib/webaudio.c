/* webaudio.h's functions that call the game back: what JavaScript's event
 * loop and its AudioWorkletGlobalScope would do is done here. The others are
 * in webaudio_stubs.c. */
#include <pthread.h>
#include <stdlib.h>
#include <string.h>
#include <web.h>
#include <webaudio.h>
#include "webaudio_calls.h"

/* ---- onended: events, between two frames ------------------------------- */
enum { EVENTS = 8 };
static void events(double milliseconds) {
    (void)milliseconds;
    uint64_t event[EVENTS][2], count;
    do {
        const uint64_t a[] = { (uint64_t)(uintptr_t)event, EVENTS };
        count = __audio_call(WA_CALL_EVENTS, a, 2);
        for (uint64_t i = 0; i < count && i < EVENTS; i++)
            ((WAEventHandler)(uintptr_t)event[i][0])((void *)(uintptr_t)event[i][1]);
    } while (count == EVENTS);
    requestAnimationFrame(events);
}

void waAudioScheduledSourceNodeSetOnEnded(WAAudioNode node, WAEventHandler onended, void *userdata) {
    static bool asked;
    const uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)(uintptr_t)onended, (uint64_t)(uintptr_t)userdata };
    __audio_call(WA_CALL_AUDIO_SCHEDULED_SOURCE_NODE_SET_ON_ENDED, a, 3);
    if (onended && !__atomic_exchange_n(&asked, true, __ATOMIC_RELAXED)) requestAnimationFrame(events);
}

/* ---- AudioWorkletNode: the processor's thread -------------------------- */
enum { QUANTUM = 128 };
struct worklet {
    WAAudioNode node;
    WAAudioWorkletProcessCallback process;
    void *userdata;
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
    free(w);
    return NULL;
}

WAAudioNode waAudioWorkletNodeCreate(WAAudioContext context, const WAAudioWorkletNodeOptions *options,
                                     WAAudioWorkletProcessCallback process, void *userdata) {
    const WAAudioWorkletNodeOptions o = options ? *options : (WAAudioWorkletNodeOptions){ 1, 1, 2, 2 };
    const uint64_t a[] = { (uint64_t)(uintptr_t)context, o.numberOfInputs, o.numberOfOutputs, o.channelCount,
                           o.outputChannelCount };
    const WAAudioNode node = (WAAudioNode)(uintptr_t)__audio_call(WA_CALL_AUDIO_WORKLET_NODE_CREATE, a, 5);
    if (!node || !process) return node;
    /* The console has checked the counts: neither product is above 32. */
    const size_t inputs = (size_t)o.numberOfInputs * o.channelCount * QUANTUM;
    const size_t outputs = (size_t)o.numberOfOutputs * o.outputChannelCount * QUANTUM;
    struct worklet *w = calloc(1, sizeof *w + (inputs + outputs) * sizeof(float));
    pthread_t thread;
    if (w) {
        *w = (struct worklet){ node, process, userdata, inputs, outputs };
        if (pthread_create(&thread, NULL, worklet_main, w) == 0) {
            pthread_detach(thread);
            return node;
        }
        free(w);
    }
    waRelease(node);
    return NULL;
}
