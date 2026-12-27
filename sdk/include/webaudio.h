/* The Web Audio API (https://www.w3.org/TR/webaudio/) for a WebAssembly game
 * with no JavaScript.
 *
 * A function is an interface's member, named as the specification names it:
 * `node.connect(destination, output, input)` is
 * waAudioNodeConnect(node, destination, output, input), and an attribute is a
 * Get and, where it can be written, a Set. What the specification (and MDN)
 * says of each holds here; a comment says where the console differs.
 *
 * - An object is a handle. Every node is a WAAudioNode: a function for one
 *   kind of node, given another, does nothing.
 * - Where the specification has a function throw, the function does nothing
 *   and returns 0 (the console's log says why).
 * - decodeAudioData has a promise and optional callbacks. Other promises
 *   complete before the C function returns.
 * - Any thread may call. */
#ifndef WEBAUDIO_H
#define WEBAUDIO_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#if !defined(__wasm32__)
#error "Zeus 2 requires wasm32"
#endif
#ifdef __cplusplus
extern "C" {
#endif

typedef struct WAAudioContextImpl *WAAudioContext;
typedef struct WAAudioNodeImpl *WAAudioNode;
typedef struct WAAudioParamImpl *WAAudioParam;
typedef struct WAAudioBufferImpl *WAAudioBuffer;
typedef struct WAAudioListenerImpl *WAAudioListener;
typedef struct WAPeriodicWaveImpl *WAPeriodicWave;
typedef void (*WAEventHandler)(void *userdata);

/* The enumerations' values, in the specification's order. */
typedef enum { WAAudioContextState_Suspended, WAAudioContextState_Running, WAAudioContextState_Closed } WAAudioContextState;
typedef enum { WAChannelCountMode_Max, WAChannelCountMode_ClampedMax, WAChannelCountMode_Explicit } WAChannelCountMode;
typedef enum { WAChannelInterpretation_Speakers, WAChannelInterpretation_Discrete } WAChannelInterpretation;
typedef enum { WAAutomationRate_ARate, WAAutomationRate_KRate } WAAutomationRate;
typedef enum {
    WAOscillatorType_Sine, WAOscillatorType_Square, WAOscillatorType_Sawtooth, WAOscillatorType_Triangle,
    WAOscillatorType_Custom
} WAOscillatorType;
typedef enum {
    WABiquadFilterType_Lowpass, WABiquadFilterType_Highpass, WABiquadFilterType_Bandpass, WABiquadFilterType_Lowshelf,
    WABiquadFilterType_Highshelf, WABiquadFilterType_Peaking, WABiquadFilterType_Notch, WABiquadFilterType_Allpass
} WABiquadFilterType;
typedef enum { WAPanningModelType_EqualPower, WAPanningModelType_HRTF } WAPanningModelType;
typedef enum { WADistanceModelType_Linear, WADistanceModelType_Inverse, WADistanceModelType_Exponential } WADistanceModelType;
typedef enum { WAOverSampleType_None, WAOverSampleType_2x, WAOverSampleType_4x } WAOverSampleType;

/* ---- Objects ---- */
/* Lets go of an object: its handle is no longer one. C has no garbage
   collector, so this is what forgetting an object is in JavaScript: a source
   that plays is heard to its end, and what a node is connected to stays
   connected. A node's AudioParams go with it; a context's everything. */
void waRelease(void *object);

/* ---- AudioContext ---- */
/* new AudioContext(): the console has one at a time (NULL while there is
   another), at 48000 Hz, running at once. */
WAAudioContext waAudioContextCreate(void);
/* close(), suspend(), resume(): done when they return. A closed context's
   nodes, buffers and parameters are let go with it. */
void waAudioContextClose(WAAudioContext context);
void waAudioContextSuspend(WAAudioContext context);
void waAudioContextResume(WAAudioContext context);
double waAudioContextGetBaseLatency(WAAudioContext context);

/* ---- BaseAudioContext ---- */
WAAudioNode waBaseAudioContextGetDestination(WAAudioContext context);
WAAudioListener waBaseAudioContextGetListener(WAAudioContext context);
float waBaseAudioContextGetSampleRate(WAAudioContext context);
double waBaseAudioContextGetCurrentTime(WAAudioContext context);
WAAudioContextState waBaseAudioContextGetState(WAAudioContext context);
/* 1 to 32 channels; all the buffers together hold at most 256 MiB. */
WAAudioBuffer waBaseAudioContextCreateBuffer(WAAudioContext context, uint32_t numberOfChannels, uint32_t length, float sampleRate);
/* decodeAudioData(audioData, successCallback, errorCallback). Pass a whole
   FLAC, Ogg Vorbis or Ogg Opus file. The input is copied before return.
   Decoding and resampling to the context rate run on a console worker.
   Callbacks are optional. The submitting thread settles its promises and
   runs callbacks between frames, or on waProcessEvents() in a worker loop.
   errorCallback receives the exception name, e.g. "EncodingError". */
typedef struct WADecodePromiseImpl *WADecodePromise;
typedef void (*WADecodeSuccessCallback)(WAAudioBuffer buffer, void *userdata);
typedef void (*WADecodeErrorCallback)(const char *name, void *userdata);
typedef enum { WADecodePromise_Pending, WADecodePromise_Fulfilled, WADecodePromise_Rejected } WADecodePromiseState;
WADecodePromise waBaseAudioContextDecodeAudioDataAsync(WAAudioContext context, const void *audioData,
    size_t byteLength, WADecodeSuccessCallback successCallback, WADecodeErrorCallback errorCallback, void *userdata);
void waProcessEvents(void);
/* The success callback takes ownership of the buffer. Without a callback,
   take it once from the fulfilled promise. Release the buffer with waRelease.
   Release the promise separately on its submitting thread. This can be done
   immediately when using callbacks and never cancels them. NULL on allocation
   failure. Closing the context rejects outstanding work with AbortError. */
WADecodePromiseState waDecodePromiseGetState(WADecodePromise promise);
const char *waDecodePromiseGetError(WADecodePromise promise);
WAAudioBuffer waDecodePromiseTakeBuffer(WADecodePromise promise);
void waDecodePromiseRelease(WADecodePromise promise);

/* Compatibility for existing cartridges. The original three-argument call
   blocks. The six-argument form above follows Web Audio's callback API. */
WAAudioBuffer waBaseAudioContextDecodeAudioData(WAAudioContext context, const void *audioData, size_t byteLength);
#define WA_DECODE_OVERLOAD(_1, _2, _3, _4, _5, _6, NAME, ...) NAME
#define waBaseAudioContextDecodeAudioData(...) \
    WA_DECODE_OVERLOAD(__VA_ARGS__, waBaseAudioContextDecodeAudioDataAsync, WA_BAD_ARITY, WA_BAD_ARITY, \
                       waBaseAudioContextDecodeAudioData, WA_BAD_ARITY)(__VA_ARGS__)
/* createPeriodicWave(real, imag, {disableNormalization}): `count` terms of
   each (2 to 8192); either may be NULL for all zeros. */
WAPeriodicWave waBaseAudioContextCreatePeriodicWave(WAAudioContext context, const float *real, const float *imag, size_t count, bool disableNormalization);
WAAudioNode waBaseAudioContextCreateAnalyser(WAAudioContext context);
WAAudioNode waBaseAudioContextCreateBiquadFilter(WAAudioContext context);
WAAudioNode waBaseAudioContextCreateBufferSource(WAAudioContext context);
WAAudioNode waBaseAudioContextCreateChannelMerger(WAAudioContext context, uint32_t numberOfInputs);
WAAudioNode waBaseAudioContextCreateChannelSplitter(WAAudioContext context, uint32_t numberOfOutputs);
WAAudioNode waBaseAudioContextCreateConstantSource(WAAudioContext context);
WAAudioNode waBaseAudioContextCreateConvolver(WAAudioContext context);
WAAudioNode waBaseAudioContextCreateDelay(WAAudioContext context, double maxDelayTime);
WAAudioNode waBaseAudioContextCreateDynamicsCompressor(WAAudioContext context);
WAAudioNode waBaseAudioContextCreateGain(WAAudioContext context);
/* createIIRFilter(feedforward, feedback): 1 to 20 coefficients of each. */
WAAudioNode waBaseAudioContextCreateIIRFilter(WAAudioContext context, const double *feedforward, size_t feedforwardCount, const double *feedback, size_t feedbackCount);
WAAudioNode waBaseAudioContextCreateOscillator(WAAudioContext context);
WAAudioNode waBaseAudioContextCreatePanner(WAAudioContext context);
WAAudioNode waBaseAudioContextCreateStereoPanner(WAAudioContext context);
WAAudioNode waBaseAudioContextCreateWaveShaper(WAAudioContext context);

/* ---- AudioNode ---- */
/* connect(destination, output, input). */
void waAudioNodeConnect(WAAudioNode node, WAAudioNode destination, uint32_t output, uint32_t input);
/* connect(destinationParam, output). */
void waAudioNodeConnectParam(WAAudioNode node, WAAudioParam destination, uint32_t output);
/* disconnect(), disconnect(output), disconnect(destination),
   disconnect(destination, output), disconnect(destination, output, input). */
void waAudioNodeDisconnect(WAAudioNode node);
void waAudioNodeDisconnectOutput(WAAudioNode node, uint32_t output);
void waAudioNodeDisconnectNode(WAAudioNode node, WAAudioNode destination);
void waAudioNodeDisconnectNodeOutput(WAAudioNode node, WAAudioNode destination, uint32_t output);
void waAudioNodeDisconnectNodeOutputInput(WAAudioNode node, WAAudioNode destination, uint32_t output, uint32_t input);
uint32_t waAudioNodeGetNumberOfInputs(WAAudioNode node);
uint32_t waAudioNodeGetNumberOfOutputs(WAAudioNode node);
uint32_t waAudioNodeGetChannelCount(WAAudioNode node);
void waAudioNodeSetChannelCount(WAAudioNode node, uint32_t value);
WAChannelCountMode waAudioNodeGetChannelCountMode(WAAudioNode node);
void waAudioNodeSetChannelCountMode(WAAudioNode node, WAChannelCountMode value);
WAChannelInterpretation waAudioNodeGetChannelInterpretation(WAAudioNode node);
void waAudioNodeSetChannelInterpretation(WAAudioNode node, WAChannelInterpretation value);

/* ---- AudioDestinationNode ---- */
uint32_t waAudioDestinationNodeGetMaxChannelCount(WAAudioNode node);

/* ---- AudioParam ---- */
float waAudioParamGetValue(WAAudioParam param);
void waAudioParamSetValue(WAAudioParam param, float value);
float waAudioParamGetDefaultValue(WAAudioParam param);
float waAudioParamGetMinValue(WAAudioParam param);
float waAudioParamGetMaxValue(WAAudioParam param);
WAAutomationRate waAudioParamGetAutomationRate(WAAudioParam param);
void waAudioParamSetAutomationRate(WAAudioParam param, WAAutomationRate value);
void waAudioParamSetValueAtTime(WAAudioParam param, float value, double startTime);
void waAudioParamLinearRampToValueAtTime(WAAudioParam param, float value, double endTime);
void waAudioParamExponentialRampToValueAtTime(WAAudioParam param, float value, double endTime);
void waAudioParamSetTargetAtTime(WAAudioParam param, float target, double startTime, double timeConstant);
/* setValueCurveAtTime(values, startTime, duration), `count` values. */
void waAudioParamSetValueCurveAtTime(WAAudioParam param, const float *values, size_t count, double startTime, double duration);
void waAudioParamCancelScheduledValues(WAAudioParam param, double cancelTime);
void waAudioParamCancelAndHoldAtTime(WAAudioParam param, double cancelTime);

/* ---- AudioScheduledSourceNode ---- */
/* start(when), stop(when): 0 is now. */
void waAudioScheduledSourceNodeStart(WAAudioNode node, double when);
void waAudioScheduledSourceNodeStop(WAAudioNode node, double when);
/* onended = ...: `onended(userdata)` is called when the source has ended,
   between two frames (as requestAnimationFrame's callbacks are). NULL for
   none. */
void waAudioScheduledSourceNodeSetOnEnded(WAAudioNode node, WAEventHandler onended, void *userdata);

/* ---- AudioBufferSourceNode ---- */
/* buffer = ...: once, as the specification has it; NULL is null. */
void waAudioBufferSourceNodeSetBuffer(WAAudioNode node, WAAudioBuffer buffer);
WAAudioParam waAudioBufferSourceNodeGetPlaybackRate(WAAudioNode node);
WAAudioParam waAudioBufferSourceNodeGetDetune(WAAudioNode node);
bool waAudioBufferSourceNodeGetLoop(WAAudioNode node);
void waAudioBufferSourceNodeSetLoop(WAAudioNode node, bool value);
double waAudioBufferSourceNodeGetLoopStart(WAAudioNode node);
void waAudioBufferSourceNodeSetLoopStart(WAAudioNode node, double value);
double waAudioBufferSourceNodeGetLoopEnd(WAAudioNode node);
void waAudioBufferSourceNodeSetLoopEnd(WAAudioNode node, double value);
/* start(when, offset) and start(when, offset, duration). */
void waAudioBufferSourceNodeStartWithOffset(WAAudioNode node, double when, double offset);
void waAudioBufferSourceNodeStartWithOffsetAndDuration(WAAudioNode node, double when, double offset, double duration);

/* ---- ConstantSourceNode ---- */
WAAudioParam waConstantSourceNodeGetOffset(WAAudioNode node);

/* ---- GainNode ---- */
WAAudioParam waGainNodeGetGain(WAAudioNode node);

/* ---- OscillatorNode ---- */
WAAudioParam waOscillatorNodeGetFrequency(WAAudioNode node);
WAAudioParam waOscillatorNodeGetDetune(WAAudioNode node);
WAOscillatorType waOscillatorNodeGetType(WAAudioNode node);
void waOscillatorNodeSetType(WAAudioNode node, WAOscillatorType value);
/* setPeriodicWave(wave): the type is then WAOscillatorType_Custom. */
void waOscillatorNodeSetPeriodicWave(WAAudioNode node, WAPeriodicWave wave);

/* ---- StereoPannerNode ---- */
WAAudioParam waStereoPannerNodeGetPan(WAAudioNode node);

/* ---- DelayNode ---- */
WAAudioParam waDelayNodeGetDelayTime(WAAudioNode node);

/* ---- BiquadFilterNode ---- */
WAAudioParam waBiquadFilterNodeGetFrequency(WAAudioNode node);
WAAudioParam waBiquadFilterNodeGetDetune(WAAudioNode node);
WAAudioParam waBiquadFilterNodeGetQ(WAAudioNode node);
WAAudioParam waBiquadFilterNodeGetGain(WAAudioNode node);
WABiquadFilterType waBiquadFilterNodeGetType(WAAudioNode node);
void waBiquadFilterNodeSetType(WAAudioNode node, WABiquadFilterType value);
/* getFrequencyResponse(frequencyHz, magResponse, phaseResponse): three
   arrays of `count`. */
void waBiquadFilterNodeGetFrequencyResponse(WAAudioNode node, const float *frequencyHz, float *magResponse, float *phaseResponse, size_t count);

/* ---- IIRFilterNode ---- */
void waIIRFilterNodeGetFrequencyResponse(WAAudioNode node, const float *frequencyHz, float *magResponse, float *phaseResponse, size_t count);

/* ---- DynamicsCompressorNode ---- */
WAAudioParam waDynamicsCompressorNodeGetThreshold(WAAudioNode node);
WAAudioParam waDynamicsCompressorNodeGetKnee(WAAudioNode node);
WAAudioParam waDynamicsCompressorNodeGetRatio(WAAudioNode node);
WAAudioParam waDynamicsCompressorNodeGetAttack(WAAudioNode node);
WAAudioParam waDynamicsCompressorNodeGetRelease(WAAudioNode node);
float waDynamicsCompressorNodeGetReduction(WAAudioNode node);

/* ---- PannerNode ---- */
WAAudioParam waPannerNodeGetPositionX(WAAudioNode node);
WAAudioParam waPannerNodeGetPositionY(WAAudioNode node);
WAAudioParam waPannerNodeGetPositionZ(WAAudioNode node);
WAAudioParam waPannerNodeGetOrientationX(WAAudioNode node);
WAAudioParam waPannerNodeGetOrientationY(WAAudioNode node);
WAAudioParam waPannerNodeGetOrientationZ(WAAudioNode node);
WAPanningModelType waPannerNodeGetPanningModel(WAAudioNode node);
void waPannerNodeSetPanningModel(WAAudioNode node, WAPanningModelType value);
WADistanceModelType waPannerNodeGetDistanceModel(WAAudioNode node);
void waPannerNodeSetDistanceModel(WAAudioNode node, WADistanceModelType value);
double waPannerNodeGetRefDistance(WAAudioNode node);
void waPannerNodeSetRefDistance(WAAudioNode node, double value);
double waPannerNodeGetMaxDistance(WAAudioNode node);
void waPannerNodeSetMaxDistance(WAAudioNode node, double value);
double waPannerNodeGetRolloffFactor(WAAudioNode node);
void waPannerNodeSetRolloffFactor(WAAudioNode node, double value);
double waPannerNodeGetConeInnerAngle(WAAudioNode node);
void waPannerNodeSetConeInnerAngle(WAAudioNode node, double value);
double waPannerNodeGetConeOuterAngle(WAAudioNode node);
void waPannerNodeSetConeOuterAngle(WAAudioNode node, double value);
double waPannerNodeGetConeOuterGain(WAAudioNode node);
void waPannerNodeSetConeOuterGain(WAAudioNode node, double value);

/* ---- ConvolverNode ---- */
/* buffer = ...: 1, 2 or 4 channels at the context's rate; NULL is null. */
void waConvolverNodeSetBuffer(WAAudioNode node, WAAudioBuffer buffer);
bool waConvolverNodeGetNormalize(WAAudioNode node);
void waConvolverNodeSetNormalize(WAAudioNode node, bool value);

/* ---- WaveShaperNode ---- */
/* curve = ...: `count` values (2 or more), once. */
void waWaveShaperNodeSetCurve(WAAudioNode node, const float *curve, size_t count);
WAOverSampleType waWaveShaperNodeGetOversample(WAAudioNode node);
void waWaveShaperNodeSetOversample(WAAudioNode node, WAOverSampleType value);

/* ---- AnalyserNode ---- */
uint32_t waAnalyserNodeGetFftSize(WAAudioNode node);
void waAnalyserNodeSetFftSize(WAAudioNode node, uint32_t value);
uint32_t waAnalyserNodeGetFrequencyBinCount(WAAudioNode node);
double waAnalyserNodeGetMinDecibels(WAAudioNode node);
void waAnalyserNodeSetMinDecibels(WAAudioNode node, double value);
double waAnalyserNodeGetMaxDecibels(WAAudioNode node);
void waAnalyserNodeSetMaxDecibels(WAAudioNode node, double value);
double waAnalyserNodeGetSmoothingTimeConstant(WAAudioNode node);
void waAnalyserNodeSetSmoothingTimeConstant(WAAudioNode node, double value);
/* The four arrays' lengths are in `count`. */
void waAnalyserNodeGetFloatFrequencyData(WAAudioNode node, float *array, size_t count);
void waAnalyserNodeGetByteFrequencyData(WAAudioNode node, uint8_t *array, size_t count);
void waAnalyserNodeGetFloatTimeDomainData(WAAudioNode node, float *array, size_t count);
void waAnalyserNodeGetByteTimeDomainData(WAAudioNode node, uint8_t *array, size_t count);

/* ---- AudioListener ---- */
WAAudioParam waAudioListenerGetPositionX(WAAudioListener listener);
WAAudioParam waAudioListenerGetPositionY(WAAudioListener listener);
WAAudioParam waAudioListenerGetPositionZ(WAAudioListener listener);
WAAudioParam waAudioListenerGetForwardX(WAAudioListener listener);
WAAudioParam waAudioListenerGetForwardY(WAAudioListener listener);
WAAudioParam waAudioListenerGetForwardZ(WAAudioListener listener);
WAAudioParam waAudioListenerGetUpX(WAAudioListener listener);
WAAudioParam waAudioListenerGetUpY(WAAudioListener listener);
WAAudioParam waAudioListenerGetUpZ(WAAudioListener listener);

/* ---- AudioBuffer ---- */
float waAudioBufferGetSampleRate(WAAudioBuffer buffer);
uint32_t waAudioBufferGetLength(WAAudioBuffer buffer);
double waAudioBufferGetDuration(WAAudioBuffer buffer);
uint32_t waAudioBufferGetNumberOfChannels(WAAudioBuffer buffer);
/* copyFromChannel(destination, channelNumber, bufferOffset) and
   copyToChannel(source, channelNumber, bufferOffset): the array's length is
   in `count`. */
void waAudioBufferCopyFromChannel(WAAudioBuffer buffer, float *destination, size_t count, uint32_t channelNumber, uint32_t bufferOffset);
void waAudioBufferCopyToChannel(WAAudioBuffer buffer, const float *source, size_t count, uint32_t channelNumber, uint32_t bufferOffset);

/* ---- AudioWorkletNode ---- */
/* With no JavaScript there is no module to add and no processor to register:
 * the processor is a C function, and it runs on a thread of the game's own
 * that the node starts (not the thread `main` and the frames run on). What
 * it shares with the rest of the game it shares as threads do.
 *
 * AudioWorkletProcessor.process(inputs, outputs): called for every render
 * quantum of 128 frames. `inputs` is 128 floats for each channel of each
 * input, and `outputs`, all zeros, the same for each output, to be written:
 * channel c of input i is at inputs + (i * channelCount + c) * 128, and of
 * output o at outputs + (o * outputChannelCount + c) * 128. Returns whether
 * to go on (false: the node is silent from then). What it writes is heard a
 * few quanta later, and a processor too slow to keep up is heard as gaps.
 * The node has no AudioParams of its own. */
typedef struct WAAudioWorkletGlobalScope {
    uint64_t currentFrame;
    double currentTime;
    float sampleRate;
} WAAudioWorkletGlobalScope;
typedef bool (*WAAudioWorkletProcessCallback)(const float *inputs, float *outputs, const WAAudioWorkletGlobalScope *scope,
                                              void *userdata);
/* AudioWorkletNodeOptions. Every input is mixed to `channelCount` channels,
 * and every output has `outputChannelCount`: at most 8 inputs and 8 outputs
 * (not none of both), of 32 channels together each. */
typedef struct WAAudioWorkletNodeOptions {
    uint32_t numberOfInputs, numberOfOutputs; /* 1 and 1, in JavaScript */
    uint32_t channelCount, outputChannelCount;
} WAAudioWorkletNodeOptions;
/* new AudioWorkletNode(context, name, options). NULL options are one input
 * and one output of two channels. */
WAAudioNode waAudioWorkletNodeCreate(WAAudioContext context, const WAAudioWorkletNodeOptions *options,
                                     WAAudioWorkletProcessCallback process, void *userdata);

#ifdef __cplusplus
}
#endif
#endif
