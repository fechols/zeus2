//! The functions of `webaudio.h`, by number: a function's number is its
//! place here. This table is the one source: `sdk/lib/webaudio_calls.h`
//! (the numbers) and `sdk/lib/webaudio_stubs.c` (the cartridge's side of
//! each call) are written from it by `ZEUS_BLESS=1 cargo test`, and
//! `cargo test` fails while they differ from it.
//!
//! A call's arguments are 64-bit words: an object is its handle (0 is
//! none), a `float` or a `double` its bits, a pointer an address in the
//! cartridge's memory. What it returns is one such word, 0 for nothing and
//! for a call refused.

/// What an argument or a result is (for the C side only: the engine reads
/// each word as it needs).
#[cfg(test)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Ty {
    Void,
    Context,
    Node,
    Param,
    Buffer,
    Listener,
    Wave,
    /// Any of the above.
    Object,
    F32,
    F64,
    U32,
    /// `size_t`: a count of what a pointer points to.
    Size,
    Bool,
    FloatsIn,
    FloatsOut,
    DoublesIn,
    BytesIn,
    BytesOut,
    /// `void *`, given back as it was.
    Userdata,
    State,
    CountMode,
    Interpretation,
    Rate,
    Oscillator,
    Biquad,
    PanningModel,
    DistanceModel,
    OverSample,
}

#[cfg(test)]
pub struct Call {
    /// `InterfaceMember`: the C function is `wa` + this.
    pub name: &'static str,
    pub args: &'static [(&'static str, Ty)],
    pub ret: Ty,
}

macro_rules! calls {
    ($($name:ident($($arg:ident: $ty:ident),*) -> $ret:ident;)*) => {
        #[repr(u32)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum F { $($name),* }
        const ALL: &[F] = &[$(F::$name),*];
        #[cfg(test)]
        pub const CALLS: &[Call] = &[$(Call { name: stringify!($name), args: &[$((stringify!($arg), Ty::$ty)),*], ret: Ty::$ret }),*];
    };
}

impl F {
    pub fn of(number: u32) -> Option<F> {
        ALL.get(number as usize).copied()
    }
}

/// Written by hand in `sdk/lib/webaudio.c`, not as stubs.
#[cfg(test)]
pub const BY_HAND: &[&str] = &["AudioScheduledSourceNodeSetOnEnded", "AudioWorkletNodeCreate", "WorkletWait", "Events",
    "BaseAudioContextDecodeAudioDataAsync", "DecodeResult"];

calls! {
    // ---- The library's own (no function of the header)
    // (node, inputs, outputs, currentFrame): hands in the quantum the
    // processor wrote at `outputs`, waits for the next, stores its inputs
    // and its frame, and returns 1; 0 once the node is gone.
    WorkletWait(node: Node, inputs: FloatsOut, outputs: FloatsIn, currentFrame: BytesOut) -> U32;
    // (to, room): up to `room` events stored, each a callback and its
    // userdata (64 bits each); returns how many.
    Events(to: BytesOut, room: Size) -> Size;
    // (context, numberOfInputs, numberOfOutputs, channelCount, outputChannelCount)
    AudioWorkletNodeCreate(context: Context, numberOfInputs: U32, numberOfOutputs: U32, channelCount: U32, outputChannelCount: U32) -> Node;
    // (node, callback, userdata)
    AudioScheduledSourceNodeSetOnEnded(node: Node, callback: Userdata, userdata: Userdata) -> Void;

    // ---- Objects
    Release(object: Object) -> Void;

    // ---- AudioContext, BaseAudioContext
    AudioContextCreate() -> Context;
    AudioContextClose(context: Context) -> Void;
    AudioContextSuspend(context: Context) -> Void;
    AudioContextResume(context: Context) -> Void;
    AudioContextGetBaseLatency(context: Context) -> F64;
    BaseAudioContextGetDestination(context: Context) -> Node;
    BaseAudioContextGetListener(context: Context) -> Listener;
    BaseAudioContextGetSampleRate(context: Context) -> F32;
    BaseAudioContextGetCurrentTime(context: Context) -> F64;
    BaseAudioContextGetState(context: Context) -> State;
    BaseAudioContextCreateBuffer(context: Context, numberOfChannels: U32, length: U32, sampleRate: F32) -> Buffer;
    BaseAudioContextDecodeAudioData(context: Context, audioData: BytesIn, byteLength: Size) -> Buffer;
    BaseAudioContextCreatePeriodicWave(context: Context, real: FloatsIn, imag: FloatsIn, count: Size, disableNormalization: Bool) -> Wave;
    BaseAudioContextCreateAnalyser(context: Context) -> Node;
    BaseAudioContextCreateBiquadFilter(context: Context) -> Node;
    BaseAudioContextCreateBufferSource(context: Context) -> Node;
    BaseAudioContextCreateChannelMerger(context: Context, numberOfInputs: U32) -> Node;
    BaseAudioContextCreateChannelSplitter(context: Context, numberOfOutputs: U32) -> Node;
    BaseAudioContextCreateConstantSource(context: Context) -> Node;
    BaseAudioContextCreateConvolver(context: Context) -> Node;
    BaseAudioContextCreateDelay(context: Context, maxDelayTime: F64) -> Node;
    BaseAudioContextCreateDynamicsCompressor(context: Context) -> Node;
    BaseAudioContextCreateGain(context: Context) -> Node;
    BaseAudioContextCreateIIRFilter(context: Context, feedforward: DoublesIn, feedforwardCount: Size, feedback: DoublesIn, feedbackCount: Size) -> Node;
    BaseAudioContextCreateOscillator(context: Context) -> Node;
    BaseAudioContextCreatePanner(context: Context) -> Node;
    BaseAudioContextCreateStereoPanner(context: Context) -> Node;
    BaseAudioContextCreateWaveShaper(context: Context) -> Node;

    // ---- AudioNode
    AudioNodeConnect(node: Node, destination: Node, output: U32, input: U32) -> Void;
    AudioNodeConnectParam(node: Node, destination: Param, output: U32) -> Void;
    AudioNodeDisconnect(node: Node) -> Void;
    AudioNodeDisconnectOutput(node: Node, output: U32) -> Void;
    AudioNodeDisconnectNode(node: Node, destination: Node) -> Void;
    AudioNodeDisconnectNodeOutput(node: Node, destination: Node, output: U32) -> Void;
    AudioNodeDisconnectNodeOutputInput(node: Node, destination: Node, output: U32, input: U32) -> Void;
    AudioNodeGetNumberOfInputs(node: Node) -> U32;
    AudioNodeGetNumberOfOutputs(node: Node) -> U32;
    AudioNodeGetChannelCount(node: Node) -> U32;
    AudioNodeSetChannelCount(node: Node, value: U32) -> Void;
    AudioNodeGetChannelCountMode(node: Node) -> CountMode;
    AudioNodeSetChannelCountMode(node: Node, value: CountMode) -> Void;
    AudioNodeGetChannelInterpretation(node: Node) -> Interpretation;
    AudioNodeSetChannelInterpretation(node: Node, value: Interpretation) -> Void;
    AudioDestinationNodeGetMaxChannelCount(node: Node) -> U32;

    // ---- AudioParam
    AudioParamGetValue(param: Param) -> F32;
    AudioParamSetValue(param: Param, value: F32) -> Void;
    AudioParamGetDefaultValue(param: Param) -> F32;
    AudioParamGetMinValue(param: Param) -> F32;
    AudioParamGetMaxValue(param: Param) -> F32;
    AudioParamGetAutomationRate(param: Param) -> Rate;
    AudioParamSetAutomationRate(param: Param, value: Rate) -> Void;
    AudioParamSetValueAtTime(param: Param, value: F32, startTime: F64) -> Void;
    AudioParamLinearRampToValueAtTime(param: Param, value: F32, endTime: F64) -> Void;
    AudioParamExponentialRampToValueAtTime(param: Param, value: F32, endTime: F64) -> Void;
    AudioParamSetTargetAtTime(param: Param, target: F32, startTime: F64, timeConstant: F64) -> Void;
    AudioParamSetValueCurveAtTime(param: Param, values: FloatsIn, count: Size, startTime: F64, duration: F64) -> Void;
    AudioParamCancelScheduledValues(param: Param, cancelTime: F64) -> Void;
    AudioParamCancelAndHoldAtTime(param: Param, cancelTime: F64) -> Void;

    // ---- AudioScheduledSourceNode
    AudioScheduledSourceNodeStart(node: Node, when: F64) -> Void;
    AudioScheduledSourceNodeStop(node: Node, when: F64) -> Void;

    // ---- AudioBufferSourceNode
    AudioBufferSourceNodeSetBuffer(node: Node, buffer: Buffer) -> Void;
    AudioBufferSourceNodeGetPlaybackRate(node: Node) -> Param;
    AudioBufferSourceNodeGetDetune(node: Node) -> Param;
    AudioBufferSourceNodeGetLoop(node: Node) -> Bool;
    AudioBufferSourceNodeSetLoop(node: Node, value: Bool) -> Void;
    AudioBufferSourceNodeGetLoopStart(node: Node) -> F64;
    AudioBufferSourceNodeSetLoopStart(node: Node, value: F64) -> Void;
    AudioBufferSourceNodeGetLoopEnd(node: Node) -> F64;
    AudioBufferSourceNodeSetLoopEnd(node: Node, value: F64) -> Void;
    AudioBufferSourceNodeStartWithOffset(node: Node, when: F64, offset: F64) -> Void;
    AudioBufferSourceNodeStartWithOffsetAndDuration(node: Node, when: F64, offset: F64, duration: F64) -> Void;

    // ---- The nodes' parameters and attributes
    ConstantSourceNodeGetOffset(node: Node) -> Param;
    GainNodeGetGain(node: Node) -> Param;
    OscillatorNodeGetFrequency(node: Node) -> Param;
    OscillatorNodeGetDetune(node: Node) -> Param;
    OscillatorNodeGetType(node: Node) -> Oscillator;
    OscillatorNodeSetType(node: Node, value: Oscillator) -> Void;
    OscillatorNodeSetPeriodicWave(node: Node, wave: Wave) -> Void;
    StereoPannerNodeGetPan(node: Node) -> Param;
    DelayNodeGetDelayTime(node: Node) -> Param;
    BiquadFilterNodeGetFrequency(node: Node) -> Param;
    BiquadFilterNodeGetDetune(node: Node) -> Param;
    BiquadFilterNodeGetQ(node: Node) -> Param;
    BiquadFilterNodeGetGain(node: Node) -> Param;
    BiquadFilterNodeGetType(node: Node) -> Biquad;
    BiquadFilterNodeSetType(node: Node, value: Biquad) -> Void;
    BiquadFilterNodeGetFrequencyResponse(node: Node, frequencyHz: FloatsIn, magResponse: FloatsOut, phaseResponse: FloatsOut, count: Size) -> Void;
    IIRFilterNodeGetFrequencyResponse(node: Node, frequencyHz: FloatsIn, magResponse: FloatsOut, phaseResponse: FloatsOut, count: Size) -> Void;
    DynamicsCompressorNodeGetThreshold(node: Node) -> Param;
    DynamicsCompressorNodeGetKnee(node: Node) -> Param;
    DynamicsCompressorNodeGetRatio(node: Node) -> Param;
    DynamicsCompressorNodeGetAttack(node: Node) -> Param;
    DynamicsCompressorNodeGetRelease(node: Node) -> Param;
    DynamicsCompressorNodeGetReduction(node: Node) -> F32;
    PannerNodeGetPositionX(node: Node) -> Param;
    PannerNodeGetPositionY(node: Node) -> Param;
    PannerNodeGetPositionZ(node: Node) -> Param;
    PannerNodeGetOrientationX(node: Node) -> Param;
    PannerNodeGetOrientationY(node: Node) -> Param;
    PannerNodeGetOrientationZ(node: Node) -> Param;
    PannerNodeGetPanningModel(node: Node) -> PanningModel;
    PannerNodeSetPanningModel(node: Node, value: PanningModel) -> Void;
    PannerNodeGetDistanceModel(node: Node) -> DistanceModel;
    PannerNodeSetDistanceModel(node: Node, value: DistanceModel) -> Void;
    PannerNodeGetRefDistance(node: Node) -> F64;
    PannerNodeSetRefDistance(node: Node, value: F64) -> Void;
    PannerNodeGetMaxDistance(node: Node) -> F64;
    PannerNodeSetMaxDistance(node: Node, value: F64) -> Void;
    PannerNodeGetRolloffFactor(node: Node) -> F64;
    PannerNodeSetRolloffFactor(node: Node, value: F64) -> Void;
    PannerNodeGetConeInnerAngle(node: Node) -> F64;
    PannerNodeSetConeInnerAngle(node: Node, value: F64) -> Void;
    PannerNodeGetConeOuterAngle(node: Node) -> F64;
    PannerNodeSetConeOuterAngle(node: Node, value: F64) -> Void;
    PannerNodeGetConeOuterGain(node: Node) -> F64;
    PannerNodeSetConeOuterGain(node: Node, value: F64) -> Void;
    ConvolverNodeSetBuffer(node: Node, buffer: Buffer) -> Void;
    ConvolverNodeGetNormalize(node: Node) -> Bool;
    ConvolverNodeSetNormalize(node: Node, value: Bool) -> Void;
    WaveShaperNodeSetCurve(node: Node, curve: FloatsIn, count: Size) -> Void;
    WaveShaperNodeGetOversample(node: Node) -> OverSample;
    WaveShaperNodeSetOversample(node: Node, value: OverSample) -> Void;
    AnalyserNodeGetFftSize(node: Node) -> U32;
    AnalyserNodeSetFftSize(node: Node, value: U32) -> Void;
    AnalyserNodeGetFrequencyBinCount(node: Node) -> U32;
    AnalyserNodeGetMinDecibels(node: Node) -> F64;
    AnalyserNodeSetMinDecibels(node: Node, value: F64) -> Void;
    AnalyserNodeGetMaxDecibels(node: Node) -> F64;
    AnalyserNodeSetMaxDecibels(node: Node, value: F64) -> Void;
    AnalyserNodeGetSmoothingTimeConstant(node: Node) -> F64;
    AnalyserNodeSetSmoothingTimeConstant(node: Node, value: F64) -> Void;
    AnalyserNodeGetFloatFrequencyData(node: Node, array: FloatsOut, count: Size) -> Void;
    AnalyserNodeGetByteFrequencyData(node: Node, array: BytesOut, count: Size) -> Void;
    AnalyserNodeGetFloatTimeDomainData(node: Node, array: FloatsOut, count: Size) -> Void;
    AnalyserNodeGetByteTimeDomainData(node: Node, array: BytesOut, count: Size) -> Void;

    // ---- AudioListener
    AudioListenerGetPositionX(listener: Listener) -> Param;
    AudioListenerGetPositionY(listener: Listener) -> Param;
    AudioListenerGetPositionZ(listener: Listener) -> Param;
    AudioListenerGetForwardX(listener: Listener) -> Param;
    AudioListenerGetForwardY(listener: Listener) -> Param;
    AudioListenerGetForwardZ(listener: Listener) -> Param;
    AudioListenerGetUpX(listener: Listener) -> Param;
    AudioListenerGetUpY(listener: Listener) -> Param;
    AudioListenerGetUpZ(listener: Listener) -> Param;

    // ---- AudioBuffer
    AudioBufferGetSampleRate(buffer: Buffer) -> F32;
    AudioBufferGetLength(buffer: Buffer) -> U32;
    AudioBufferGetDuration(buffer: Buffer) -> F64;
    AudioBufferGetNumberOfChannels(buffer: Buffer) -> U32;
    AudioBufferCopyFromChannel(buffer: Buffer, destination: FloatsOut, count: Size, channelNumber: U32, bufferOffset: U32) -> Void;
    AudioBufferCopyToChannel(buffer: Buffer, source: FloatsIn, count: Size, channelNumber: U32, bufferOffset: U32) -> Void;

    // Append only. The three-argument synchronous call keeps its number.
    BaseAudioContextDecodeAudioDataAsync(context: Context, audioData: BytesIn, byteLength: Size) -> Object;
    DecodeResult(promise: Object) -> Buffer;
}
