/* 3D sound, for headphones: a ticking noise goes round the listener's head,
 * then over it and under it, through a PannerNode with the HRTF panning
 * model. Eight seconds each way round. */
#include <math.h>
#include <stdio.h>
#include <stdlib.h>
#include <web.h>
#include <webaudio.h>

#define RATE 48000
#define TURN 8000.0 /* milliseconds a turn */

static WAAudioParam x, y, z;
static int around = -1;

static void frame(double ms) {
    /* The listener is at the origin, and looks down the negative z axis:
     * the sound starts straight ahead, two metres away. */
    const int which = (int)(ms / TURN) % 2;
    const float angle = (float)(fmod(ms, TURN) / TURN * 6.283185307179586);
    if (which != around) {
        around = which;
        printf(which ? "ahead, over, behind, under\n" : "ahead, right, behind, left\n");
    }
    waAudioParamSetValue(x, which ? 0 : 2 * sinf(angle));
    waAudioParamSetValue(y, which ? 2 * sinf(angle) : 0);
    waAudioParamSetValue(z, -2 * cosf(angle));
    requestAnimationFrame(frame);
}

int main(void) {
    const WAAudioContext context = waAudioContextCreate();
    if (!context) {
        fprintf(stderr, "no AudioContext\n");
        return 1;
    }
    /* A quarter of a second, to play over and over: a burst of noise that
     * dies away, then quiet. Noise has every frequency in it, which is what
     * the ears tell a direction from. */
    static float tick[RATE / 4];
    float level = 0.5f;
    for (int i = 0; i < RATE / 4; i++) {
        tick[i] = level * ((float)rand() / (float)RAND_MAX * 2 - 1);
        level *= 0.9993f;
    }
    const WAAudioBuffer buffer = waBaseAudioContextCreateBuffer(context, 1, RATE / 4, RATE);
    waAudioBufferCopyToChannel(buffer, tick, RATE / 4, 0, 0);
    const WAAudioNode source = waBaseAudioContextCreateBufferSource(context);
    waAudioBufferSourceNodeSetBuffer(source, buffer);
    waAudioBufferSourceNodeSetLoop(source, true);

    const WAAudioNode panner = waBaseAudioContextCreatePanner(context);
    waPannerNodeSetPanningModel(panner, WAPanningModelType_HRTF);
    x = waPannerNodeGetPositionX(panner);
    y = waPannerNodeGetPositionY(panner);
    z = waPannerNodeGetPositionZ(panner);
    waAudioParamSetValue(z, -2);

    waAudioNodeConnect(source, panner, 0, 0);
    waAudioNodeConnect(panner, waBaseAudioContextGetDestination(context), 0, 0);
    waAudioScheduledSourceNodeStart(source, 0);

    requestAnimationFrame(frame);
    return 0;
}
