/* Web Audio with no JavaScript: an OscillatorNode through a GainNode, and an
 * AudioWorkletNode whose processor, a C function, makes a second tone. */
#include <math.h>
#include <stdio.h>
#include <web.h>
#include <webaudio.h>

static WAAudioContext context;
static WAAudioParam frequency;

/* AudioWorkletProcessor.process, on the worklet's own thread: a sine a fifth
 * above the oscillator's 440 Hz, quietly, on both of the output's channels. */
static bool process(const float *inputs, float *outputs, const WAAudioWorkletGlobalScope *scope, void *userdata) {
    (void)inputs;
    double *phase = userdata;
    for (int i = 0; i < 128; i++) {
        outputs[i] = outputs[128 + i] = 0.1f * (float)sin(*phase);
        *phase = fmod(*phase + 6.283185307179586 * 660 / scope->sampleRate, 6.283185307179586);
    }
    return true;
}

static void frame(double ms) {
    /* The oscillator wavers a semitone either way, once a second. */
    const float hz = 440 * powf(2, sinf((float)ms * 0.0062831853f) / 12);
    waAudioParamSetTargetAtTime(frequency, hz, waBaseAudioContextGetCurrentTime(context), 0.01);
    requestAnimationFrame(frame);
}

static void changed(void *user) {
    (void)user;
    printf("audio state %d\n", waBaseAudioContextGetState(context));
}
static void created(WebPromise p, void *user) {
    (void)user;
    context = webPromiseTakeAudioContext(p);
    if (context) waBaseAudioContextSetOnStateChange(context, changed, NULL);
    webReady(!context);
}
void webStartup(void) {
    WebPromise p = waAudioContextCreateAsync();
    if (!webPromiseThen(p, created, NULL)) webReady(1);
    webPromiseRelease(p);
}
int main(void) {
    static double phase;
    if (!context) {
        fprintf(stderr, "no AudioContext\n");
        return 1;
    }
    const WAAudioNode destination = waBaseAudioContextGetDestination(context);

    const WAAudioNode oscillator = waBaseAudioContextCreateOscillator(context);
    const WAAudioNode gain = waBaseAudioContextCreateGain(context);
    frequency = waOscillatorNodeGetFrequency(oscillator);
    waAudioParamSetValue(waGainNodeGetGain(gain), 0.2f);
    waAudioNodeConnect(oscillator, gain, 0, 0);
    waAudioNodeConnect(gain, destination, 0, 0);
    waAudioScheduledSourceNodeStart(oscillator, 0);

    const WAAudioWorkletNodeOptions options = { .numberOfInputs = 0, .numberOfOutputs = 1, .channelCount = 2, .outputChannelCount = 2 };
    const WAAudioNode worklet = waAudioWorkletNodeCreate(context, &options, process, &phase);
    waAudioNodeConnect(worklet, destination, 0, 0);

    requestAnimationFrame(frame);
    return 0;
}
