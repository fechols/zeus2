use crate::calls::{BY_HAND, CALLS, Call, F, Ty};
use crate::{Engine, Memory};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// A cartridge's memory: 1 MiB from address 0x10000.
struct Mem(Mutex<Vec<u8>>, usize);
const BASE: u64 = 0x10000;

impl Mem {
    fn new() -> Mem {
        Mem(Mutex::new(vec![0; 1 << 20]), 0)
    }
    fn range(&self, addr: u64, len: usize) -> Option<std::ops::Range<usize>> {
        let start = usize::try_from(addr.checked_sub(BASE)?).ok()?;
        (start.checked_add(len)? <= 1 << 20).then_some(start..start + len)
    }
    fn put_floats(&self, addr: u64, floats: &[f32]) {
        assert!(self.write(addr, &floats.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<u8>>()));
    }
    fn floats(&self, addr: u64, count: usize) -> Vec<f32> {
        floats(&self.read(addr, count * 4).unwrap())
    }
}

impl Memory for Mem {
    fn owner(&self) -> usize { self.1 }
    fn read(&self, addr: u64, len: usize) -> Option<Vec<u8>> {
        Some(self.0.lock().unwrap()[self.range(addr, len)?].to_vec())
    }
    fn write(&self, addr: u64, bytes: &[u8]) -> bool {
        self.range(addr, bytes.len()).map(|range| self.0.lock().unwrap()[range].copy_from_slice(bytes)).is_some()
    }
}

fn floats(bytes: &[u8]) -> Vec<f32> {
    bytes.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect()
}
fn f32w(f: f32) -> u64 {
    f.to_bits() as u64
}
fn f64w(f: f64) -> u64 {
    f.to_bits()
}

/// An engine, a memory and a context with its destination.
struct Rig {
    engine: Engine,
    mem: Mem,
    context: u64,
    destination: u64,
}

impl Rig {
    fn new() -> Rig {
        let (engine, mem) = (Engine::new().unwrap(), Mem::new());
        let context = engine.call(&mem, F::AudioContextCreate as u32, &[]);
        assert_ne!(context, 0);
        let destination = engine.call(&mem, F::BaseAudioContextGetDestination as u32, &[context]);
        assert_ne!(destination, 0);
        Rig { engine, mem, context, destination }
    }
    fn call(&self, f: F, args: &[u64]) -> u64 {
        self.engine.call(&self.mem, f as u32, args)
    }
    /// A call that is not refused.
    fn ok(&self, f: F, args: &[u64]) -> u64 {
        let value = self.call(f, args);
        let refusals = self.engine.refusals();
        assert!(refusals.is_empty(), "{refusals:?}");
        value
    }
    /// A call that is.
    fn refused(&self, f: F, args: &[u64]) {
        assert_eq!(self.call(f, args), 0);
        assert_eq!(self.engine.refusals().len(), 1, "{f:?} was not refused");
    }
    /// Takes what is rendered until some of it passes `heard`, or fails
    /// after five seconds.
    fn listen(&self, heard: impl Fn(&[f32]) -> bool) -> Vec<f32> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(5) {
            let bytes = self.engine.take_audio();
            assert_eq!(bytes.len() % 8, 0);
            let samples = floats(&bytes);
            if heard(&samples) {
                return samples;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("not heard in five seconds");
    }
}

#[test]
fn the_engine_is_shared_between_threads() {
    fn shared<T: Send + Sync>() {}
    shared::<Engine>();
}

#[test]
fn nothing_before_a_context() {
    let (engine, mem) = (Engine::new().unwrap(), Mem::new());
    assert!(engine.take_audio().is_empty());
    assert_eq!(engine.call(&mem, F::BaseAudioContextCreateGain as u32, &[1]), 0);
    assert_eq!(engine.refusals().len(), 1);
}

#[test]
fn an_oscillator_is_heard() {
    let rig = Rig::new();
    assert_eq!(f32::from_bits(rig.ok(F::BaseAudioContextGetSampleRate, &[rig.context]) as u32), 48000.0);
    let oscillator = rig.ok(F::BaseAudioContextCreateOscillator, &[rig.context]);
    let gain = rig.ok(F::BaseAudioContextCreateGain, &[rig.context]);
    let level = rig.ok(F::GainNodeGetGain, &[gain]);
    rig.ok(F::AudioParamSetValue, &[level, f32w(0.5)]);
    rig.ok(F::AudioNodeConnect, &[oscillator, gain, 0, 0]);
    rig.ok(F::AudioNodeConnect, &[gain, rig.destination, 0, 0]);
    rig.ok(F::AudioScheduledSourceNodeStart, &[oscillator, f64w(0.0)]);
    let samples = rig.listen(|s| s.iter().any(|v| v.abs() > 0.3));
    // A sine at half volume, the same on both sides.
    assert!(samples.iter().all(|v| v.abs() <= 0.5001));
    assert!(samples.chunks_exact(2).all(|lr| lr[0] == lr[1]));
    assert!(f64::from_bits(rig.ok(F::BaseAudioContextGetCurrentTime, &[rig.context])) > 0.0);
    assert_eq!(rig.ok(F::BaseAudioContextGetState, &[rig.context]), 1);

    // Not taken, it is kept to a quarter of a second and no more.
    std::thread::sleep(Duration::from_millis(600));
    let kept = rig.engine.take_audio().len() / 8;
    assert!((10000..=12032).contains(&kept), "{kept} frames kept");

    // Suspended, nothing is rendered; resumed, it is again.
    rig.ok(F::AudioContextSuspend, &[rig.context]);
    assert_eq!(rig.ok(F::BaseAudioContextGetState, &[rig.context]), 0);
    rig.engine.take_audio();
    std::thread::sleep(Duration::from_millis(50));
    assert!(rig.engine.take_audio().is_empty());
    rig.ok(F::AudioContextResume, &[rig.context]);
    rig.listen(|s| s.iter().any(|v| v.abs() > 0.3));

    // Disconnected, silence.
    rig.ok(F::AudioNodeDisconnectNode, &[gain, rig.destination]);
    rig.listen(|s| s.len() >= 256 && s[s.len() - 256..].iter().all(|v| *v == 0.0));
}

#[test]
fn a_buffer_is_played_from_memory() {
    let rig = Rig::new();
    let at = BASE + 0x100;
    rig.mem.put_floats(at, &[0.25; 4800]);
    let buffer = rig.ok(F::BaseAudioContextCreateBuffer, &[rig.context, 1, 4800, f32w(48000.0)]);
    assert_eq!(rig.ok(F::AudioBufferGetLength, &[buffer]), 4800);
    assert_eq!(rig.ok(F::AudioBufferGetNumberOfChannels, &[buffer]), 1);
    assert_eq!(f64::from_bits(rig.ok(F::AudioBufferGetDuration, &[buffer])), 0.1);
    rig.ok(F::AudioBufferCopyToChannel, &[buffer, at, 4800, 0, 0]);
    // And read back, from an offset.
    let back = BASE + 0x8000;
    rig.ok(F::AudioBufferCopyFromChannel, &[buffer, back, 16, 0, 4790]);
    assert_eq!(rig.mem.floats(back, 16), [vec![0.25; 10], vec![0.0; 6]].concat());

    let source = rig.ok(F::BaseAudioContextCreateBufferSource, &[rig.context]);
    rig.ok(F::AudioBufferSourceNodeSetBuffer, &[source, buffer]);
    rig.ok(F::AudioBufferSourceNodeSetLoop, &[source, 1]);
    assert_eq!(rig.ok(F::AudioBufferSourceNodeGetLoop, &[source]), 1);
    rig.ok(F::AudioNodeConnect, &[source, rig.destination, 0, 0]);
    // The buffer may be let go: the source has it.
    rig.ok(F::Release, &[buffer]);
    rig.ok(F::AudioScheduledSourceNodeStart, &[source, f64w(0.0)]);
    rig.listen(|s| s.len() >= 2 && s[s.len() - 2..] == [0.25, 0.25]);

    // Stopped, it ends, and its `onended` is an event.
    rig.ok(F::AudioScheduledSourceNodeSetOnEnded, &[source, 0x1234, 0x5678]);
    rig.ok(F::AudioScheduledSourceNodeStop, &[source, f64w(0.0)]);
    let start = Instant::now();
    while rig.ok(F::Events, &[back, 4]) == 0 {
        assert!(start.elapsed() < Duration::from_secs(5), "no ended event");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(rig.mem.read(back, 16).unwrap(), [0x1234u64.to_le_bytes(), 0x5678u64.to_le_bytes()].concat());
    assert_eq!(rig.ok(F::Events, &[back, 4]), 0);
}

#[test]
fn parameters_are_automated() {
    let rig = Rig::new();
    let gain = rig.ok(F::BaseAudioContextCreateGain, &[rig.context]);
    let param = rig.ok(F::GainNodeGetGain, &[gain]);
    assert_eq!(rig.ok(F::GainNodeGetGain, &[gain]), param);
    assert_eq!(f32::from_bits(rig.ok(F::AudioParamGetDefaultValue, &[param]) as u32), 1.0);
    assert!(f32::from_bits(rig.ok(F::AudioParamGetMaxValue, &[param]) as u32) > 1e30);
    assert_eq!(rig.ok(F::AudioParamGetAutomationRate, &[param]), 0);
    rig.ok(F::AudioParamSetAutomationRate, &[param, 1]);
    assert_eq!(rig.ok(F::AudioParamGetAutomationRate, &[param]), 1);
    rig.ok(F::AudioParamSetValueAtTime, &[param, f32w(0.0), f64w(0.0)]);
    rig.ok(F::AudioParamLinearRampToValueAtTime, &[param, f32w(1.0), f64w(0.5)]);
    rig.ok(F::AudioParamExponentialRampToValueAtTime, &[param, f32w(0.1), f64w(1.0)]);
    rig.ok(F::AudioParamSetTargetAtTime, &[param, f32w(0.5), f64w(1.0), f64w(0.1)]);
    rig.ok(F::AudioParamCancelAndHoldAtTime, &[param, f64w(1.5)]);
    rig.ok(F::AudioParamCancelScheduledValues, &[param, f64w(0.0)]);
    rig.mem.put_floats(BASE, &[0.0, 1.0, 0.0]);
    rig.ok(F::AudioParamSetValueCurveAtTime, &[param, BASE, 3, f64w(2.0), f64w(1.0)]);
    rig.refused(F::AudioParamExponentialRampToValueAtTime, &[param, f32w(0.0), f64w(9.0)]);
    rig.refused(F::AudioParamSetValueAtTime, &[param, f32w(f32::NAN), f64w(9.0)]);
    rig.refused(F::AudioParamSetValueAtTime, &[param, f32w(1.0), f64w(-1.0)]);

    // A constant source into the parameter, and a value read back.
    let constant = rig.ok(F::BaseAudioContextCreateConstantSource, &[rig.context]);
    rig.ok(F::AudioNodeConnectParam, &[constant, param, 0]);
    let offset = rig.ok(F::ConstantSourceNodeGetOffset, &[constant]);
    rig.ok(F::AudioParamSetValue, &[offset, f32w(0.75)]);
    let start = Instant::now();
    while f32::from_bits(rig.ok(F::AudioParamGetValue, &[offset]) as u32) != 0.75 {
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(5));
    }
    // A parameter let go of is asked for anew, not found again where
    // something else may by then be.
    rig.ok(F::Release, &[offset]);
    let other = rig.ok(F::BaseAudioContextCreateGain, &[rig.context]);
    let again = rig.ok(F::ConstantSourceNodeGetOffset, &[constant]);
    assert_ne!(again, other);
    assert_eq!(f32::from_bits(rig.ok(F::AudioParamGetValue, &[again]) as u32), 0.75);
    // A node's parameters go with it.
    rig.ok(F::Release, &[gain]);
    rig.refused(F::AudioParamGetValue, &[param]);
}

#[test]
fn every_kind_of_node_is_made() {
    let rig = Rig::new();
    let c = rig.context;
    let listener = rig.ok(F::BaseAudioContextGetListener, &[c]);
    assert_ne!(rig.ok(F::AudioListenerGetForwardZ, &[listener]), 0);
    let panner = rig.ok(F::BaseAudioContextCreatePanner, &[c]);
    assert_ne!(rig.ok(F::PannerNodeGetPositionX, &[panner]), 0);
    rig.ok(F::PannerNodeSetPanningModel, &[panner, 1]);
    assert_eq!(rig.ok(F::PannerNodeGetPanningModel, &[panner]), 1);
    assert_eq!(rig.ok(F::PannerNodeGetDistanceModel, &[panner]), 1);
    rig.ok(F::PannerNodeSetRefDistance, &[panner, f64w(2.0)]);
    assert_eq!(f64::from_bits(rig.ok(F::PannerNodeGetRefDistance, &[panner])), 2.0);
    rig.refused(F::PannerNodeSetConeOuterGain, &[panner, f64w(2.0)]);

    let biquad = rig.ok(F::BaseAudioContextCreateBiquadFilter, &[c]);
    rig.ok(F::BiquadFilterNodeSetType, &[biquad, 3]);
    assert_eq!(rig.ok(F::BiquadFilterNodeGetType, &[biquad]), 3);
    rig.mem.put_floats(BASE, &[100.0, 1000.0]);
    rig.ok(F::BiquadFilterNodeGetFrequencyResponse, &[biquad, BASE, BASE + 64, BASE + 128, 2]);
    assert!(rig.mem.floats(BASE + 64, 2).iter().all(|m| *m > 0.0));

    rig.mem.write(BASE, &[1.0f64.to_le_bytes(), 0.5f64.to_le_bytes()].concat());
    let iir = rig.ok(F::BaseAudioContextCreateIIRFilter, &[c, BASE, 2, BASE, 1]);
    rig.mem.put_floats(BASE + 256, &[100.0, 1000.0]);
    rig.ok(F::IIRFilterNodeGetFrequencyResponse, &[iir, BASE + 256, BASE + 64, BASE + 128, 2]);
    rig.refused(F::BaseAudioContextCreateIIRFilter, &[c, BASE, 0, BASE, 1]);

    let delay = rig.ok(F::BaseAudioContextCreateDelay, &[c, f64w(1.0)]);
    assert_ne!(rig.ok(F::DelayNodeGetDelayTime, &[delay]), 0);
    let compressor = rig.ok(F::BaseAudioContextCreateDynamicsCompressor, &[c]);
    assert_ne!(rig.ok(F::DynamicsCompressorNodeGetRatio, &[compressor]), 0);
    rig.ok(F::DynamicsCompressorNodeGetReduction, &[compressor]);
    let stereo = rig.ok(F::BaseAudioContextCreateStereoPanner, &[c]);
    assert_ne!(rig.ok(F::StereoPannerNodeGetPan, &[stereo]), 0);
    let splitter = rig.ok(F::BaseAudioContextCreateChannelSplitter, &[c, 2]);
    assert_eq!(rig.ok(F::AudioNodeGetNumberOfOutputs, &[splitter]), 2);
    let merger = rig.ok(F::BaseAudioContextCreateChannelMerger, &[c, 2]);
    assert_eq!(rig.ok(F::AudioNodeGetNumberOfInputs, &[merger]), 2);
    rig.ok(F::AudioNodeConnect, &[splitter, merger, 1, 0]);
    rig.refused(F::AudioNodeConnect, &[splitter, merger, 2, 0]);
    rig.refused(F::AudioNodeConnect, &[splitter, merger, 0, 2]);
    rig.ok(F::AudioNodeDisconnectNodeOutputInput, &[splitter, merger, 1, 0]);

    let shaper = rig.ok(F::BaseAudioContextCreateWaveShaper, &[c]);
    rig.mem.put_floats(BASE, &[-1.0, 0.0, 1.0]);
    rig.ok(F::WaveShaperNodeSetCurve, &[shaper, BASE, 3]);
    rig.refused(F::WaveShaperNodeSetCurve, &[shaper, BASE, 3]);
    rig.ok(F::WaveShaperNodeSetOversample, &[shaper, 2]);
    assert_eq!(rig.ok(F::WaveShaperNodeGetOversample, &[shaper]), 2);

    let convolver = rig.ok(F::BaseAudioContextCreateConvolver, &[c]);
    let impulse = rig.ok(F::BaseAudioContextCreateBuffer, &[c, 2, 480, f32w(48000.0)]);
    rig.ok(F::ConvolverNodeSetBuffer, &[convolver, impulse]);
    rig.ok(F::ConvolverNodeSetNormalize, &[convolver, 0]);
    assert_eq!(rig.ok(F::ConvolverNodeGetNormalize, &[convolver]), 0);

    let analyser = rig.ok(F::BaseAudioContextCreateAnalyser, &[c]);
    rig.ok(F::AnalyserNodeSetFftSize, &[analyser, 256]);
    assert_eq!(rig.ok(F::AnalyserNodeGetFrequencyBinCount, &[analyser]), 128);
    rig.refused(F::AnalyserNodeSetFftSize, &[analyser, 100]);
    rig.ok(F::AnalyserNodeGetByteTimeDomainData, &[analyser, BASE, 256]);
    assert_eq!(rig.mem.read(BASE, 256).unwrap(), [128; 256]);
    rig.ok(F::AnalyserNodeGetFloatFrequencyData, &[analyser, BASE, 128]);

    let oscillator = rig.ok(F::BaseAudioContextCreateOscillator, &[c]);
    rig.ok(F::OscillatorNodeSetType, &[oscillator, 2]);
    assert_eq!(rig.ok(F::OscillatorNodeGetType, &[oscillator]), 2);
    rig.mem.put_floats(BASE, &[0.0, 1.0, 0.5, 0.25]);
    let wave = rig.ok(F::BaseAudioContextCreatePeriodicWave, &[c, 0, BASE, 4, 0]);
    rig.ok(F::OscillatorNodeSetPeriodicWave, &[oscillator, wave]);
    assert_eq!(rig.ok(F::OscillatorNodeGetType, &[oscillator]), 4);

    assert_eq!(rig.ok(F::AudioDestinationNodeGetMaxChannelCount, &[rig.destination]), 2);
    assert_eq!(rig.ok(F::AudioNodeGetChannelCount, &[rig.destination]), 2);
    assert_eq!(rig.ok(F::AudioNodeGetChannelCountMode, &[rig.destination]), 2);
    rig.ok(F::AudioNodeSetChannelCount, &[analyser, 1]);
    rig.ok(F::AudioNodeSetChannelCountMode, &[analyser, 2]);
    rig.ok(F::AudioNodeSetChannelInterpretation, &[analyser, 1]);
    assert_eq!(rig.ok(F::AudioNodeGetChannelInterpretation, &[analyser]), 1);
}

fn await_decode(rig: &Rig, id: u64) -> u64 {
    let start = Instant::now();
    loop {
        let result = rig.ok(F::DecodeResult, &[id]);
        if result != 1 { return result }
        assert!(start.elapsed() < Duration::from_secs(5), "decoder did not settle");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn async_decode_copies_input_and_settles_once_on_the_requesting_rank() {
    let rig = Rig::new();
    let other = Mem(Mutex::default(), 1);
    let files: [(&[u8], u64); 3] = [
        (include_bytes!("testdata/tone.flac"), 1),
        (include_bytes!("testdata/tone.ogg"), 2),
        (include_bytes!("testdata/tone.opus"), 2),
    ];
    let requests = files.map(|(file, channels)| {
        assert!(rig.mem.write(BASE, file));
        let id = rig.ok(F::BaseAudioContextDecodeAudioDataAsync, &[rig.context, BASE, file.len() as u64]);
        assert_ne!(id, 0);
        assert!(rig.mem.write(BASE, &vec![0; file.len()]));
        (id, channels)
    });
    let bad = rig.ok(F::BaseAudioContextDecodeAudioDataAsync, &[rig.context, BASE, 20]);
    assert_eq!(await_decode(&rig, bad), 2);
    for (id, channels) in requests {
        assert_eq!(rig.engine.call(&other, F::DecodeResult as u32, &[id]), 0);
        assert_eq!(rig.engine.refusals().len(), 1);
        let buffer = await_decode(&rig, id);
        assert_eq!(rig.ok(F::AudioBufferGetNumberOfChannels, &[buffer]), channels);
        assert_eq!(rig.ok(F::AudioBufferGetSampleRate, &[buffer]), f32w(48000.0));
        assert!((9590..=9610).contains(&rig.ok(F::AudioBufferGetLength, &[buffer])));
        assert_eq!(rig.ok(F::DecodeResult, &[id]), 0);
        rig.ok(F::Release, &[buffer]);
    }
    assert_eq!(rig.engine.state.lock().unwrap().held, 0);
}

#[test]
fn undelivered_decodes_are_bounded_and_discarded_at_close() {
    let rig = Rig::new();
    let data = include_bytes!("testdata/tone.opus");
    assert!(rig.mem.write(BASE, data));
    let args = [rig.context, BASE, data.len() as u64];
    rig.refused(F::BaseAudioContextDecodeAudioDataAsync, &[rig.context, BASE, u64::MAX]);
    rig.refused(F::BaseAudioContextDecodeAudioDataAsync, &[rig.context, 0, 16]);
    let jobs: Vec<_> = (0..64).map(|_| rig.ok(F::BaseAudioContextDecodeAudioDataAsync, &args)).collect();
    rig.refused(F::BaseAudioContextDecodeAudioDataAsync, &args);
    rig.ok(F::AudioContextClose, &[rig.context]);
    let context = rig.ok(F::AudioContextCreate, &[]);
    let id = rig.ok(F::BaseAudioContextDecodeAudioDataAsync, &[context, BASE, data.len() as u64]);
    for old in jobs {
        assert_eq!(rig.ok(F::DecodeResult, &[old]), 0);
    }
    rig.ok(F::Release, &[await_decode(&rig, id)]);
    assert_eq!(rig.engine.state.lock().unwrap().held, 0);
}

#[test]
fn open_formats_are_decoded_and_others_are_not() {
    let rig = Rig::new();
    // A fifth of a second of a 440 Hz sine, an eighth of full scale in mono.
    let files: [(&str, &[u8], u64); 3] = [
        ("FLAC, mono at 44100 Hz", include_bytes!("testdata/tone.flac"), 1),
        ("Vorbis in Ogg, stereo", include_bytes!("testdata/tone.ogg"), 2),
        ("Opus in Ogg, stereo", include_bytes!("testdata/tone.opus"), 2),
    ];
    for (what, file, channels) in files {
        assert!(rig.mem.write(BASE, file));
        let buffer = await_decode(&rig, rig.ok(F::BaseAudioContextDecodeAudioDataAsync, &[rig.context, BASE, file.len() as u64]));
        assert_ne!(buffer, 0, "{what}");
        assert_eq!(f32::from_bits(rig.ok(F::AudioBufferGetSampleRate, &[buffer]) as u32), 48000.0, "{what}");
        assert_eq!(rig.ok(F::AudioBufferGetNumberOfChannels, &[buffer]), channels, "{what}");
        // The length is the sound's: no encoder's delay or padding is left in.
        let length = rig.ok(F::AudioBufferGetLength, &[buffer]);
        assert!((9590..=9610).contains(&length), "{what}: {length} frames");
        for channel in 0..channels {
            rig.ok(F::AudioBufferCopyFromChannel, &[buffer, BASE + 0x10000, 9000, channel, 300]);
            let samples = rig.mem.floats(BASE + 0x10000, 9000);
            let peak = samples.iter().fold(0.0f32, |peak, s| peak.max(s.abs()));
            // (Made stereo, the tone is 3 dB quieter in each channel.)
            let expected = if channels == 1 { 0.125 } else { 0.125 * std::f32::consts::FRAC_1_SQRT_2 };
            assert!((peak - expected).abs() < 0.01, "{what}: a peak of {peak}");
            // 440 Hz: 880 crossings of zero a second.
            let crossings = samples.windows(2).filter(|pair| (pair[0] < 0.0) != (pair[1] < 0.0)).count();
            assert!((163..=167).contains(&crossings), "{what}: {crossings} crossings");
        }
    }
    // WAV is not decoded: 16 bits, one channel, 24000 Hz, 240 frames.
    let mut wav = Vec::new();
    wav.extend(b"RIFF");
    wav.extend(&(36u32 + 480).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    for field in [16u32, 1 | 1 << 16, 24000, 48000, 2 | 16 << 16] {
        wav.extend(&field.to_le_bytes());
    }
    wav.extend(b"data");
    wav.extend(&480u32.to_le_bytes());
    wav.extend([8192i16.to_le_bytes(); 240].concat());
    assert!(rig.mem.write(BASE, &wav));
    assert_eq!(await_decode(&rig, rig.ok(F::BaseAudioContextDecodeAudioDataAsync, &[rig.context, BASE, wav.len() as u64])), 2);
    // Nor what is no sound file, nor a file cut off in its header.
    assert_eq!(await_decode(&rig, rig.ok(F::BaseAudioContextDecodeAudioDataAsync, &[rig.context, BASE, 20])), 2);
    // MP3 is not an open format, and is not decoded.
    let mp3 = include_bytes!("testdata/tone.mp3");
    assert!(rig.mem.write(BASE, mp3));
    assert_eq!(await_decode(&rig, rig.ok(F::BaseAudioContextDecodeAudioDataAsync, &[rig.context, BASE, mp3.len() as u64])), 2);
}

#[test]
fn what_makes_no_sense_is_refused() {
    let rig = Rig::new();
    let gain = rig.ok(F::BaseAudioContextCreateGain, &[rig.context]);
    // No such function, object, argument.
    assert_eq!(rig.engine.call(&rig.mem, 9999, &[]), 0);
    assert_eq!(rig.engine.refusals().len(), 1);
    rig.refused(F::AudioNodeConnect, &[gain, 0x123456, 0, 0]);
    rig.refused(F::AudioNodeConnect, &[gain]);
    rig.refused(F::GainNodeGetGain, &[0]);
    rig.refused(F::GainNodeGetGain, &[u64::MAX]);
    rig.refused(F::OscillatorNodeGetFrequency, &[gain]);
    rig.refused(F::AudioScheduledSourceNodeStart, &[gain, 0]);
    rig.refused(F::AudioParamGetValue, &[gain]);
    rig.refused(F::BaseAudioContextCreateGain, &[gain]);
    // An object let go is none; its slot's next is another.
    rig.ok(F::Release, &[gain]);
    rig.refused(F::Release, &[gain]);
    assert_ne!(rig.ok(F::BaseAudioContextCreateGain, &[rig.context]), gain);

    // Pointers out of the cartridge's memory.
    let buffer = rig.ok(F::BaseAudioContextCreateBuffer, &[rig.context, 2, 100, f32w(48000.0)]);
    rig.refused(F::AudioBufferCopyToChannel, &[buffer, 0, 100, 0, 0]);
    rig.refused(F::AudioBufferCopyToChannel, &[buffer, BASE + (1 << 20) - 8, 100, 0, 0]);
    rig.refused(F::AudioBufferCopyFromChannel, &[buffer, u64::MAX - 3, 100, 0, 0]);
    rig.refused(F::AudioBufferCopyToChannel, &[buffer, BASE, 100, 2, 0]);
    rig.refused(F::BaseAudioContextDecodeAudioDataAsync, &[rig.context, BASE, u64::MAX]);
    rig.refused(F::AudioParamSetValueCurveAtTime, &[rig.ok(F::GainNodeGetGain, &[rig.ok(F::BaseAudioContextCreateGain, &[rig.context])]), 8, 1 << 40, 0, f64w(1.0)]);
    // Past the end of the buffer nothing is copied, and that is no error.
    rig.ok(F::AudioBufferCopyToChannel, &[buffer, 0, 100, 0, 100]);

    // What the specification throws.
    rig.refused(F::BaseAudioContextCreateBuffer, &[rig.context, 0, 100, f32w(48000.0)]);
    rig.refused(F::BaseAudioContextCreateBuffer, &[rig.context, 33, 100, f32w(48000.0)]);
    rig.refused(F::BaseAudioContextCreateBuffer, &[rig.context, 32, u32::MAX as u64, f32w(48000.0)]);
    let oscillator = rig.ok(F::BaseAudioContextCreateOscillator, &[rig.context]);
    rig.refused(F::AudioScheduledSourceNodeStop, &[oscillator, 0]);
    rig.ok(F::AudioScheduledSourceNodeStart, &[oscillator, 0]);
    rig.refused(F::AudioScheduledSourceNodeStart, &[oscillator, 0]);
    rig.refused(F::OscillatorNodeSetType, &[oscillator, 4]);
    rig.refused(F::OscillatorNodeSetType, &[oscillator, 5]);
    rig.refused(F::AudioNodeSetChannelCount, &[rig.destination, 6]);
    // A panic of the crate's (a second context is one of the engine's own).
    rig.refused(F::AudioNodeDisconnectNode, &[oscillator, rig.destination]);
    rig.refused(F::AudioContextCreate, &[]);
    // And the engine goes on.
    rig.ok(F::AudioNodeConnect, &[oscillator, rig.destination, 0, 0]);
    rig.listen(|s| s.iter().any(|v| v.abs() > 0.5));
}

#[test]
fn a_closed_context_is_closed() {
    let rig = Rig::new();
    let gain = rig.ok(F::BaseAudioContextCreateGain, &[rig.context]);
    rig.ok(F::AudioContextClose, &[rig.context]);
    assert_eq!(rig.ok(F::BaseAudioContextGetState, &[rig.context]), 2);
    assert!(rig.engine.take_audio().is_empty());
    rig.refused(F::BaseAudioContextCreateGain, &[rig.context]);
    rig.refused(F::GainNodeGetGain, &[gain]);
    rig.refused(F::AudioNodeGetChannelCount, &[rig.destination]);
    // And another may be made.
    let context = rig.ok(F::AudioContextCreate, &[]);
    assert_ne!(context, rig.context);
    assert_eq!(rig.ok(F::BaseAudioContextGetState, &[rig.context]), 2);
    assert_ne!(rig.ok(F::BaseAudioContextCreateGain, &[context]), 0);
    rig.listen(|s| !s.is_empty());
    rig.ok(F::Release, &[context]);
    rig.refused(F::BaseAudioContextCreateGain, &[context]);
}

/// The cartridge's part of a worklet node: its thread, waiting for each
/// quantum and halving what comes in (or, with no input, writing `level`).
fn processor(rig: &Rig, node: u64, at: u64, inputs: usize, level: f32) -> u64 {
    let (input, output, frame) = (at, at + 0x1000, at + 0x2000);
    let (mut quanta, mut last) = (0, None);
    while rig.call(F::WorkletWait, &[node, input, output, frame]) == 1 {
        let now = u64::from_le_bytes(rig.mem.read(frame, 8).unwrap().try_into().unwrap());
        assert!(last.is_none_or(|last| now > last) && now % 128 == 0, "frame {now} after {last:?}");
        last = Some(now);
        let samples: Vec<f32> = if inputs == 0 { vec![level; 256] } else { rig.mem.floats(input, 128).iter().flat_map(|s| [s / 2.0, s / 2.0]).collect() };
        // Left, then right.
        rig.mem.put_floats(output, &samples.iter().step_by(2).chain(samples.iter().skip(1).step_by(2)).copied().collect::<Vec<f32>>());
        quanta += 1;
    }
    quanta
}

#[test]
fn a_worklet_runs_on_the_cartridges_thread() {
    let rig = Rig::new();
    rig.refused(F::AudioWorkletNodeCreate, &[rig.context, 0, 0, 2, 2]);
    rig.refused(F::AudioWorkletNodeCreate, &[rig.context, 1, 1, 2, 33]);
    assert_eq!(rig.ok(F::WorkletWait, &[rig.destination, BASE, BASE, BASE]), 0);

    // A source of its own: no inputs, one output of two channels.
    let source = rig.ok(F::AudioWorkletNodeCreate, &[rig.context, 0, 1, 2, 2]);
    assert_eq!(rig.ok(F::AudioNodeGetNumberOfInputs, &[source]), 0);
    assert_eq!(rig.ok(F::AudioNodeGetNumberOfOutputs, &[source]), 1);
    // And an effect: a constant of a half in, a quarter out.
    let effect = rig.ok(F::AudioWorkletNodeCreate, &[rig.context, 1, 1, 1, 2]);
    let constant = rig.ok(F::BaseAudioContextCreateConstantSource, &[rig.context]);
    rig.ok(F::AudioParamSetValue, &[rig.ok(F::ConstantSourceNodeGetOffset, &[constant]), f32w(0.5)]);
    rig.ok(F::AudioNodeConnect, &[constant, effect, 0, 0]);
    rig.ok(F::AudioScheduledSourceNodeStart, &[constant, 0]);

    std::thread::scope(|threads| {
        let first = threads.spawn(|| processor(&rig, source, BASE, 0, 0.125));
        let second = threads.spawn(|| processor(&rig, effect, BASE + 0x10000, 1, 0.0));
        rig.ok(F::AudioNodeConnect, &[source, rig.destination, 0, 0]);
        rig.listen(|s| s.len() >= 512 && s[s.len() - 512..].iter().all(|v| *v == 0.125));
        rig.ok(F::AudioNodeDisconnect, &[source]);
        rig.ok(F::AudioNodeConnect, &[effect, rig.destination, 0, 0]);
        rig.listen(|s| s.len() >= 512 && s[s.len() - 512..].iter().all(|v| *v == 0.25));
        // How steadily the processor is given quanta, and answers.
        rig.engine.take_audio();
        std::thread::sleep(Duration::from_millis(200));
        let heard = floats(&rig.engine.take_audio());
        let silent = heard.iter().filter(|v| **v == 0.0).count();
        eprintln!("worklet: {silent} of {} samples silent in 200 ms", heard.len());
        // Let go, a node's wait is over; so is the other's with the context.
        rig.ok(F::Release, &[source]);
        assert!(first.join().unwrap() > 0);
        rig.ok(F::AudioContextClose, &[rig.context]);
        assert!(second.join().unwrap() > 0);
    });
}

// ---- The cartridge's side, written from the table

fn c_type(ty: Ty) -> &'static str {
    match ty {
        Ty::Void => "void",
        Ty::Context => "WAAudioContext",
        Ty::Node => "WAAudioNode",
        Ty::Param => "WAAudioParam",
        Ty::Buffer => "WAAudioBuffer",
        Ty::Listener => "WAAudioListener",
        Ty::Wave => "WAPeriodicWave",
        Ty::Object | Ty::Userdata => "void *",
        Ty::F32 => "float",
        Ty::F64 => "double",
        Ty::U32 => "uint32_t",
        Ty::Size => "size_t",
        Ty::Bool => "bool",
        Ty::FloatsIn => "const float *",
        Ty::FloatsOut => "float *",
        Ty::DoublesIn => "const double *",
        Ty::BytesIn => "const void *",
        Ty::BytesOut => "uint8_t *",
        Ty::State => "WAAudioContextState",
        Ty::CountMode => "WAChannelCountMode",
        Ty::Interpretation => "WAChannelInterpretation",
        Ty::Rate => "WAAutomationRate",
        Ty::Oscillator => "WAOscillatorType",
        Ty::Biquad => "WABiquadFilterType",
        Ty::PanningModel => "WAPanningModelType",
        Ty::DistanceModel => "WADistanceModelType",
        Ty::OverSample => "WAOverSampleType",
    }
}

fn is_address(ty: Ty) -> bool {
    use Ty::*;
    matches!(ty, Context | Node | Param | Buffer | Listener | Wave | Object | Userdata | FloatsIn | FloatsOut | DoublesIn | BytesIn | BytesOut)
}

/// `AudioContextCreate` as `AUDIO_CONTEXT_CREATE`.
fn constant(name: &str) -> String {
    let letters: Vec<char> = name.chars().collect();
    let mut out = String::new();
    for (i, c) in letters.iter().enumerate() {
        let after_small = i > 0 && !letters[i - 1].is_ascii_uppercase();
        let before_small = i > 0 && letters.get(i + 1).is_some_and(|next| next.is_ascii_lowercase());
        if c.is_ascii_uppercase() && (after_small || before_small) {
            out.push('_');
        }
        out.push(c.to_ascii_uppercase());
    }
    out
}

fn calls_h() -> String {
    let mut out = String::from(
        "/* Written from audio/src/calls.rs (ZEUS_BLESS=1 cargo test): do not edit.\n   The number of each function of webaudio.h, as the console's sound knows it. */\n\
         #ifndef ZEUS_WEBAUDIO_CALLS_H\n#define ZEUS_WEBAUDIO_CALLS_H\n#include <stdint.h>\n\
         /* Function `function` of webaudio.h with `count` arguments: what it returned. */\n\
         __attribute__((import_module(\"web.v2\"), import_name(\"audio\")))\nuint64_t __audio_call(uint32_t function, const uint64_t *args, uint32_t count);\n\
         static inline uint64_t __wa_f32(float f) { union { float f; uint32_t u; } v = { f }; return v.u; }\n\
         static inline uint64_t __wa_f64(double d) { union { double d; uint64_t u; } v = { d }; return v.u; }\n\
         static inline float __wa_to_f32(uint64_t u) { union { uint32_t u; float f; } v = { (uint32_t)u }; return v.f; }\n\
         static inline double __wa_to_f64(uint64_t u) { union { uint64_t u; double d; } v = { u }; return v.d; }\n\n",
    );
    for (number, call) in CALLS.iter().enumerate() {
        out += &format!("#define WA_CALL_{} {number}\n", constant(call.name));
    }
    out + "#endif\n"
}

fn stub(call: &Call) -> String {
    let spaced = |ty: Ty| if c_type(ty).ends_with('*') { c_type(ty).to_string() } else { format!("{} ", c_type(ty)) };
    let parameters: Vec<String> = call.args.iter().map(|(name, ty)| format!("{}{name}", spaced(*ty))).collect();
    let words: Vec<String> = call
        .args
        .iter()
        .map(|(name, ty)| match ty {
            Ty::F32 => format!("__wa_f32({name})"),
            Ty::F64 => format!("__wa_f64({name})"),
            ty if is_address(*ty) => format!("(uint64_t)(uintptr_t){name}"),
            _ => format!("(uint64_t){name}"),
        })
        .collect();
    let made = if words.is_empty() {
        format!("__audio_call(WA_CALL_{}, 0, 0)", constant(call.name))
    } else {
        format!("__audio_call(WA_CALL_{}, a, {})", constant(call.name), words.len())
    };
    let body = match call.ret {
        Ty::Void => format!("{made};"),
        Ty::F32 => format!("return __wa_to_f32({made});"),
        Ty::F64 => format!("return __wa_to_f64({made});"),
        ty if is_address(ty) => format!("return ({})(uintptr_t){made};", c_type(ty)),
        ty => format!("return ({}){made};", c_type(ty)),
    };
    let array = if words.is_empty() { String::new() } else { format!("    uint64_t a[] = {{ {} }};\n", words.join(", ")) };
    let parameters = if parameters.is_empty() { "void".into() } else { parameters.join(", ") };
    format!("{}wa{}({parameters}) {{\n{array}    {body}\n}}\n", spaced(call.ret), call.name)
}

fn stubs_c() -> String {
    let head = "/* Written from audio/src/calls.rs (ZEUS_BLESS=1 cargo test): do not edit.\n   Every function of webaudio.h that only hands its arguments to the\n   console's sound. The others are in webaudio.c. */\n#include <webaudio.h>\n#include \"webaudio_calls.h\"\n";
    CALLS.iter().filter(|call| !BY_HAND.contains(&call.name)).fold(head.to_string(), |out, call| out + "\n" + &stub(call))
}

/// The SDK's files are what the table says: `ZEUS_BLESS=1 cargo test`
/// writes them.
#[test]
fn the_sdk_is_the_table() {
    assert_eq!(constant("BaseAudioContextCreateIIRFilter"), "BASE_AUDIO_CONTEXT_CREATE_IIR_FILTER");
    for (number, call) in CALLS.iter().enumerate() {
        assert_eq!(F::of(number as u32).map(|f| format!("{f:?}")).as_deref(), Some(call.name));
    }
    assert_eq!(F::of(CALLS.len() as u32), None);
    let manifest = std::env::var_os("CARGO_MANIFEST_DIR").unwrap_or_else(|| env!("CARGO_MANIFEST_DIR").into());
    let lib = std::path::Path::new(&manifest).join("../sdk/lib");
    for (name, text) in [("webaudio_calls.h", calls_h()), ("webaudio_stubs.c", stubs_c())] {
        let path = lib.join(name);
        if std::env::var_os("ZEUS_BLESS").is_some() {
            std::fs::write(&path, &text).unwrap();
        }
        let there = std::fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
        assert!(there == text, "{name} is not what audio/src/calls.rs says: ZEUS_BLESS=1 cargo test");
    }
}

/// The HRTF panning model is the console's own (vendor/web-audio-api,
/// `panner_hrtf.rs`): a source on the right is louder in the right ear and
/// reaches it first, and one straight ahead is the same in both.
#[test]
fn a_3d_source_is_heard_where_it_is() {
    use web_audio_api::context::{BaseAudioContext, OfflineAudioContext};
    use web_audio_api::node::{AudioNode, AudioScheduledSourceNode, PannerNode, PannerOptions, PanningModelType};
    let hear = |x: f32, z: f32| {
        let mut context = OfflineAudioContext::new(2, 4800, 48000.0);
        let panner = PannerNode::new(&context, PannerOptions { panning_model: PanningModelType::HRTF, position_x: x, position_z: z, ..Default::default() });
        panner.connect(&context.destination());
        let mut tone = context.create_oscillator();
        tone.frequency().set_value(3000.0);
        tone.connect(&panner);
        tone.start();
        let heard = context.start_rendering_sync();
        let ear = |channel: usize| {
            let samples = heard.get_channel_data(channel);
            let first = samples.iter().position(|s| s.abs() > 1e-3).unwrap();
            (first, samples.iter().map(|s| s * s).sum::<f32>())
        };
        (ear(0), ear(1))
    };
    // (The listener looks down the negative z axis.)
    let ((left_first, left), (right_first, right)) = hear(1.0, 0.0);
    assert!(right > 4.0 * left, "left {left}, right {right}");
    assert!((20..=34).contains(&(left_first - right_first)), "{left_first} and {right_first}");
    let (left, right) = hear(0.0, -1.0);
    assert_eq!(left, right);
}

/// How long many moving 3D sources take to render: `cargo test --profile
/// checks -p zeus-audio how_long -- --ignored --nocapture`. Each source is
/// an oscillator through a panner, which goes half round the listener or
/// stays where it is; the same with no panner says what of the time is not
/// the panner's.
#[test]
#[ignore]
fn how_long_many_3d_sources_take() {
    use web_audio_api::context::{BaseAudioContext, OfflineAudioContext};
    use web_audio_api::node::{AudioNode, AudioScheduledSourceNode, PannerNode, PannerOptions, PanningModelType};
    const SECONDS: usize = 4;
    let render = |sources: usize, model: Option<PanningModelType>, moving: bool| {
        let mut context = OfflineAudioContext::new(2, SECONDS * 48000, 48000.0);
        for source in 0..sources {
            let mut tone = context.create_oscillator();
            tone.frequency().set_value(110.0 + 7.0 * source as f32);
            match model {
                Some(panning_model) => {
                    let turn = source as f32 / sources as f32 * std::f32::consts::TAU;
                    let options = PannerOptions { panning_model, position_x: turn.sin() * 2.0, position_y: 0.5, position_z: turn.cos() * 2.0, ..Default::default() };
                    let panner = PannerNode::new(&context, options);
                    if moving {
                        panner.position_x().linear_ramp_to_value_at_time(-turn.sin() * 2.0, SECONDS as f64);
                        panner.position_z().linear_ramp_to_value_at_time(-turn.cos() * 2.0, SECONDS as f64);
                    }
                    panner.connect(&context.destination());
                    tone.connect(&panner);
                }
                None => {
                    tone.connect(&context.destination());
                }
            }
            tone.start();
        }
        let started = std::time::Instant::now();
        let rendered = context.start_rendering_sync();
        assert_eq!(rendered.length(), SECONDS * 48000);
        // Microseconds of work for one source's second of sound.
        started.elapsed().as_secs_f64() * 1e6 / (sources * SECONDS) as f64
    };
    render(1, Some(PanningModelType::HRTF), true);
    for sources in [16, 64, 256] {
        let none = render(sources, None, false);
        let (plain, hrtf, still) = (render(sources, Some(PanningModelType::EqualPower), true), render(sources, Some(PanningModelType::HRTF), true), render(sources, Some(PanningModelType::HRTF), false));
        println!(
            "{sources:4} sources, microseconds a source a second: no panner {none:5.0}, moving equal-power {plain:5.0}, moving HRTF {hrtf:5.0}, still HRTF {still:5.0}; a moving HRTF panner alone {:5.0} ({:.0} of them fill one core)",
            hrtf - none,
            1e6 / (hrtf - none).max(1.0)
        );
    }
}

#[test]
fn onended_callbacks_keep_the_address_space_of_the_listener() {
    let e = Engine::new().unwrap();
    let first = Mem::new();
    let mut second = Mem::new();
    second.1 = 1;
    e.shared.events.lock().unwrap().extend([(1, [9, 1], 0), (0, [9, 2], 0), (1, [9, 3], 0)]);
    for (mem, value) in [(&first, 2u64), (&second, 1), (&second, 3)] {
        assert_eq!(e.call(mem, F::Events as u32, &[BASE, 1]), 1);
        assert_eq!(mem.read(BASE + 8, 8).unwrap(), value.to_le_bytes());
    }
    assert_eq!(e.call(&second, F::Events as u32, &[BASE, 1]), 0);
}

#[test]
fn preparation_reservations_snapshots_and_graph_lifetime() {
    let (engine, mem) = (Engine::new().unwrap(), Mem::new());
    let first = engine.prepare(&mem, 10, &[]).unwrap();
    assert_eq!(engine.prepare(&mem, 10, &[]).err(), Some(7));
    drop(first); // A submission that did not get a ticket.
    let c = engine.prepare(&mem, 10, &[]).unwrap()().unwrap();
    let buffer = |frames| engine.prepare(&mem, 11, &[c, 2, frames, f32w(48000.)]);
    assert_eq!(buffer(0).err(), Some(3));
    assert_eq!(buffer(u32::MAX as u64).err(), Some(1));
    let full = buffer(crate::BUFFER_LIMIT / 8).unwrap();
    assert_eq!(buffer(1).err(), Some(1));
    drop(full);
    let b = buffer(4096).unwrap()().unwrap();
    assert_eq!(engine.call(&mem, F::AudioBufferGetLength as u32, &[b]), 4096);
    assert_eq!(engine.call(&mem, F::AudioBufferGetNumberOfChannels as u32, &[b]), 2);

    mem.put_floats(BASE, &[0., 1., 0.25]);
    let wave = engine.prepare(&mem, 12, &[c, 0, BASE, 3, 0]).unwrap();
    mem.put_floats(BASE, &[0.; 3]);
    let wave = wave().unwrap();
    assert_ne!(wave, 0);
    let n = engine.call(&mem, F::BaseAudioContextCreateConvolver as u32, &[c]);
    let old = engine.prepare(&mem, 13, &[n, b]).unwrap();
    let current = engine.prepare(&mem, 13, &[n, b]).unwrap();
    engine.call(&mem, F::Release as u32, &[b]);
    assert_eq!(old(), Err(5));
    assert_eq!(current(), Ok(0));
    let clear = engine.prepare(&mem, 13, &[n, 0]).unwrap();
    engine.call(&mem, F::Release as u32, &[n]);
    assert_eq!(clear(), Err(5));
    let stale = buffer(128).unwrap();
    assert!(engine.control(c as u32, 0));
    assert_eq!(stale(), Err(5));
    let next = engine.prepare(&mem, 10, &[]).unwrap()().unwrap();
    assert_ne!(next, c);
    assert_eq!(engine.state.lock().unwrap().held, 0);
}

#[test]
fn state_notifications_follow_actual_transitions_and_source_waits_share_onended() {
    let rig = Rig::new();
    let (e, c) = (&rig.engine, rig.context);
    rig.listen(|s| !s.is_empty());
    assert!(e.watch_state(0, c, 42, 4));
    assert!(e.watch_state(1, c, 43, 5));
    for command in [1, 1, 2, 2] {
        assert!(e.control(c as u32, command));
    }
    assert!(e.watch_state(1, c, 0, 0));
    let node = rig.call(F::BaseAudioContextCreateOscillator, &[c]);
    rig.ok(F::AudioNodeConnect, &[node, rig.destination, 0, 0]);
    rig.ok(F::AudioScheduledSourceNodeSetOnEnded, &[node, 7, 9]);
    assert_eq!(e.ended(node), Some(false));
    rig.call(F::AudioScheduledSourceNodeStart, &[node, 0]);
    rig.call(F::AudioScheduledSourceNodeStop, &[node, 0]);
    let start = Instant::now();
    while e.ended(node) != Some(true) || e.shared.events.lock().unwrap().len() < 3 {
        assert!(start.elapsed() < Duration::from_secs(3));
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(e.control(c as u32, 0));
    assert!(e.ended(node).is_none());
    let events = e.shared.events.lock().unwrap();
    assert_eq!(events.iter().filter(|v| v.1 == [42, 4]).count(), 3);
    assert_eq!(events.iter().filter(|v| v.1 == [7, 9]).count(), 1);
    assert_eq!(events.len(), 4);
}

#[test]
fn suspending_a_context_that_has_not_rendered_yet_is_a_transition() {
    // No wait for the first render: the context still reads as suspended.
    for commands in [&[1, 2, 0][..], &[1, 1, 2, 2, 0], &[2, 1, 0]] {
        let rig = Rig::new();
        let (e, c) = (&rig.engine, rig.context);
        assert!(e.watch_state(0, c, 42, 4));
        for &command in commands {
            assert!(e.control(c as u32, command));
        }
        assert_eq!(e.shared.events.lock().unwrap().len(), 3, "{commands:?}");
    }
}
