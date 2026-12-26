/* Written from audio/src/calls.rs (ZEUS_BLESS=1 cargo test): do not edit.
   Every function of webaudio.h that only hands its arguments to the
   console's sound. The others are in webaudio.c. */
#include <webaudio.h>
#include "webaudio_calls.h"

void waRelease(void *object) {
    uint64_t a[] = { (uint64_t)(uintptr_t)object };
    __audio_call(WA_CALL_RELEASE, a, 1);
}

WAAudioContext waAudioContextCreate(void) {
    return (WAAudioContext)(uintptr_t)__audio_call(WA_CALL_AUDIO_CONTEXT_CREATE, 0, 0);
}

void waAudioContextClose(WAAudioContext context) {
    uint64_t a[] = { (uint64_t)(uintptr_t)context };
    __audio_call(WA_CALL_AUDIO_CONTEXT_CLOSE, a, 1);
}

void waAudioContextSuspend(WAAudioContext context) {
    uint64_t a[] = { (uint64_t)(uintptr_t)context };
    __audio_call(WA_CALL_AUDIO_CONTEXT_SUSPEND, a, 1);
}

void waAudioContextResume(WAAudioContext context) {
    uint64_t a[] = { (uint64_t)(uintptr_t)context };
    __audio_call(WA_CALL_AUDIO_CONTEXT_RESUME, a, 1);
}

double waAudioContextGetBaseLatency(WAAudioContext context) {
    uint64_t a[] = { (uint64_t)(uintptr_t)context };
    return __wa_to_f64(__audio_call(WA_CALL_AUDIO_CONTEXT_GET_BASE_LATENCY, a, 1));
}

WAAudioNode waBaseAudioContextGetDestination(WAAudioContext context) {
    uint64_t a[] = { (uint64_t)(uintptr_t)context };
    return (WAAudioNode)(uintptr_t)__audio_call(WA_CALL_BASE_AUDIO_CONTEXT_GET_DESTINATION, a, 1);
}

WAAudioListener waBaseAudioContextGetListener(WAAudioContext context) {
    uint64_t a[] = { (uint64_t)(uintptr_t)context };
    return (WAAudioListener)(uintptr_t)__audio_call(WA_CALL_BASE_AUDIO_CONTEXT_GET_LISTENER, a, 1);
}

float waBaseAudioContextGetSampleRate(WAAudioContext context) {
    uint64_t a[] = { (uint64_t)(uintptr_t)context };
    return __wa_to_f32(__audio_call(WA_CALL_BASE_AUDIO_CONTEXT_GET_SAMPLE_RATE, a, 1));
}

double waBaseAudioContextGetCurrentTime(WAAudioContext context) {
    uint64_t a[] = { (uint64_t)(uintptr_t)context };
    return __wa_to_f64(__audio_call(WA_CALL_BASE_AUDIO_CONTEXT_GET_CURRENT_TIME, a, 1));
}

WAAudioContextState waBaseAudioContextGetState(WAAudioContext context) {
    uint64_t a[] = { (uint64_t)(uintptr_t)context };
    return (WAAudioContextState)__audio_call(WA_CALL_BASE_AUDIO_CONTEXT_GET_STATE, a, 1);
}

WAAudioBuffer waBaseAudioContextCreateBuffer(WAAudioContext context, uint32_t numberOfChannels, uint32_t length, float sampleRate) {
    uint64_t a[] = { (uint64_t)(uintptr_t)context, (uint64_t)numberOfChannels, (uint64_t)length, __wa_f32(sampleRate) };
    return (WAAudioBuffer)(uintptr_t)__audio_call(WA_CALL_BASE_AUDIO_CONTEXT_CREATE_BUFFER, a, 4);
}

WAAudioBuffer waBaseAudioContextDecodeAudioData(WAAudioContext context, const void *audioData, size_t byteLength) {
    uint64_t a[] = { (uint64_t)(uintptr_t)context, (uint64_t)(uintptr_t)audioData, (uint64_t)byteLength };
    return (WAAudioBuffer)(uintptr_t)__audio_call(WA_CALL_BASE_AUDIO_CONTEXT_DECODE_AUDIO_DATA, a, 3);
}

WAPeriodicWave waBaseAudioContextCreatePeriodicWave(WAAudioContext context, const float *real, const float *imag, size_t count, bool disableNormalization) {
    uint64_t a[] = { (uint64_t)(uintptr_t)context, (uint64_t)(uintptr_t)real, (uint64_t)(uintptr_t)imag, (uint64_t)count, (uint64_t)disableNormalization };
    return (WAPeriodicWave)(uintptr_t)__audio_call(WA_CALL_BASE_AUDIO_CONTEXT_CREATE_PERIODIC_WAVE, a, 5);
}

WAAudioNode waBaseAudioContextCreateAnalyser(WAAudioContext context) {
    uint64_t a[] = { (uint64_t)(uintptr_t)context };
    return (WAAudioNode)(uintptr_t)__audio_call(WA_CALL_BASE_AUDIO_CONTEXT_CREATE_ANALYSER, a, 1);
}

WAAudioNode waBaseAudioContextCreateBiquadFilter(WAAudioContext context) {
    uint64_t a[] = { (uint64_t)(uintptr_t)context };
    return (WAAudioNode)(uintptr_t)__audio_call(WA_CALL_BASE_AUDIO_CONTEXT_CREATE_BIQUAD_FILTER, a, 1);
}

WAAudioNode waBaseAudioContextCreateBufferSource(WAAudioContext context) {
    uint64_t a[] = { (uint64_t)(uintptr_t)context };
    return (WAAudioNode)(uintptr_t)__audio_call(WA_CALL_BASE_AUDIO_CONTEXT_CREATE_BUFFER_SOURCE, a, 1);
}

WAAudioNode waBaseAudioContextCreateChannelMerger(WAAudioContext context, uint32_t numberOfInputs) {
    uint64_t a[] = { (uint64_t)(uintptr_t)context, (uint64_t)numberOfInputs };
    return (WAAudioNode)(uintptr_t)__audio_call(WA_CALL_BASE_AUDIO_CONTEXT_CREATE_CHANNEL_MERGER, a, 2);
}

WAAudioNode waBaseAudioContextCreateChannelSplitter(WAAudioContext context, uint32_t numberOfOutputs) {
    uint64_t a[] = { (uint64_t)(uintptr_t)context, (uint64_t)numberOfOutputs };
    return (WAAudioNode)(uintptr_t)__audio_call(WA_CALL_BASE_AUDIO_CONTEXT_CREATE_CHANNEL_SPLITTER, a, 2);
}

WAAudioNode waBaseAudioContextCreateConstantSource(WAAudioContext context) {
    uint64_t a[] = { (uint64_t)(uintptr_t)context };
    return (WAAudioNode)(uintptr_t)__audio_call(WA_CALL_BASE_AUDIO_CONTEXT_CREATE_CONSTANT_SOURCE, a, 1);
}

WAAudioNode waBaseAudioContextCreateConvolver(WAAudioContext context) {
    uint64_t a[] = { (uint64_t)(uintptr_t)context };
    return (WAAudioNode)(uintptr_t)__audio_call(WA_CALL_BASE_AUDIO_CONTEXT_CREATE_CONVOLVER, a, 1);
}

WAAudioNode waBaseAudioContextCreateDelay(WAAudioContext context, double maxDelayTime) {
    uint64_t a[] = { (uint64_t)(uintptr_t)context, __wa_f64(maxDelayTime) };
    return (WAAudioNode)(uintptr_t)__audio_call(WA_CALL_BASE_AUDIO_CONTEXT_CREATE_DELAY, a, 2);
}

WAAudioNode waBaseAudioContextCreateDynamicsCompressor(WAAudioContext context) {
    uint64_t a[] = { (uint64_t)(uintptr_t)context };
    return (WAAudioNode)(uintptr_t)__audio_call(WA_CALL_BASE_AUDIO_CONTEXT_CREATE_DYNAMICS_COMPRESSOR, a, 1);
}

WAAudioNode waBaseAudioContextCreateGain(WAAudioContext context) {
    uint64_t a[] = { (uint64_t)(uintptr_t)context };
    return (WAAudioNode)(uintptr_t)__audio_call(WA_CALL_BASE_AUDIO_CONTEXT_CREATE_GAIN, a, 1);
}

WAAudioNode waBaseAudioContextCreateIIRFilter(WAAudioContext context, const double *feedforward, size_t feedforwardCount, const double *feedback, size_t feedbackCount) {
    uint64_t a[] = { (uint64_t)(uintptr_t)context, (uint64_t)(uintptr_t)feedforward, (uint64_t)feedforwardCount, (uint64_t)(uintptr_t)feedback, (uint64_t)feedbackCount };
    return (WAAudioNode)(uintptr_t)__audio_call(WA_CALL_BASE_AUDIO_CONTEXT_CREATE_IIR_FILTER, a, 5);
}

WAAudioNode waBaseAudioContextCreateOscillator(WAAudioContext context) {
    uint64_t a[] = { (uint64_t)(uintptr_t)context };
    return (WAAudioNode)(uintptr_t)__audio_call(WA_CALL_BASE_AUDIO_CONTEXT_CREATE_OSCILLATOR, a, 1);
}

WAAudioNode waBaseAudioContextCreatePanner(WAAudioContext context) {
    uint64_t a[] = { (uint64_t)(uintptr_t)context };
    return (WAAudioNode)(uintptr_t)__audio_call(WA_CALL_BASE_AUDIO_CONTEXT_CREATE_PANNER, a, 1);
}

WAAudioNode waBaseAudioContextCreateStereoPanner(WAAudioContext context) {
    uint64_t a[] = { (uint64_t)(uintptr_t)context };
    return (WAAudioNode)(uintptr_t)__audio_call(WA_CALL_BASE_AUDIO_CONTEXT_CREATE_STEREO_PANNER, a, 1);
}

WAAudioNode waBaseAudioContextCreateWaveShaper(WAAudioContext context) {
    uint64_t a[] = { (uint64_t)(uintptr_t)context };
    return (WAAudioNode)(uintptr_t)__audio_call(WA_CALL_BASE_AUDIO_CONTEXT_CREATE_WAVE_SHAPER, a, 1);
}

void waAudioNodeConnect(WAAudioNode node, WAAudioNode destination, uint32_t output, uint32_t input) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)(uintptr_t)destination, (uint64_t)output, (uint64_t)input };
    __audio_call(WA_CALL_AUDIO_NODE_CONNECT, a, 4);
}

void waAudioNodeConnectParam(WAAudioNode node, WAAudioParam destination, uint32_t output) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)(uintptr_t)destination, (uint64_t)output };
    __audio_call(WA_CALL_AUDIO_NODE_CONNECT_PARAM, a, 3);
}

void waAudioNodeDisconnect(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    __audio_call(WA_CALL_AUDIO_NODE_DISCONNECT, a, 1);
}

void waAudioNodeDisconnectOutput(WAAudioNode node, uint32_t output) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)output };
    __audio_call(WA_CALL_AUDIO_NODE_DISCONNECT_OUTPUT, a, 2);
}

void waAudioNodeDisconnectNode(WAAudioNode node, WAAudioNode destination) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)(uintptr_t)destination };
    __audio_call(WA_CALL_AUDIO_NODE_DISCONNECT_NODE, a, 2);
}

void waAudioNodeDisconnectNodeOutput(WAAudioNode node, WAAudioNode destination, uint32_t output) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)(uintptr_t)destination, (uint64_t)output };
    __audio_call(WA_CALL_AUDIO_NODE_DISCONNECT_NODE_OUTPUT, a, 3);
}

void waAudioNodeDisconnectNodeOutputInput(WAAudioNode node, WAAudioNode destination, uint32_t output, uint32_t input) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)(uintptr_t)destination, (uint64_t)output, (uint64_t)input };
    __audio_call(WA_CALL_AUDIO_NODE_DISCONNECT_NODE_OUTPUT_INPUT, a, 4);
}

uint32_t waAudioNodeGetNumberOfInputs(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (uint32_t)__audio_call(WA_CALL_AUDIO_NODE_GET_NUMBER_OF_INPUTS, a, 1);
}

uint32_t waAudioNodeGetNumberOfOutputs(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (uint32_t)__audio_call(WA_CALL_AUDIO_NODE_GET_NUMBER_OF_OUTPUTS, a, 1);
}

uint32_t waAudioNodeGetChannelCount(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (uint32_t)__audio_call(WA_CALL_AUDIO_NODE_GET_CHANNEL_COUNT, a, 1);
}

void waAudioNodeSetChannelCount(WAAudioNode node, uint32_t value) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)value };
    __audio_call(WA_CALL_AUDIO_NODE_SET_CHANNEL_COUNT, a, 2);
}

WAChannelCountMode waAudioNodeGetChannelCountMode(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAChannelCountMode)__audio_call(WA_CALL_AUDIO_NODE_GET_CHANNEL_COUNT_MODE, a, 1);
}

void waAudioNodeSetChannelCountMode(WAAudioNode node, WAChannelCountMode value) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)value };
    __audio_call(WA_CALL_AUDIO_NODE_SET_CHANNEL_COUNT_MODE, a, 2);
}

WAChannelInterpretation waAudioNodeGetChannelInterpretation(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAChannelInterpretation)__audio_call(WA_CALL_AUDIO_NODE_GET_CHANNEL_INTERPRETATION, a, 1);
}

void waAudioNodeSetChannelInterpretation(WAAudioNode node, WAChannelInterpretation value) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)value };
    __audio_call(WA_CALL_AUDIO_NODE_SET_CHANNEL_INTERPRETATION, a, 2);
}

uint32_t waAudioDestinationNodeGetMaxChannelCount(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (uint32_t)__audio_call(WA_CALL_AUDIO_DESTINATION_NODE_GET_MAX_CHANNEL_COUNT, a, 1);
}

float waAudioParamGetValue(WAAudioParam param) {
    uint64_t a[] = { (uint64_t)(uintptr_t)param };
    return __wa_to_f32(__audio_call(WA_CALL_AUDIO_PARAM_GET_VALUE, a, 1));
}

void waAudioParamSetValue(WAAudioParam param, float value) {
    uint64_t a[] = { (uint64_t)(uintptr_t)param, __wa_f32(value) };
    __audio_call(WA_CALL_AUDIO_PARAM_SET_VALUE, a, 2);
}

float waAudioParamGetDefaultValue(WAAudioParam param) {
    uint64_t a[] = { (uint64_t)(uintptr_t)param };
    return __wa_to_f32(__audio_call(WA_CALL_AUDIO_PARAM_GET_DEFAULT_VALUE, a, 1));
}

float waAudioParamGetMinValue(WAAudioParam param) {
    uint64_t a[] = { (uint64_t)(uintptr_t)param };
    return __wa_to_f32(__audio_call(WA_CALL_AUDIO_PARAM_GET_MIN_VALUE, a, 1));
}

float waAudioParamGetMaxValue(WAAudioParam param) {
    uint64_t a[] = { (uint64_t)(uintptr_t)param };
    return __wa_to_f32(__audio_call(WA_CALL_AUDIO_PARAM_GET_MAX_VALUE, a, 1));
}

WAAutomationRate waAudioParamGetAutomationRate(WAAudioParam param) {
    uint64_t a[] = { (uint64_t)(uintptr_t)param };
    return (WAAutomationRate)__audio_call(WA_CALL_AUDIO_PARAM_GET_AUTOMATION_RATE, a, 1);
}

void waAudioParamSetAutomationRate(WAAudioParam param, WAAutomationRate value) {
    uint64_t a[] = { (uint64_t)(uintptr_t)param, (uint64_t)value };
    __audio_call(WA_CALL_AUDIO_PARAM_SET_AUTOMATION_RATE, a, 2);
}

void waAudioParamSetValueAtTime(WAAudioParam param, float value, double startTime) {
    uint64_t a[] = { (uint64_t)(uintptr_t)param, __wa_f32(value), __wa_f64(startTime) };
    __audio_call(WA_CALL_AUDIO_PARAM_SET_VALUE_AT_TIME, a, 3);
}

void waAudioParamLinearRampToValueAtTime(WAAudioParam param, float value, double endTime) {
    uint64_t a[] = { (uint64_t)(uintptr_t)param, __wa_f32(value), __wa_f64(endTime) };
    __audio_call(WA_CALL_AUDIO_PARAM_LINEAR_RAMP_TO_VALUE_AT_TIME, a, 3);
}

void waAudioParamExponentialRampToValueAtTime(WAAudioParam param, float value, double endTime) {
    uint64_t a[] = { (uint64_t)(uintptr_t)param, __wa_f32(value), __wa_f64(endTime) };
    __audio_call(WA_CALL_AUDIO_PARAM_EXPONENTIAL_RAMP_TO_VALUE_AT_TIME, a, 3);
}

void waAudioParamSetTargetAtTime(WAAudioParam param, float target, double startTime, double timeConstant) {
    uint64_t a[] = { (uint64_t)(uintptr_t)param, __wa_f32(target), __wa_f64(startTime), __wa_f64(timeConstant) };
    __audio_call(WA_CALL_AUDIO_PARAM_SET_TARGET_AT_TIME, a, 4);
}

void waAudioParamSetValueCurveAtTime(WAAudioParam param, const float *values, size_t count, double startTime, double duration) {
    uint64_t a[] = { (uint64_t)(uintptr_t)param, (uint64_t)(uintptr_t)values, (uint64_t)count, __wa_f64(startTime), __wa_f64(duration) };
    __audio_call(WA_CALL_AUDIO_PARAM_SET_VALUE_CURVE_AT_TIME, a, 5);
}

void waAudioParamCancelScheduledValues(WAAudioParam param, double cancelTime) {
    uint64_t a[] = { (uint64_t)(uintptr_t)param, __wa_f64(cancelTime) };
    __audio_call(WA_CALL_AUDIO_PARAM_CANCEL_SCHEDULED_VALUES, a, 2);
}

void waAudioParamCancelAndHoldAtTime(WAAudioParam param, double cancelTime) {
    uint64_t a[] = { (uint64_t)(uintptr_t)param, __wa_f64(cancelTime) };
    __audio_call(WA_CALL_AUDIO_PARAM_CANCEL_AND_HOLD_AT_TIME, a, 2);
}

void waAudioScheduledSourceNodeStart(WAAudioNode node, double when) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, __wa_f64(when) };
    __audio_call(WA_CALL_AUDIO_SCHEDULED_SOURCE_NODE_START, a, 2);
}

void waAudioScheduledSourceNodeStop(WAAudioNode node, double when) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, __wa_f64(when) };
    __audio_call(WA_CALL_AUDIO_SCHEDULED_SOURCE_NODE_STOP, a, 2);
}

void waAudioBufferSourceNodeSetBuffer(WAAudioNode node, WAAudioBuffer buffer) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)(uintptr_t)buffer };
    __audio_call(WA_CALL_AUDIO_BUFFER_SOURCE_NODE_SET_BUFFER, a, 2);
}

WAAudioParam waAudioBufferSourceNodeGetPlaybackRate(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_AUDIO_BUFFER_SOURCE_NODE_GET_PLAYBACK_RATE, a, 1);
}

WAAudioParam waAudioBufferSourceNodeGetDetune(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_AUDIO_BUFFER_SOURCE_NODE_GET_DETUNE, a, 1);
}

bool waAudioBufferSourceNodeGetLoop(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (bool)__audio_call(WA_CALL_AUDIO_BUFFER_SOURCE_NODE_GET_LOOP, a, 1);
}

void waAudioBufferSourceNodeSetLoop(WAAudioNode node, bool value) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)value };
    __audio_call(WA_CALL_AUDIO_BUFFER_SOURCE_NODE_SET_LOOP, a, 2);
}

double waAudioBufferSourceNodeGetLoopStart(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return __wa_to_f64(__audio_call(WA_CALL_AUDIO_BUFFER_SOURCE_NODE_GET_LOOP_START, a, 1));
}

void waAudioBufferSourceNodeSetLoopStart(WAAudioNode node, double value) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, __wa_f64(value) };
    __audio_call(WA_CALL_AUDIO_BUFFER_SOURCE_NODE_SET_LOOP_START, a, 2);
}

double waAudioBufferSourceNodeGetLoopEnd(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return __wa_to_f64(__audio_call(WA_CALL_AUDIO_BUFFER_SOURCE_NODE_GET_LOOP_END, a, 1));
}

void waAudioBufferSourceNodeSetLoopEnd(WAAudioNode node, double value) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, __wa_f64(value) };
    __audio_call(WA_CALL_AUDIO_BUFFER_SOURCE_NODE_SET_LOOP_END, a, 2);
}

void waAudioBufferSourceNodeStartWithOffset(WAAudioNode node, double when, double offset) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, __wa_f64(when), __wa_f64(offset) };
    __audio_call(WA_CALL_AUDIO_BUFFER_SOURCE_NODE_START_WITH_OFFSET, a, 3);
}

void waAudioBufferSourceNodeStartWithOffsetAndDuration(WAAudioNode node, double when, double offset, double duration) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, __wa_f64(when), __wa_f64(offset), __wa_f64(duration) };
    __audio_call(WA_CALL_AUDIO_BUFFER_SOURCE_NODE_START_WITH_OFFSET_AND_DURATION, a, 4);
}

WAAudioParam waConstantSourceNodeGetOffset(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_CONSTANT_SOURCE_NODE_GET_OFFSET, a, 1);
}

WAAudioParam waGainNodeGetGain(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_GAIN_NODE_GET_GAIN, a, 1);
}

WAAudioParam waOscillatorNodeGetFrequency(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_OSCILLATOR_NODE_GET_FREQUENCY, a, 1);
}

WAAudioParam waOscillatorNodeGetDetune(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_OSCILLATOR_NODE_GET_DETUNE, a, 1);
}

WAOscillatorType waOscillatorNodeGetType(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAOscillatorType)__audio_call(WA_CALL_OSCILLATOR_NODE_GET_TYPE, a, 1);
}

void waOscillatorNodeSetType(WAAudioNode node, WAOscillatorType value) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)value };
    __audio_call(WA_CALL_OSCILLATOR_NODE_SET_TYPE, a, 2);
}

void waOscillatorNodeSetPeriodicWave(WAAudioNode node, WAPeriodicWave wave) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)(uintptr_t)wave };
    __audio_call(WA_CALL_OSCILLATOR_NODE_SET_PERIODIC_WAVE, a, 2);
}

WAAudioParam waStereoPannerNodeGetPan(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_STEREO_PANNER_NODE_GET_PAN, a, 1);
}

WAAudioParam waDelayNodeGetDelayTime(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_DELAY_NODE_GET_DELAY_TIME, a, 1);
}

WAAudioParam waBiquadFilterNodeGetFrequency(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_BIQUAD_FILTER_NODE_GET_FREQUENCY, a, 1);
}

WAAudioParam waBiquadFilterNodeGetDetune(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_BIQUAD_FILTER_NODE_GET_DETUNE, a, 1);
}

WAAudioParam waBiquadFilterNodeGetQ(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_BIQUAD_FILTER_NODE_GET_Q, a, 1);
}

WAAudioParam waBiquadFilterNodeGetGain(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_BIQUAD_FILTER_NODE_GET_GAIN, a, 1);
}

WABiquadFilterType waBiquadFilterNodeGetType(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WABiquadFilterType)__audio_call(WA_CALL_BIQUAD_FILTER_NODE_GET_TYPE, a, 1);
}

void waBiquadFilterNodeSetType(WAAudioNode node, WABiquadFilterType value) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)value };
    __audio_call(WA_CALL_BIQUAD_FILTER_NODE_SET_TYPE, a, 2);
}

void waBiquadFilterNodeGetFrequencyResponse(WAAudioNode node, const float *frequencyHz, float *magResponse, float *phaseResponse, size_t count) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)(uintptr_t)frequencyHz, (uint64_t)(uintptr_t)magResponse, (uint64_t)(uintptr_t)phaseResponse, (uint64_t)count };
    __audio_call(WA_CALL_BIQUAD_FILTER_NODE_GET_FREQUENCY_RESPONSE, a, 5);
}

void waIIRFilterNodeGetFrequencyResponse(WAAudioNode node, const float *frequencyHz, float *magResponse, float *phaseResponse, size_t count) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)(uintptr_t)frequencyHz, (uint64_t)(uintptr_t)magResponse, (uint64_t)(uintptr_t)phaseResponse, (uint64_t)count };
    __audio_call(WA_CALL_IIR_FILTER_NODE_GET_FREQUENCY_RESPONSE, a, 5);
}

WAAudioParam waDynamicsCompressorNodeGetThreshold(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_DYNAMICS_COMPRESSOR_NODE_GET_THRESHOLD, a, 1);
}

WAAudioParam waDynamicsCompressorNodeGetKnee(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_DYNAMICS_COMPRESSOR_NODE_GET_KNEE, a, 1);
}

WAAudioParam waDynamicsCompressorNodeGetRatio(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_DYNAMICS_COMPRESSOR_NODE_GET_RATIO, a, 1);
}

WAAudioParam waDynamicsCompressorNodeGetAttack(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_DYNAMICS_COMPRESSOR_NODE_GET_ATTACK, a, 1);
}

WAAudioParam waDynamicsCompressorNodeGetRelease(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_DYNAMICS_COMPRESSOR_NODE_GET_RELEASE, a, 1);
}

float waDynamicsCompressorNodeGetReduction(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return __wa_to_f32(__audio_call(WA_CALL_DYNAMICS_COMPRESSOR_NODE_GET_REDUCTION, a, 1));
}

WAAudioParam waPannerNodeGetPositionX(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_PANNER_NODE_GET_POSITION_X, a, 1);
}

WAAudioParam waPannerNodeGetPositionY(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_PANNER_NODE_GET_POSITION_Y, a, 1);
}

WAAudioParam waPannerNodeGetPositionZ(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_PANNER_NODE_GET_POSITION_Z, a, 1);
}

WAAudioParam waPannerNodeGetOrientationX(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_PANNER_NODE_GET_ORIENTATION_X, a, 1);
}

WAAudioParam waPannerNodeGetOrientationY(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_PANNER_NODE_GET_ORIENTATION_Y, a, 1);
}

WAAudioParam waPannerNodeGetOrientationZ(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_PANNER_NODE_GET_ORIENTATION_Z, a, 1);
}

WAPanningModelType waPannerNodeGetPanningModel(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAPanningModelType)__audio_call(WA_CALL_PANNER_NODE_GET_PANNING_MODEL, a, 1);
}

void waPannerNodeSetPanningModel(WAAudioNode node, WAPanningModelType value) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)value };
    __audio_call(WA_CALL_PANNER_NODE_SET_PANNING_MODEL, a, 2);
}

WADistanceModelType waPannerNodeGetDistanceModel(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WADistanceModelType)__audio_call(WA_CALL_PANNER_NODE_GET_DISTANCE_MODEL, a, 1);
}

void waPannerNodeSetDistanceModel(WAAudioNode node, WADistanceModelType value) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)value };
    __audio_call(WA_CALL_PANNER_NODE_SET_DISTANCE_MODEL, a, 2);
}

double waPannerNodeGetRefDistance(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return __wa_to_f64(__audio_call(WA_CALL_PANNER_NODE_GET_REF_DISTANCE, a, 1));
}

void waPannerNodeSetRefDistance(WAAudioNode node, double value) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, __wa_f64(value) };
    __audio_call(WA_CALL_PANNER_NODE_SET_REF_DISTANCE, a, 2);
}

double waPannerNodeGetMaxDistance(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return __wa_to_f64(__audio_call(WA_CALL_PANNER_NODE_GET_MAX_DISTANCE, a, 1));
}

void waPannerNodeSetMaxDistance(WAAudioNode node, double value) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, __wa_f64(value) };
    __audio_call(WA_CALL_PANNER_NODE_SET_MAX_DISTANCE, a, 2);
}

double waPannerNodeGetRolloffFactor(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return __wa_to_f64(__audio_call(WA_CALL_PANNER_NODE_GET_ROLLOFF_FACTOR, a, 1));
}

void waPannerNodeSetRolloffFactor(WAAudioNode node, double value) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, __wa_f64(value) };
    __audio_call(WA_CALL_PANNER_NODE_SET_ROLLOFF_FACTOR, a, 2);
}

double waPannerNodeGetConeInnerAngle(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return __wa_to_f64(__audio_call(WA_CALL_PANNER_NODE_GET_CONE_INNER_ANGLE, a, 1));
}

void waPannerNodeSetConeInnerAngle(WAAudioNode node, double value) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, __wa_f64(value) };
    __audio_call(WA_CALL_PANNER_NODE_SET_CONE_INNER_ANGLE, a, 2);
}

double waPannerNodeGetConeOuterAngle(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return __wa_to_f64(__audio_call(WA_CALL_PANNER_NODE_GET_CONE_OUTER_ANGLE, a, 1));
}

void waPannerNodeSetConeOuterAngle(WAAudioNode node, double value) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, __wa_f64(value) };
    __audio_call(WA_CALL_PANNER_NODE_SET_CONE_OUTER_ANGLE, a, 2);
}

double waPannerNodeGetConeOuterGain(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return __wa_to_f64(__audio_call(WA_CALL_PANNER_NODE_GET_CONE_OUTER_GAIN, a, 1));
}

void waPannerNodeSetConeOuterGain(WAAudioNode node, double value) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, __wa_f64(value) };
    __audio_call(WA_CALL_PANNER_NODE_SET_CONE_OUTER_GAIN, a, 2);
}

void waConvolverNodeSetBuffer(WAAudioNode node, WAAudioBuffer buffer) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)(uintptr_t)buffer };
    __audio_call(WA_CALL_CONVOLVER_NODE_SET_BUFFER, a, 2);
}

bool waConvolverNodeGetNormalize(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (bool)__audio_call(WA_CALL_CONVOLVER_NODE_GET_NORMALIZE, a, 1);
}

void waConvolverNodeSetNormalize(WAAudioNode node, bool value) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)value };
    __audio_call(WA_CALL_CONVOLVER_NODE_SET_NORMALIZE, a, 2);
}

void waWaveShaperNodeSetCurve(WAAudioNode node, const float *curve, size_t count) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)(uintptr_t)curve, (uint64_t)count };
    __audio_call(WA_CALL_WAVE_SHAPER_NODE_SET_CURVE, a, 3);
}

WAOverSampleType waWaveShaperNodeGetOversample(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (WAOverSampleType)__audio_call(WA_CALL_WAVE_SHAPER_NODE_GET_OVERSAMPLE, a, 1);
}

void waWaveShaperNodeSetOversample(WAAudioNode node, WAOverSampleType value) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)value };
    __audio_call(WA_CALL_WAVE_SHAPER_NODE_SET_OVERSAMPLE, a, 2);
}

uint32_t waAnalyserNodeGetFftSize(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (uint32_t)__audio_call(WA_CALL_ANALYSER_NODE_GET_FFT_SIZE, a, 1);
}

void waAnalyserNodeSetFftSize(WAAudioNode node, uint32_t value) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)value };
    __audio_call(WA_CALL_ANALYSER_NODE_SET_FFT_SIZE, a, 2);
}

uint32_t waAnalyserNodeGetFrequencyBinCount(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return (uint32_t)__audio_call(WA_CALL_ANALYSER_NODE_GET_FREQUENCY_BIN_COUNT, a, 1);
}

double waAnalyserNodeGetMinDecibels(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return __wa_to_f64(__audio_call(WA_CALL_ANALYSER_NODE_GET_MIN_DECIBELS, a, 1));
}

void waAnalyserNodeSetMinDecibels(WAAudioNode node, double value) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, __wa_f64(value) };
    __audio_call(WA_CALL_ANALYSER_NODE_SET_MIN_DECIBELS, a, 2);
}

double waAnalyserNodeGetMaxDecibels(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return __wa_to_f64(__audio_call(WA_CALL_ANALYSER_NODE_GET_MAX_DECIBELS, a, 1));
}

void waAnalyserNodeSetMaxDecibels(WAAudioNode node, double value) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, __wa_f64(value) };
    __audio_call(WA_CALL_ANALYSER_NODE_SET_MAX_DECIBELS, a, 2);
}

double waAnalyserNodeGetSmoothingTimeConstant(WAAudioNode node) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node };
    return __wa_to_f64(__audio_call(WA_CALL_ANALYSER_NODE_GET_SMOOTHING_TIME_CONSTANT, a, 1));
}

void waAnalyserNodeSetSmoothingTimeConstant(WAAudioNode node, double value) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, __wa_f64(value) };
    __audio_call(WA_CALL_ANALYSER_NODE_SET_SMOOTHING_TIME_CONSTANT, a, 2);
}

void waAnalyserNodeGetFloatFrequencyData(WAAudioNode node, float *array, size_t count) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)(uintptr_t)array, (uint64_t)count };
    __audio_call(WA_CALL_ANALYSER_NODE_GET_FLOAT_FREQUENCY_DATA, a, 3);
}

void waAnalyserNodeGetByteFrequencyData(WAAudioNode node, uint8_t *array, size_t count) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)(uintptr_t)array, (uint64_t)count };
    __audio_call(WA_CALL_ANALYSER_NODE_GET_BYTE_FREQUENCY_DATA, a, 3);
}

void waAnalyserNodeGetFloatTimeDomainData(WAAudioNode node, float *array, size_t count) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)(uintptr_t)array, (uint64_t)count };
    __audio_call(WA_CALL_ANALYSER_NODE_GET_FLOAT_TIME_DOMAIN_DATA, a, 3);
}

void waAnalyserNodeGetByteTimeDomainData(WAAudioNode node, uint8_t *array, size_t count) {
    uint64_t a[] = { (uint64_t)(uintptr_t)node, (uint64_t)(uintptr_t)array, (uint64_t)count };
    __audio_call(WA_CALL_ANALYSER_NODE_GET_BYTE_TIME_DOMAIN_DATA, a, 3);
}

WAAudioParam waAudioListenerGetPositionX(WAAudioListener listener) {
    uint64_t a[] = { (uint64_t)(uintptr_t)listener };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_AUDIO_LISTENER_GET_POSITION_X, a, 1);
}

WAAudioParam waAudioListenerGetPositionY(WAAudioListener listener) {
    uint64_t a[] = { (uint64_t)(uintptr_t)listener };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_AUDIO_LISTENER_GET_POSITION_Y, a, 1);
}

WAAudioParam waAudioListenerGetPositionZ(WAAudioListener listener) {
    uint64_t a[] = { (uint64_t)(uintptr_t)listener };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_AUDIO_LISTENER_GET_POSITION_Z, a, 1);
}

WAAudioParam waAudioListenerGetForwardX(WAAudioListener listener) {
    uint64_t a[] = { (uint64_t)(uintptr_t)listener };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_AUDIO_LISTENER_GET_FORWARD_X, a, 1);
}

WAAudioParam waAudioListenerGetForwardY(WAAudioListener listener) {
    uint64_t a[] = { (uint64_t)(uintptr_t)listener };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_AUDIO_LISTENER_GET_FORWARD_Y, a, 1);
}

WAAudioParam waAudioListenerGetForwardZ(WAAudioListener listener) {
    uint64_t a[] = { (uint64_t)(uintptr_t)listener };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_AUDIO_LISTENER_GET_FORWARD_Z, a, 1);
}

WAAudioParam waAudioListenerGetUpX(WAAudioListener listener) {
    uint64_t a[] = { (uint64_t)(uintptr_t)listener };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_AUDIO_LISTENER_GET_UP_X, a, 1);
}

WAAudioParam waAudioListenerGetUpY(WAAudioListener listener) {
    uint64_t a[] = { (uint64_t)(uintptr_t)listener };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_AUDIO_LISTENER_GET_UP_Y, a, 1);
}

WAAudioParam waAudioListenerGetUpZ(WAAudioListener listener) {
    uint64_t a[] = { (uint64_t)(uintptr_t)listener };
    return (WAAudioParam)(uintptr_t)__audio_call(WA_CALL_AUDIO_LISTENER_GET_UP_Z, a, 1);
}

float waAudioBufferGetSampleRate(WAAudioBuffer buffer) {
    uint64_t a[] = { (uint64_t)(uintptr_t)buffer };
    return __wa_to_f32(__audio_call(WA_CALL_AUDIO_BUFFER_GET_SAMPLE_RATE, a, 1));
}

uint32_t waAudioBufferGetLength(WAAudioBuffer buffer) {
    uint64_t a[] = { (uint64_t)(uintptr_t)buffer };
    return (uint32_t)__audio_call(WA_CALL_AUDIO_BUFFER_GET_LENGTH, a, 1);
}

double waAudioBufferGetDuration(WAAudioBuffer buffer) {
    uint64_t a[] = { (uint64_t)(uintptr_t)buffer };
    return __wa_to_f64(__audio_call(WA_CALL_AUDIO_BUFFER_GET_DURATION, a, 1));
}

uint32_t waAudioBufferGetNumberOfChannels(WAAudioBuffer buffer) {
    uint64_t a[] = { (uint64_t)(uintptr_t)buffer };
    return (uint32_t)__audio_call(WA_CALL_AUDIO_BUFFER_GET_NUMBER_OF_CHANNELS, a, 1);
}

void waAudioBufferCopyFromChannel(WAAudioBuffer buffer, float *destination, size_t count, uint32_t channelNumber, uint32_t bufferOffset) {
    uint64_t a[] = { (uint64_t)(uintptr_t)buffer, (uint64_t)(uintptr_t)destination, (uint64_t)count, (uint64_t)channelNumber, (uint64_t)bufferOffset };
    __audio_call(WA_CALL_AUDIO_BUFFER_COPY_FROM_CHANNEL, a, 5);
}

void waAudioBufferCopyToChannel(WAAudioBuffer buffer, const float *source, size_t count, uint32_t channelNumber, uint32_t bufferOffset) {
    uint64_t a[] = { (uint64_t)(uintptr_t)buffer, (uint64_t)(uintptr_t)source, (uint64_t)count, (uint64_t)channelNumber, (uint64_t)bufferOffset };
    __audio_call(WA_CALL_AUDIO_BUFFER_COPY_TO_CHANNEL, a, 5);
}
