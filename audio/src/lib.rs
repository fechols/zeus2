//! The console's sound: the Web Audio API, as a cartridge calls it
//! through `webaudio.h`, made with the `web-audio-api` crate.
//!
//! # The host's side, all of it
//!
//! ```ignore
//! let audio = zeus_audio::Engine::new()?;
//! // While the cartridge runs, on any of its threads: one function of the
//! // header (its number is its place in `calls.rs`), its arguments as
//! // 64-bit words, and the caller's memory. Returns what the function
//! // returns (0 for none, and for a call refused).
//! let value: u64 = audio.call(&memory, function, &args);
//! // Now and then (once a picture will do): what the cartridge's context
//! // rendered since the last time, as interleaved stereo f32 at 48 kHz in
//! // little-endian bytes, for the host's sound device.
//! let samples: Vec<u8> = audio.take_audio();
//! for refusal in audio.refusals() { /* log */ }
//! ```
//!
//! There is one `AudioContext` at a time, at 48 kHz. It renders on a thread
//! of its own, in real time by the host's clock and into no device: its
//! destination keeps the last quarter of a second for `take_audio`, and
//! drops the oldest past that. A separate decoder starts with the engine,
//! before Turbo pins any ranks. It sleeps until given a file.
//!
//! What a cartridge can and cannot do to the host:
//! - A handle is a number this engine gave (a slot and the slot's
//!   generation), never a host address: one it did not give, or gave and
//!   took back, is refused.
//! - Every pointer is read through [`Memory`]; counts and lengths are
//!   bounded, and so are the objects and the samples a cartridge may hold.
//! - Where the specification has a function throw, the call is refused: it
//!   does nothing and returns 0 ([`Engine::refusals`] says why). The crate
//!   throws by panicking, which is caught here.
//!
//! Nothing here calls the cartridge. An `onended` is an event its library
//! asks for (`Events`), and an AudioWorkletNode's processor runs on a
//! thread of the cartridge's own that waits in `WorkletWait` for each
//! quantum (`worklet.rs`): that call waits without holding the engine.

mod calls;
mod decode;
mod stream;
pub use stream::{Asset, movie_tracks};
mod prepare;
use prepare::build_context;
#[cfg(test)]
mod tests;
mod worker;
mod worklet;

use calls::F;
pub const CREATE_WORKLET: u32 = F::AudioWorkletNodeCreate as u32;
pub const WORKLET_WAIT: u32 = F::WorkletWait as u32;
use std::collections::{HashMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard};
use web_audio_api::context::{AudioContext, AudioContextOptions, AudioContextState, BaseAudioContext};
use web_audio_api::node::*;
use web_audio_api::worklet::{AudioWorkletNode, AudioWorkletNodeOptions};
use web_audio_api::{AudioBuffer, AudioListener, AudioParam, AutomationRate, PeriodicWave, PeriodicWaveOptions};

type R<T> = Result<T, String>;

/// The caller's memory, as its CPU has it.
pub trait Memory {
    /// Address space that owns asynchronous callbacks.
    fn owner(&self) -> usize { 0 }
    /// `len` bytes at `addr`, or None if any of them is not memory.
    fn read(&self, addr: u64, len: usize) -> Option<Vec<u8>>;
    /// False, and nothing written, if any of the bytes is not memory that
    /// can be written.
    fn write(&self, addr: u64, bytes: &[u8]) -> bool;
}

/// Decode a built-in stereo sound without starting a cartridge or a Web Audio
/// context. The result has the same interleaved 48 kHz format as [`Engine::take_audio`].
pub fn decode_stereo(data: &'static [u8], frames: u32) -> Result<Vec<u8>, String> {
    let bytes = u64::from(frames) * 2 * size_of::<f32>() as u64;
    let channels = decode::decode(data, SAMPLE_RATE, bytes)?;
    let [left, right] = channels.as_slice() else { return Err("expected stereo sound".into()) };
    if left.len() != frames as usize || right.len() != left.len() {
        return Err("unexpected sound length".into());
    }
    Ok(left.iter().zip(right).flat_map(|(l, r)| [l, r]).flat_map(|f| f.to_le_bytes()).collect())
}

const SAMPLE_RATE: f32 = 48000.0;
/// The most bytes one read of a cartridge's memory may ask for.
const READ_LIMIT: usize = 1 << 28;
/// The most values in one array of a call (a curve, a response, a wave).
const COUNT_LIMIT: usize = 1 << 16;
/// The most objects a cartridge holds at once.
const OBJECT_LIMIT: usize = 1 << 16;
/// The most bytes of samples in all its AudioBuffers together.
const BUFFER_LIMIT: u64 = 1 << 28;
/// The most inputs, or outputs, of a worklet node, and channels of them
/// together.
const WORKLET_PORTS: usize = 8;
const WORKLET_CHANNELS: usize = 32;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Reads and writes of the caller's memory.
struct Guest<'a>(&'a dyn Memory);

impl Guest<'_> {
    fn bytes(&self, addr: u64, len: usize) -> R<Vec<u8>> {
        if len == 0 {
            return Ok(Vec::new());
        }
        if len > READ_LIMIT {
            return Err(format!("{len} bytes are too many to read at once"));
        }
        self.0.read(addr, len).ok_or_else(|| format!("{len} bytes at {addr:#x} are not the caller's memory"))
    }

    fn floats(&self, addr: u64, count: usize) -> R<Vec<f32>> {
        Ok(self.bytes(addr, count.saturating_mul(4))?.chunks_exact(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).collect())
    }

    fn doubles(&self, addr: u64, count: usize) -> R<Vec<f64>> {
        Ok(self.bytes(addr, count.saturating_mul(8))?.chunks_exact(8).map(|b| f64::from_le_bytes(b.try_into().unwrap())).collect())
    }

    fn put(&self, addr: u64, bytes: &[u8]) -> R<()> {
        if bytes.is_empty() || self.0.write(addr, bytes) { Ok(()) } else { Err(format!("{} bytes at {addr:#x} cannot be written", bytes.len())) }
    }

    fn put_floats(&self, addr: u64, floats: &[f32]) -> R<()> {
        self.put(addr, &floats.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<u8>>())
    }
}

/// A call's arguments.
struct Args<'a>(&'a [u64]);

impl Args<'_> {
    fn u(&self, i: usize) -> R<u64> {
        self.0.get(i).copied().ok_or_else(|| format!("argument {i} is missing"))
    }
    fn n(&self, i: usize) -> R<usize> {
        usize::try_from(self.u(i)?).map_err(|_| "a count is too large".into())
    }
    /// A count of values at a pointer.
    fn count(&self, i: usize) -> R<usize> {
        self.n(i).ok().filter(|&n| n <= COUNT_LIMIT).ok_or_else(|| format!("more than {COUNT_LIMIT} values"))
    }
    fn flag(&self, i: usize) -> R<bool> {
        Ok(self.u(i)? != 0)
    }
    fn f32(&self, i: usize) -> R<f32> {
        Some(f32::from_bits(self.u(i)? as u32)).filter(|f| f.is_finite()).ok_or_else(|| "TypeError: a value is not finite".into())
    }
    fn f64(&self, i: usize) -> R<f64> {
        Some(f64::from_bits(self.u(i)?)).filter(|f| f.is_finite()).ok_or_else(|| "TypeError: a value is not finite".into())
    }
    /// A time: not negative.
    fn time(&self, i: usize) -> R<f64> {
        self.f64(i).and_then(|time| if time >= 0.0 { Ok(time) } else { Err("RangeError: a time is negative".into()) })
    }
    /// One of an enumeration's values, by its number.
    fn pick<T: Copy>(&self, i: usize, values: &[T]) -> R<T> {
        let n = self.n(i)?;
        values.get(n).copied().ok_or_else(|| format!("TypeError: {n} is no value of the enumeration"))
    }
}

/// A value's number in its enumeration.
fn place<T: PartialEq>(values: &[T], value: T) -> u64 {
    values.iter().position(|v| *v == value).unwrap_or(0) as u64
}

// The enumerations, in the order the specification (and the header) lists
// their values.
const COUNT_MODES: [ChannelCountMode; 3] = [ChannelCountMode::Max, ChannelCountMode::ClampedMax, ChannelCountMode::Explicit];
const INTERPRETATIONS: [ChannelInterpretation; 2] = [ChannelInterpretation::Speakers, ChannelInterpretation::Discrete];
const RATES: [AutomationRate; 2] = [AutomationRate::A, AutomationRate::K];
const OSCILLATORS: [OscillatorType; 5] = [OscillatorType::Sine, OscillatorType::Square, OscillatorType::Sawtooth, OscillatorType::Triangle, OscillatorType::Custom];
const BIQUADS: [BiquadFilterType; 8] = [
    BiquadFilterType::Lowpass,
    BiquadFilterType::Highpass,
    BiquadFilterType::Bandpass,
    BiquadFilterType::Lowshelf,
    BiquadFilterType::Highshelf,
    BiquadFilterType::Peaking,
    BiquadFilterType::Notch,
    BiquadFilterType::Allpass,
];
const PANNING_MODELS: [PanningModelType; 2] = [PanningModelType::EqualPower, PanningModelType::HRTF];
const DISTANCE_MODELS: [DistanceModelType; 3] = [DistanceModelType::Linear, DistanceModelType::Inverse, DistanceModelType::Exponential];
const OVERSAMPLES: [OverSampleType; 3] = [OverSampleType::None, OverSampleType::X2, OverSampleType::X4];

macro_rules! kinds {
    ($($name:ident($ty:ty),)*) => {
        enum Kind { $($name($ty)),* }
        impl Kind {
            fn node(&self) -> &dyn AudioNode {
                match self { $(Kind::$name(n) => n),* }
            }
        }
    };
}

kinds! {
    Destination(AudioWorkletNode),
    Worklet(AudioWorkletNode),
    Analyser(AnalyserNode),
    Biquad(BiquadFilterNode),
    BufferSource(AudioBufferSourceNode),
    Compressor(DynamicsCompressorNode),
    ConstantSource(ConstantSourceNode),
    Convolver(ConvolverNode),
    Delay(DelayNode),
    Gain(GainNode),
    Iir(IIRFilterNode),
    Merger(ChannelMergerNode),
    Oscillator(OscillatorNode),
    Panner(PannerNode),
    Splitter(ChannelSplitterNode),
    StereoPanner(StereoPannerNode),
    WaveShaper(WaveShaperNode),
}

/// The node of a handle as one kind of node, or the call is refused.
macro_rules! node_as {
    ($state:expr, $handle:expr, $kind:ident) => {
        match &mut $state.node($handle)?.kind {
            Kind::$kind(node) => node,
            _ => return Err(concat!("not a ", stringify!($kind), " node").into()),
        }
    };
}

/// The same of an AudioScheduledSourceNode, whichever it is.
macro_rules! scheduled {
    ($node:expr, |$n:ident| $then:expr) => {
        match &mut $node.kind {
            Kind::Oscillator($n) => $then,
            Kind::BufferSource($n) => $then,
            Kind::ConstantSource($n) => $then,
            _ => return Err("not an AudioScheduledSourceNode".into()),
        }
    };
}

type EndHandler = Arc<Mutex<Option<(usize, [u64; 2])>>>;

struct Node {
    kind: Kind,
    /// `start` was called: a second is an InvalidStateError, and so is a
    /// `stop` before it.
    started: bool,
    ended: Arc<std::sync::atomic::AtomicBool>,
    onended: EndHandler,
    /// A worklet node's end for the cartridge's thread.
    port: Option<Arc<worklet::Port>>,
}

impl Node {
    fn new(kind: Kind) -> Box<Self> {
        Box::new(Self {
            kind,
            started: false,
            ended: Default::default(),
            onended: Default::default(),
            port: None,
        })
    }
}

enum Object {
    Context,
    Listener(AudioListener),
    Param(AudioParam),
    Buffer(AudioBuffer),
    Wave(PeriodicWave),
    Node(Box<Node>),
}

/// A node's AudioParam of a function of the header, if the node has it.
fn node_param(kind: &Kind, f: F) -> Option<&AudioParam> {
    Some(match (kind, f) {
        (Kind::BufferSource(n), F::AudioBufferSourceNodeGetPlaybackRate) => n.playback_rate(),
        (Kind::BufferSource(n), F::AudioBufferSourceNodeGetDetune) => n.detune(),
        (Kind::ConstantSource(n), F::ConstantSourceNodeGetOffset) => n.offset(),
        (Kind::Gain(n), F::GainNodeGetGain) => n.gain(),
        (Kind::Oscillator(n), F::OscillatorNodeGetFrequency) => n.frequency(),
        (Kind::Oscillator(n), F::OscillatorNodeGetDetune) => n.detune(),
        (Kind::StereoPanner(n), F::StereoPannerNodeGetPan) => n.pan(),
        (Kind::Delay(n), F::DelayNodeGetDelayTime) => n.delay_time(),
        (Kind::Biquad(n), F::BiquadFilterNodeGetFrequency) => n.frequency(),
        (Kind::Biquad(n), F::BiquadFilterNodeGetDetune) => n.detune(),
        (Kind::Biquad(n), F::BiquadFilterNodeGetQ) => n.q(),
        (Kind::Biquad(n), F::BiquadFilterNodeGetGain) => n.gain(),
        (Kind::Compressor(n), F::DynamicsCompressorNodeGetThreshold) => n.threshold(),
        (Kind::Compressor(n), F::DynamicsCompressorNodeGetKnee) => n.knee(),
        (Kind::Compressor(n), F::DynamicsCompressorNodeGetRatio) => n.ratio(),
        (Kind::Compressor(n), F::DynamicsCompressorNodeGetAttack) => n.attack(),
        (Kind::Compressor(n), F::DynamicsCompressorNodeGetRelease) => n.release(),
        (Kind::Panner(n), F::PannerNodeGetPositionX) => n.position_x(),
        (Kind::Panner(n), F::PannerNodeGetPositionY) => n.position_y(),
        (Kind::Panner(n), F::PannerNodeGetPositionZ) => n.position_z(),
        (Kind::Panner(n), F::PannerNodeGetOrientationX) => n.orientation_x(),
        (Kind::Panner(n), F::PannerNodeGetOrientationY) => n.orientation_y(),
        (Kind::Panner(n), F::PannerNodeGetOrientationZ) => n.orientation_z(),
        _ => return None,
    })
}

fn listener_param(l: &AudioListener, f: F) -> Option<&AudioParam> {
    Some(match f {
        F::AudioListenerGetPositionX => l.position_x(),
        F::AudioListenerGetPositionY => l.position_y(),
        F::AudioListenerGetPositionZ => l.position_z(),
        F::AudioListenerGetForwardX => l.forward_x(),
        F::AudioListenerGetForwardY => l.forward_y(),
        F::AudioListenerGetForwardZ => l.forward_z(),
        F::AudioListenerGetUpX => l.up_x(),
        F::AudioListenerGetUpY => l.up_y(),
        F::AudioListenerGetUpZ => l.up_z(),
        _ => return None,
    })
}

/// A handle is 32 bits: its slot's number + 1 in the low 20, and the
/// slot's generation above. A cartridge keeps it in a pointer.
const HANDLE_INDEX_BITS: u32 = 20;
const HANDLE_INDEX: u64 = (1 << HANDLE_INDEX_BITS) - 1;
/// Generations are 1 to this, then 1 again.
const HANDLE_GENERATIONS: u32 = (1 << (32 - HANDLE_INDEX_BITS)) - 1;

#[derive(Default)]
struct Slot {
    object: Option<Object>,
    generation: u32,
    /// The bytes of samples it is counted as holding.
    bytes: u64,
}

fn buffer_bytes(buffer: &AudioBuffer) -> u64 {
    (buffer.number_of_channels() * buffer.length() * 4) as u64
}

/// What the cartridge has made. One lock is around it all.
#[derive(Default)]
struct State {
    /// The context, from the cartridge making one until it closes it.
    context: Option<Arc<AudioContext>>,
    /// The context's handle, kept (as a closed context) after it closes.
    context_handle: u64,
    creating: bool,
    preparing: usize,
    impulses: HashMap<u64, Arc<()>>,
    watchers: HashMap<usize, [u64; 2]>,
    /// The game suspended the context. One that reads as suspended without
    /// that is new, and has not rendered yet.
    asleep: bool,
    destination: u64,
    listener: u64,
    slots: Vec<Slot>,
    free: Vec<usize>,
    /// The handles given for a node's (or the listener's) AudioParams: the
    /// same one each time it is asked for, let go with their owner.
    params: HashMap<(u64, F), u64>,
    /// Bytes of samples in the AudioBuffers.
    held: u64,
    streams: HashMap<u64, Arc<stream::Transport>>,
    decodes: worker::Decodes,
}

/// What other threads than the caller's put things in.
struct Shared {
    /// What the destination took: interleaved stereo.
    audio: Arc<Mutex<Vec<f32>>>,
    /// Rank, callback and userdata, and the context for a state listener
    /// (zero for a scheduled source's onended).
    events: Mutex<VecDeque<(usize, [u64; 2], u64)>>,
    refusals: Mutex<Vec<String>>,
    /// The worklet nodes' ends, by handle: found without `State`'s lock.
    ports: Mutex<HashMap<u64, Arc<worklet::Port>>>,
}

pub struct Engine {
    state: Arc<Mutex<State>>,
    decoder: worker::Decoder,
    shared: Arc<Shared>,
}

impl Engine {
    /// The console's sound at 48 kHz in stereo, silent and idle until the
    /// cartridge makes its AudioContext.
    pub fn new() -> Result<Engine, String> {
        let shared = Shared {
            audio: Arc::new(Mutex::new(Vec::with_capacity(worklet::CAPTURE_LIMIT))),
            events: Mutex::default(),
            refusals: Mutex::default(),
            ports: Mutex::default(),
        };
        let state = Arc::new(Mutex::new(State::default()));
        let decoder = worker::Decoder::new(state.clone())?;
        Ok(Engine { state, decoder, shared: Arc::new(shared) })
    }

    /// Execute context changes on the audio control worker, outside the mixer and game loop.
    pub fn control(&self, handle: u32, command: u32) -> bool {
        let mut state = lock(&self.state);
        let handle = u64::from(handle);
        if state.context_handle != handle || handle == 0 {
            return false;
        }
        let context = state.context.clone();
        let asleep = state.asleep;
        if matches!(command, 0 | 3) {
            state.context.take();
            state.close(&self.shared);
            if command == 3 {
                state.context_handle = 0;
                let _ = state.remove(&self.shared, handle);
            }
        }
        drop(state);
        let Some(context) = context else { return command == 3 };
        let before = context.state();
        match command {
            0 | 3 => context.close_sync(),
            1 => context.suspend_sync(),
            2 => context.resume_sync(),
            _ => return false,
        }
        let after = context.state();
        // A new context reads as suspended until it first renders. Suspended
        // then, it starts and stops: a change, though it reads the same.
        let started = command == 1 && !asleep && before == AudioContextState::Suspended;
        let changed = after != before || (started && after == AudioContextState::Suspended);
        let mut state = lock(&self.state);
        if state.context_handle == handle {
            state.asleep = after == AudioContextState::Suspended;
        }
        if changed {
            if state.context_handle == handle {
                let mut events = lock(&self.shared.events);
                for (&owner, &args) in &state.watchers {
                    if events.len() < 1024 {
                        events.push_back((owner, args, handle));
                    }
                }
            }
        }
        true
    }

    /// Let a released context go at once, so that the next can be made, and
    /// answer what is left to do: stopping its mixer, which can take a while
    /// and belongs on the audio control worker.
    pub fn detach(&self, handle: u64) -> Option<Box<dyn FnOnce() + Send>> {
        let mut state = lock(&self.state);
        if state.context_handle != handle || handle == 0 { return None }
        let context = state.context.take();
        state.close(&self.shared);
        state.context_handle = 0;
        let _ = state.remove(&self.shared, handle);
        drop(state);
        context.map(|context| Box::new(move || context.close_sync()) as Box<dyn FnOnce() + Send>)
    }

    /// Releasing a context may need to stop the mixer. Handles invalidated
    /// by close are inert.
    pub fn release_kind(&self, op: u32, handle: u64) -> Option<bool> {
        if !matches!(F::of(op),Some(F::Release)) {return None}
        let state=lock(&self.state);
        if state.index(handle).is_err() {return Some(false)}
        (state.context_handle==handle).then_some(true)
    }

    pub fn is_decode(op: u32) -> bool {
        matches!(F::of(op), Some(F::BaseAudioContextDecodeAudioDataAsync))
    }
    pub fn decode_shared(&self, owner: usize, context: u64, bytes: Arc<dyn AsRef<[u8]> + Send + Sync>) -> u64 {
        let mut state = lock(&self.state);
        if state.context(context).is_err() { return 0 }
        state.decodes.push(&self.decoder, owner, worker::Encoded(bytes)).unwrap_or(0)
    }

    pub fn is_control(op: u32) -> bool {
        matches!(F::of(op), Some(F::AudioContextClose | F::AudioContextSuspend | F::AudioContextResume))
    }

    /// Call a Web Audio function for this cartridge.
    pub fn call(&self, memory: &dyn Memory, function: u32, args: &[u64]) -> u64 {
        let done = catch_unwind(AssertUnwindSafe(|| {
            let f = F::of(function).ok_or("no such function")?;
            let (guest, a) = (Guest(memory), Args(args));
            if f == F::WorkletWait {
                // Waits, so not under the lock: the node may be let go
                // meanwhile, which ends the wait.
                // No worklet node (any more) is no error: its thread ends.
                let port = lock(&self.shared.ports).get(&a.u(0)?).cloned();
                return port.map_or(Ok(0), |port| port.wait(&guest, a.u(1)?, a.u(2)?, a.u(3)?));
            }
            if f == F::BaseAudioContextDecodeAudioDataAsync {
                let mut state = lock(&self.state);
                state.context(a.u(0)?)?;
                return state.decodes.submit(&self.decoder, &guest, a.u(1)?, a.n(2)?);
            }
            lock(&self.state).dispatch(&self.shared, &guest, f, &a)
        }));
        let why = match done {
            Ok(Ok(value)) => return value,
            Ok(Err(why)) => why,
            // The crate throws the specification's exceptions as panics.
            Err(panic) => panic.downcast_ref::<String>().cloned().or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_else(|| "a panic".into()),
        };
        let mut refusals = lock(&self.shared.refusals);
        if refusals.len() < 64 {
            refusals.push(format!("audio call {function} ({:?}): {why}", F::of(function)));
        }
        0
    }

    /// What the context rendered since the last call: interleaved stereo
    /// f32 at 48 kHz, as little-endian bytes. At most a quarter of a second
    /// is kept (the oldest is dropped); nothing while there is no context
    /// or it is suspended.
    pub fn take_audio(&self) -> Vec<u8> {
        let mut audio = lock(&self.shared.audio);
        let bytes = audio.iter().flat_map(|f| f.to_le_bytes()).collect();
        audio.clear();
        bytes
    }

    /// Why calls were refused since the last time this was asked (the first
    /// 64 of them).
    pub fn refusals(&self) -> Vec<String> {
        std::mem::take(&mut *lock(&self.shared.refusals))
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        let _ = catch_unwind(AssertUnwindSafe(|| lock(&self.state).close(&self.shared)));
    }
}

impl State {
    fn insert(&mut self, object: Object) -> R<u64> {
        let index = match self.free.pop() {
            Some(index) => index,
            None if self.slots.len() < OBJECT_LIMIT => {
                self.slots.push(Slot::default());
                self.slots.len() - 1
            }
            None => return Err(format!("more than {OBJECT_LIMIT} objects")),
        };
        let slot = &mut self.slots[index];
        slot.generation = slot.generation % HANDLE_GENERATIONS + 1;
        slot.object = Some(object);
        Ok((slot.generation as u64) << HANDLE_INDEX_BITS | (index as u64 + 1))
    }

    /// The place in `slots` of a handle's object.
    fn index(&self, handle: u64) -> R<usize> {
        let index = (handle & HANDLE_INDEX) as usize;
        self.slots
            .get(index.wrapping_sub(1))
            .filter(|slot| slot.object.is_some() && (slot.generation as u64) << HANDLE_INDEX_BITS | index as u64 == handle)
            .map(|_| index - 1)
            .ok_or_else(|| format!("{handle:#x} is no object"))
    }

    fn object(&mut self, handle: u64) -> R<&mut Object> {
        let index = self.index(handle)?;
        Ok(self.slots[index].object.as_mut().unwrap())
    }

    fn object_ref(&self, handle: u64) -> R<&Object> {
        Ok(self.slots[self.index(handle)?].object.as_ref().unwrap())
    }

    fn node_ref(&self, handle: u64) -> R<&Node> {
        match self.object_ref(handle)? {
            Object::Node(node) => Ok(node),
            _ => Err(format!("{handle:#x} is no AudioNode")),
        }
    }

    /// Lets go of an object, and of what goes with it.
    fn remove(&mut self, shared: &Shared, handle: u64) -> R<()> {
        let index = self.index(handle)?;
        if let Some(t) = self.streams.remove(&handle) {
            t.close();
        }
        self.impulses.remove(&handle);
        if matches!(self.slots[index].object, Some(Object::Context)) {
            self.watchers.clear();
            lock(&shared.events).retain(|e| e.2 != handle);
        }
        self.slots[index].object = None;
        self.held -= std::mem::take(&mut self.slots[index].bytes);
        self.free.push(index);
        if let Some(port) = lock(&shared.ports).remove(&handle) {
            port.gone.store(true, Ordering::Relaxed);
        }
        // A parameter the program let go of itself is asked for anew: its
        // old handle may by then be another object's.
        self.params.retain(|_, param| *param != handle);
        let params: Vec<u64> = self.params.extract_if(|(owner, _), _| *owner == handle).map(|(_, param)| param).collect();
        for param in params {
            let _ = self.remove(shared, param);
        }
        Ok(())
    }

    /// The context, if the handle is its and it is not closed.
    fn context(&self, handle: u64) -> R<&AudioContext> {
        self.context
            .as_deref()
            .filter(|_| handle == self.context_handle)
            .ok_or_else(|| format!("{handle:#x} is no open AudioContext"))
    }

    fn node(&mut self, handle: u64) -> R<&mut Node> {
        match self.object(handle)? {
            Object::Node(node) => Ok(node),
            _ => Err(format!("{handle:#x} is no AudioNode")),
        }
    }

    fn param(&mut self, handle: u64) -> R<&AudioParam> {
        match self.object(handle)? {
            Object::Param(param) => Ok(param),
            _ => Err(format!("{handle:#x} is no AudioParam")),
        }
    }

    fn buffer(&mut self, handle: u64) -> R<&mut AudioBuffer> {
        match self.object(handle)? {
            Object::Buffer(buffer) => Ok(buffer),
            _ => Err(format!("{handle:#x} is no AudioBuffer")),
        }
    }

    /// A buffer the cartridge may hold, counted.
    fn insert_buffer(&mut self, buffer: AudioBuffer) -> R<u64> {
        let bytes = buffer_bytes(&buffer);
        if self.held + bytes > BUFFER_LIMIT {
            return Err(format!("more than {BUFFER_LIMIT} bytes of samples in AudioBuffers"));
        }
        let handle = self.insert(Object::Buffer(buffer))?;
        let index = self.index(handle)?;
        self.slots[index].bytes = bytes;
        self.held += bytes;
        Ok(handle)
    }

    fn insert_node(&mut self, context: u64, make: impl FnOnce(&AudioContext) -> Kind) -> R<u64> {
        let kind = make(self.context(context)?);
        self.insert(Object::Node(Node::new(kind)))
    }

    /// The handle of an AudioParam of `owner`'s: a new one the first time.
    fn param_handle(&mut self, owner: u64, f: F) -> R<u64> {
        if let Some(handle) = self.params.get(&(owner, f)) {
            return Ok(*handle);
        }
        let param = match self.object(owner)? {
            Object::Node(node) => node_param(&node.kind, f),
            Object::Listener(listener) => listener_param(listener, f),
            _ => None,
        };
        let param = param.ok_or_else(|| format!("{owner:#x} has no such AudioParam"))?.clone();
        let handle = self.insert(Object::Param(param))?;
        self.params.insert((owner, f), handle);
        Ok(handle)
    }

    /// The context closed, and everything made with it let go: its handle
    /// stays, as a closed context's.
    fn close(&mut self, shared: &Shared) {
        for (_, t) in self.streams.drain() {
            t.close();
        }
        for port in lock(&shared.ports).drain() {
            port.1.gone.store(true, Ordering::Relaxed);
        }
        if let Some(context) = self.context.take() {
            context.close_sync();
        }
        let handle = self.context_handle;
        for (index, slot) in self.slots.iter_mut().enumerate() {
            if slot.object.is_some() && index as u64 + 1 != handle & HANDLE_INDEX {
                slot.object = None;
                slot.bytes = 0;
                self.free.push(index);
            }
        }
        self.impulses.clear();
        self.params.clear();
        self.decodes.cancel_all();
        self.held = 0;
        lock(&shared.audio).clear();
    }

    fn dispatch(&mut self, shared: &Arc<Shared>, guest: &Guest, f: F, a: &Args) -> R<u64> {
        // Most functions are of an object: the first argument.
        let this = a.u(0).unwrap_or(0);
        let none = |()| 0;
        Ok(match f {
            F::WorkletWait | F::BaseAudioContextDecodeAudioDataAsync => unreachable!(),
            F::DecodeResult => return self.decode_result(guest.0.owner(), this),
            F::Events => {
                let mut events = lock(&shared.events);
                let owner = guest.0.owner();
                let bytes: Vec<u8> = events.iter().filter(|e| e.0 == owner).take(a.n(1)?)
                    .flat_map(|e| e.1).flat_map(u64::to_le_bytes).collect();
                guest.put(this, &bytes)?;
                let count = bytes.len() / 16;
                let mut left = count;
                events.retain(|e| {
                    if left == 0 || e.0 != owner { return true }
                    left -= 1;
                    false
                });
                count as u64
            }
            F::Release => {
                if [self.destination, self.listener].contains(&this) {
                    return Ok(0);
                }
                if this == self.context_handle {
                    self.close(shared);
                    self.context_handle = 0;
                }
                self.remove(shared, this).map(none)?
            }

            F::AudioContextCreate => {
                if self.creating || self.context.is_some() {
                    return Err("there is an AudioContext already: one at a time".into());
                }
                self.install_context(shared, build_context(shared)?)?
            }
            F::AudioContextClose => {
                self.context(this)?;
                self.close(shared);
                0
            }
            F::AudioContextSuspend => {
                self.context(this)?.suspend_sync();
                self.asleep = true;
                0
            }
            F::AudioContextResume => {
                self.context(this)?.resume_sync();
                self.asleep = false;
                0
            }
            F::AudioContextGetBaseLatency => self.context(this)?.base_latency().to_bits(),
            F::BaseAudioContextGetDestination => self.context(this).map(|_| self.destination)?,
            F::BaseAudioContextGetListener => self.context(this).map(|_| self.listener)?,
            F::BaseAudioContextGetSampleRate => self.context(this)?.sample_rate().to_bits() as u64,
            F::BaseAudioContextGetCurrentTime => self.context(this)?.current_time().to_bits(),
            F::BaseAudioContextGetState => match &self.context {
                Some(context) if this == self.context_handle => place(&[AudioContextState::Suspended, AudioContextState::Running], context.state()),
                _ => 2,
            },
            F::BaseAudioContextCreateBuffer => {
                self.context(this)?;
                let (channels, length, rate) = (a.n(1)?, a.n(2)?, a.f32(3)?);
                if !(1..=32).contains(&channels) || length == 0 || length > u32::MAX as usize || !(8000.0..=96000.0).contains(&rate) {
                    return Err("NotSupportedError: an AudioBuffer of 1 to 32 channels, 1 frame or more, 8000 to 96000 Hz".into());
                }
                if (channels * length * 4) as u64 > BUFFER_LIMIT {
                    return Err(format!("more than {BUFFER_LIMIT} bytes of samples in an AudioBuffer"));
                }
                self.insert_buffer(AudioBuffer::from(vec![vec![0.0; length]; channels], rate))?
            }
            F::BaseAudioContextCreatePeriodicWave => {
                let count = a.count(3)?;
                if !(2..=8192).contains(&count) {
                    return Err("IndexSizeError: a periodic wave of 2 to 8192 terms".into());
                }
                let terms = |at: u64| if at == 0 { Ok(None) } else { guest.floats(at, count).map(Some) };
                let options = PeriodicWaveOptions { real: terms(a.u(1)?)?, imag: terms(a.u(2)?)?, disable_normalization: a.flag(4)? };
                let wave = PeriodicWave::new(self.context(this)?, options);
                self.insert(Object::Wave(wave))?
            }
            F::BaseAudioContextCreateAnalyser => self.insert_node(this, |c| Kind::Analyser(c.create_analyser()))?,
            F::BaseAudioContextCreateBiquadFilter => self.insert_node(this, |c| Kind::Biquad(c.create_biquad_filter()))?,
            F::BaseAudioContextCreateBufferSource => self.insert_node(this, |c| Kind::BufferSource(c.create_buffer_source()))?,
            F::BaseAudioContextCreateChannelMerger => {
                let inputs = a.n(1)?.clamp(1, 32);
                self.insert_node(this, |c| Kind::Merger(c.create_channel_merger(inputs)))?
            }
            F::BaseAudioContextCreateChannelSplitter => {
                let outputs = a.n(1)?.clamp(1, 32);
                self.insert_node(this, |c| Kind::Splitter(c.create_channel_splitter(outputs)))?
            }
            F::BaseAudioContextCreateConstantSource => self.insert_node(this, |c| Kind::ConstantSource(c.create_constant_source()))?,
            F::BaseAudioContextCreateConvolver => self.insert_node(this, |c| Kind::Convolver(c.create_convolver()))?,
            F::BaseAudioContextCreateDelay => {
                let most = a.f64(1)?;
                if !(most > 0.0 && most < 180.0) {
                    return Err("NotSupportedError: maxDelayTime is above 0 and under 180 seconds".into());
                }
                self.insert_node(this, |c| Kind::Delay(c.create_delay(most)))?
            }
            F::BaseAudioContextCreateDynamicsCompressor => self.insert_node(this, |c| Kind::Compressor(c.create_dynamics_compressor()))?,
            F::BaseAudioContextCreateGain => self.insert_node(this, |c| Kind::Gain(c.create_gain()))?,
            F::BaseAudioContextCreateIIRFilter => {
                let (forward, back) = (a.count(2)?, a.count(4)?);
                if !(1..=20).contains(&forward) || !(1..=20).contains(&back) {
                    return Err("NotSupportedError: 1 to 20 coefficients".into());
                }
                let (forward, back) = (guest.doubles(a.u(1)?, forward)?, guest.doubles(a.u(3)?, back)?);
                if forward.iter().all(|f| *f == 0.0) || back[0] == 0.0 || forward.iter().chain(&back).any(|f| !f.is_finite()) {
                    return Err("InvalidStateError: the coefficients make no filter".into());
                }
                self.insert_node(this, |c| Kind::Iir(c.create_iir_filter(forward, back)))?
            }
            F::BaseAudioContextCreateOscillator => self.insert_node(this, |c| Kind::Oscillator(c.create_oscillator()))?,
            F::BaseAudioContextCreatePanner => self.insert_node(this, |c| Kind::Panner(c.create_panner()))?,
            F::BaseAudioContextCreateStereoPanner => self.insert_node(this, |c| Kind::StereoPanner(c.create_stereo_panner()))?,
            F::BaseAudioContextCreateWaveShaper => self.insert_node(this, |c| Kind::WaveShaper(c.create_wave_shaper()))?,
            F::AudioWorkletNodeCreate => {
                let (inputs, outputs, input_channels, output_channels) = (a.n(1)?, a.n(2)?, a.n(3)?, a.n(4)?);
                let fits = |ports: usize, channels: usize| ports <= WORKLET_PORTS && (1..=WORKLET_CHANNELS).contains(&channels) && ports * channels <= WORKLET_CHANNELS;
                if inputs + outputs == 0 || !fits(inputs, input_channels) || !fits(outputs, output_channels) {
                    return Err(format!("NotSupportedError: a worklet of up to {WORKLET_PORTS} inputs and outputs (not none), and {WORKLET_CHANNELS} channels of each together"));
                }
                let (bridge, port) = worklet::pair(inputs, input_channels, outputs, output_channels);
                let options = AudioWorkletNodeOptions {
                    number_of_inputs: inputs,
                    number_of_outputs: outputs,
                    output_channel_count: vec![output_channels; outputs],
                    parameter_data: HashMap::new(),
                    processor_options: bridge,
                    // Each input is mixed to the channels the processor is
                    // given.
                    audio_node_options: AudioNodeOptions {
                        channel_count: input_channels,
                        channel_count_mode: ChannelCountMode::Explicit,
                        channel_interpretation: ChannelInterpretation::Speakers,
                    },
                };
                let handle = self.insert_node(this, |c| Kind::Worklet(AudioWorkletNode::new::<worklet::Bridge>(c, options)))?;
                let port = Arc::new(port);
                self.node(handle)?.port = Some(port.clone());
                lock(&shared.ports).insert(handle, port);
                handle
            }

            F::AudioNodeConnect | F::AudioNodeConnectParam => {
                let (output, input) = (a.n(2)?, if f == F::AudioNodeConnect { a.n(3)? } else { 0 });
                let from = self.node_ref(this)?.kind.node();
                let to: &dyn AudioNode = match self.object_ref(a.u(1)?)? {
                    Object::Param(param) if f == F::AudioNodeConnectParam => param,
                    Object::Node(node) if f == F::AudioNodeConnect => node.kind.node(),
                    _ => return Err("not what a node connects to".into()),
                };
                if output >= from.number_of_outputs() || input >= to.number_of_inputs() {
                    return Err(format!("IndexSizeError: no output {output} to connect to an input {input}"));
                }
                from.connect_from_output_to_input(to, output, input);
                0
            }
            F::AudioNodeDisconnect => self.node(this)?.kind.node().disconnect().pass(),
            F::AudioNodeDisconnectOutput => {
                let output = a.n(1)?;
                self.node(this)?.kind.node().disconnect_output(output).pass()
            }
            F::AudioNodeDisconnectNode | F::AudioNodeDisconnectNodeOutput | F::AudioNodeDisconnectNodeOutputInput => {
                let (from, to) = (self.node_ref(this)?.kind.node(), self.node_ref(a.u(1)?)?.kind.node());
                match f {
                    F::AudioNodeDisconnectNode => from.disconnect_dest(to),
                    F::AudioNodeDisconnectNodeOutput => from.disconnect_dest_from_output(to, a.n(2)?),
                    _ => from.disconnect_dest_from_output_to_input(to, a.n(2)?, a.n(3)?),
                }
                0
            }
            F::AudioNodeGetNumberOfInputs => self.node(this)?.kind.node().number_of_inputs() as u64,
            F::AudioNodeGetNumberOfOutputs => self.node(this)?.kind.node().number_of_outputs() as u64,
            F::AudioNodeGetChannelCount => self.node(this)?.kind.node().channel_count() as u64,
            F::AudioNodeGetChannelCountMode => place(&COUNT_MODES, self.node(this)?.kind.node().channel_count_mode()),
            F::AudioNodeGetChannelInterpretation => place(&INTERPRETATIONS, self.node(this)?.kind.node().channel_interpretation()),
            F::AudioNodeSetChannelCount | F::AudioNodeSetChannelCountMode | F::AudioNodeSetChannelInterpretation => {
                let node = &self.node(this)?.kind;
                // The destination is the console's two speakers, and a
                // worklet's inputs are as its processor was promised them.
                if matches!(node, Kind::Destination(_) | Kind::Worklet(_)) {
                    return Err("InvalidStateError: this node's channels are as they are".into());
                }
                match f {
                    F::AudioNodeSetChannelCount => match a.n(1)? {
                        count @ 1..=32 => node.node().set_channel_count(count),
                        _ => return Err("NotSupportedError: 1 to 32 channels".into()),
                    },
                    F::AudioNodeSetChannelCountMode => node.node().set_channel_count_mode(a.pick(1, &COUNT_MODES)?),
                    _ => node.node().set_channel_interpretation(a.pick(1, &INTERPRETATIONS)?),
                }
                0
            }
            F::AudioDestinationNodeGetMaxChannelCount => {
                node_as!(self, this, Destination);
                2
            }

            F::AudioParamGetValue => self.param(this)?.value().to_bits() as u64,
            F::AudioParamGetDefaultValue => self.param(this)?.default_value().to_bits() as u64,
            F::AudioParamGetMinValue => self.param(this)?.min_value().to_bits() as u64,
            F::AudioParamGetMaxValue => self.param(this)?.max_value().to_bits() as u64,
            F::AudioParamGetAutomationRate => place(&RATES, self.param(this)?.automation_rate()),
            F::AudioParamSetAutomationRate => self.param(this)?.set_automation_rate(a.pick(1, &RATES)?).pass(),
            F::AudioParamSetValue => self.param(this)?.set_value(a.f32(1)?).pass(),
            F::AudioParamSetValueAtTime => self.param(this)?.set_value_at_time(a.f32(1)?, a.time(2)?).pass(),
            F::AudioParamLinearRampToValueAtTime => self.param(this)?.linear_ramp_to_value_at_time(a.f32(1)?, a.time(2)?).pass(),
            F::AudioParamExponentialRampToValueAtTime => {
                let value = a.f32(1)?;
                if value == 0.0 {
                    return Err("RangeError: an exponential ramp to 0".into());
                }
                self.param(this)?.exponential_ramp_to_value_at_time(value, a.time(2)?).pass()
            }
            F::AudioParamSetTargetAtTime => self.param(this)?.set_target_at_time(a.f32(1)?, a.time(2)?, a.time(3)?).pass(),
            F::AudioParamSetValueCurveAtTime => {
                let (count, start, duration) = (a.count(2)?, a.time(3)?, a.time(4)?);
                if count < 2 || duration == 0.0 {
                    return Err("InvalidStateError: a curve of 2 values or more, over more than no time".into());
                }
                let values = guest.floats(a.u(1)?, count)?;
                if values.iter().any(|v| !v.is_finite()) {
                    return Err("TypeError: a value is not finite".into());
                }
                self.param(this)?.set_value_curve_at_time(&values, start, duration).pass()
            }
            F::AudioParamCancelScheduledValues => self.param(this)?.cancel_scheduled_values(a.time(1)?).pass(),
            F::AudioParamCancelAndHoldAtTime => self.param(this)?.cancel_and_hold_at_time(a.time(1)?).pass(),

            F::AudioScheduledSourceNodeStart | F::AudioBufferSourceNodeStartWithOffset | F::AudioBufferSourceNodeStartWithOffsetAndDuration => {
                let node = self.node(this)?;
                if node.started {
                    return Err("InvalidStateError: started already".into());
                }
                let when = a.time(1)?;
                let (flag, callback, shared) = (node.ended.clone(), node.onended.clone(), shared.clone());
                scheduled!(node, |n| n.set_onended(move |_| {
                    flag.store(true, Ordering::Release);
                    if let Some((owner, args)) = *lock(&callback) {
                        let mut events = lock(&shared.events);
                        if events.len() < 1024 { events.push_back((owner, args, 0)); }
                    }
                }));
                match f {
                    F::AudioScheduledSourceNodeStart => scheduled!(node, |n| n.start_at(when)),
                    _ => {
                        let Kind::BufferSource(source) = &mut node.kind else { return Err("not an AudioBufferSourceNode".into()) };
                        match f {
                            F::AudioBufferSourceNodeStartWithOffset => source.start_at_with_offset(when, a.time(2)?),
                            _ => source.start_at_with_offset_and_duration(when, a.time(2)?, a.time(3)?),
                        }
                    }
                }
                node.started = true;
                0
            }
            F::AudioScheduledSourceNodeStop => {
                let node = self.node(this)?;
                if !node.started {
                    return Err("InvalidStateError: not started".into());
                }
                let when = a.time(1)?;
                scheduled!(node, |n| n.stop_at(when)).pass()
            }
            F::AudioScheduledSourceNodeSetOnEnded => {
                let owner = guest.0.owner();
                let node = self.node(this)?;
                scheduled!(node, |_n| ());
                *lock(&node.onended) = (a.u(1)? != 0).then_some((owner, [a.u(1)?, a.u(2)?]));
                0
            }

            F::AudioBufferSourceNodeSetBuffer => {
                let buffer = a.u(1)?;
                let buffer = if buffer == 0 { None } else { Some(self.buffer(buffer)?.clone()) };
                let node = node_as!(self, this, BufferSource);
                match buffer {
                    Some(_) if node.buffer().is_some() => return Err("InvalidStateError: the source has a buffer already".into()),
                    Some(buffer) => node.set_buffer(buffer),
                    None => node.clear_buffer(),
                }
                0
            }
            F::AudioBufferSourceNodeGetLoop => node_as!(self, this, BufferSource).loop_() as u64,
            F::AudioBufferSourceNodeSetLoop => node_as!(self, this, BufferSource).set_loop(a.flag(1)?).pass(),
            F::AudioBufferSourceNodeGetLoopStart => node_as!(self, this, BufferSource).loop_start().to_bits(),
            F::AudioBufferSourceNodeSetLoopStart => node_as!(self, this, BufferSource).set_loop_start(a.f64(1)?).pass(),
            F::AudioBufferSourceNodeGetLoopEnd => node_as!(self, this, BufferSource).loop_end().to_bits(),
            F::AudioBufferSourceNodeSetLoopEnd => node_as!(self, this, BufferSource).set_loop_end(a.f64(1)?).pass(),

            F::AudioBufferSourceNodeGetPlaybackRate
            | F::AudioBufferSourceNodeGetDetune
            | F::ConstantSourceNodeGetOffset
            | F::GainNodeGetGain
            | F::OscillatorNodeGetFrequency
            | F::OscillatorNodeGetDetune
            | F::StereoPannerNodeGetPan
            | F::DelayNodeGetDelayTime
            | F::BiquadFilterNodeGetFrequency
            | F::BiquadFilterNodeGetDetune
            | F::BiquadFilterNodeGetQ
            | F::BiquadFilterNodeGetGain
            | F::DynamicsCompressorNodeGetThreshold
            | F::DynamicsCompressorNodeGetKnee
            | F::DynamicsCompressorNodeGetRatio
            | F::DynamicsCompressorNodeGetAttack
            | F::DynamicsCompressorNodeGetRelease
            | F::PannerNodeGetPositionX
            | F::PannerNodeGetPositionY
            | F::PannerNodeGetPositionZ
            | F::PannerNodeGetOrientationX
            | F::PannerNodeGetOrientationY
            | F::PannerNodeGetOrientationZ
            | F::AudioListenerGetPositionX
            | F::AudioListenerGetPositionY
            | F::AudioListenerGetPositionZ
            | F::AudioListenerGetForwardX
            | F::AudioListenerGetForwardY
            | F::AudioListenerGetForwardZ
            | F::AudioListenerGetUpX
            | F::AudioListenerGetUpY
            | F::AudioListenerGetUpZ => self.param_handle(this, f)?,

            F::OscillatorNodeGetType => place(&OSCILLATORS, node_as!(self, this, Oscillator).type_()),
            F::OscillatorNodeSetType => match a.pick(1, &OSCILLATORS)? {
                OscillatorType::Custom => return Err("InvalidStateError: a custom wave is set with setPeriodicWave".into()),
                value => node_as!(self, this, Oscillator).set_type(value).pass(),
            },
            F::OscillatorNodeSetPeriodicWave => {
                let wave = match self.object(a.u(1)?)? {
                    Object::Wave(wave) => wave.clone(),
                    _ => return Err("not a PeriodicWave".into()),
                };
                node_as!(self, this, Oscillator).set_periodic_wave(wave).pass()
            }
            F::BiquadFilterNodeGetType => place(&BIQUADS, node_as!(self, this, Biquad).type_()),
            F::BiquadFilterNodeSetType => node_as!(self, this, Biquad).set_type(a.pick(1, &BIQUADS)?).pass(),
            F::BiquadFilterNodeGetFrequencyResponse | F::IIRFilterNodeGetFrequencyResponse => {
                let count = a.count(4)?;
                let frequencies = guest.floats(a.u(1)?, count)?;
                let (mut magnitudes, mut phases) = (vec![0.0; count], vec![0.0; count]);
                match &self.node(this)?.kind {
                    Kind::Biquad(node) if f == F::BiquadFilterNodeGetFrequencyResponse => node.get_frequency_response(&frequencies, &mut magnitudes, &mut phases),
                    Kind::Iir(node) if f == F::IIRFilterNodeGetFrequencyResponse => node.get_frequency_response(&frequencies, &mut magnitudes, &mut phases),
                    _ => return Err("not that kind of filter".into()),
                }
                guest.put_floats(a.u(2)?, &magnitudes)?;
                guest.put_floats(a.u(3)?, &phases).map(none)?
            }
            F::DynamicsCompressorNodeGetReduction => node_as!(self, this, Compressor).reduction().to_bits() as u64,

            F::PannerNodeGetPanningModel => place(&PANNING_MODELS, node_as!(self, this, Panner).panning_model()),
            F::PannerNodeSetPanningModel => node_as!(self, this, Panner).set_panning_model(a.pick(1, &PANNING_MODELS)?).pass(),
            F::PannerNodeGetDistanceModel => place(&DISTANCE_MODELS, node_as!(self, this, Panner).distance_model()),
            F::PannerNodeSetDistanceModel => node_as!(self, this, Panner).set_distance_model(a.pick(1, &DISTANCE_MODELS)?).pass(),
            F::PannerNodeGetRefDistance => node_as!(self, this, Panner).ref_distance().to_bits(),
            F::PannerNodeGetMaxDistance => node_as!(self, this, Panner).max_distance().to_bits(),
            F::PannerNodeGetRolloffFactor => node_as!(self, this, Panner).rolloff_factor().to_bits(),
            F::PannerNodeGetConeInnerAngle => node_as!(self, this, Panner).cone_inner_angle().to_bits(),
            F::PannerNodeGetConeOuterAngle => node_as!(self, this, Panner).cone_outer_angle().to_bits(),
            F::PannerNodeGetConeOuterGain => node_as!(self, this, Panner).cone_outer_gain().to_bits(),
            F::PannerNodeSetRefDistance | F::PannerNodeSetMaxDistance | F::PannerNodeSetRolloffFactor | F::PannerNodeSetConeOuterGain => {
                let value = a.f64(1)?;
                let node = node_as!(self, this, Panner);
                match f {
                    F::PannerNodeSetRefDistance if value >= 0.0 => node.set_ref_distance(value),
                    F::PannerNodeSetMaxDistance if value > 0.0 => node.set_max_distance(value),
                    F::PannerNodeSetRolloffFactor if value >= 0.0 => node.set_rolloff_factor(value),
                    F::PannerNodeSetConeOuterGain if (0.0..=1.0).contains(&value) => node.set_cone_outer_gain(value),
                    _ => return Err("RangeError: outside what the attribute may be".into()),
                }
                0
            }
            F::PannerNodeSetConeInnerAngle => node_as!(self, this, Panner).set_cone_inner_angle(a.f64(1)?).pass(),
            F::PannerNodeSetConeOuterAngle => node_as!(self, this, Panner).set_cone_outer_angle(a.f64(1)?).pass(),

            F::ConvolverNodeSetBuffer => {
                let buffer = a.u(1)?;
                let buffer = if buffer == 0 { None } else { Some(self.buffer(buffer)?.clone()) };
                let node = node_as!(self, this, Convolver);
                match buffer {
                    Some(buffer) if ![1, 2, 4].contains(&buffer.number_of_channels()) || buffer.sample_rate() != SAMPLE_RATE => {
                        return Err("NotSupportedError: an impulse response of 1, 2 or 4 channels at the context's rate".into());
                    }
                    Some(buffer) => node.set_buffer(buffer),
                    None => node.clear_buffer(),
                }
                self.impulses.remove(&this);
                0
            }
            F::ConvolverNodeGetNormalize => node_as!(self, this, Convolver).normalize() as u64,
            F::ConvolverNodeSetNormalize => node_as!(self, this, Convolver).set_normalize(a.flag(1)?).pass(),
            F::WaveShaperNodeSetCurve => {
                let count = a.count(2)?;
                let node = node_as!(self, this, WaveShaper);
                if count < 2 || node.curve().is_some() {
                    return Err("InvalidStateError: a curve of 2 values or more, set once".into());
                }
                node.set_curve(guest.floats(a.u(1)?, count)?).pass()
            }
            F::WaveShaperNodeGetOversample => place(&OVERSAMPLES, node_as!(self, this, WaveShaper).oversample()),
            F::WaveShaperNodeSetOversample => node_as!(self, this, WaveShaper).set_oversample(a.pick(1, &OVERSAMPLES)?).pass(),

            F::AnalyserNodeGetFftSize => node_as!(self, this, Analyser).fft_size() as u64,
            F::AnalyserNodeSetFftSize => match a.n(1)? {
                size if size.is_power_of_two() && (32..=32768).contains(&size) => node_as!(self, this, Analyser).set_fft_size(size).pass(),
                _ => return Err("IndexSizeError: a power of two from 32 to 32768".into()),
            },
            F::AnalyserNodeGetFrequencyBinCount => node_as!(self, this, Analyser).frequency_bin_count() as u64,
            F::AnalyserNodeGetMinDecibels => node_as!(self, this, Analyser).min_decibels().to_bits(),
            F::AnalyserNodeSetMinDecibels => node_as!(self, this, Analyser).set_min_decibels(a.f64(1)?).pass(),
            F::AnalyserNodeGetMaxDecibels => node_as!(self, this, Analyser).max_decibels().to_bits(),
            F::AnalyserNodeSetMaxDecibels => node_as!(self, this, Analyser).set_max_decibels(a.f64(1)?).pass(),
            F::AnalyserNodeGetSmoothingTimeConstant => node_as!(self, this, Analyser).smoothing_time_constant().to_bits(),
            F::AnalyserNodeSetSmoothingTimeConstant => node_as!(self, this, Analyser).set_smoothing_time_constant(a.f64(1)?).pass(),
            F::AnalyserNodeGetFloatFrequencyData | F::AnalyserNodeGetFloatTimeDomainData => {
                let mut data = vec![0.0; a.count(2)?];
                let node = node_as!(self, this, Analyser);
                if f == F::AnalyserNodeGetFloatFrequencyData { node.get_float_frequency_data(&mut data) } else { node.get_float_time_domain_data(&mut data) }
                guest.put_floats(a.u(1)?, &data).map(none)?
            }
            F::AnalyserNodeGetByteFrequencyData | F::AnalyserNodeGetByteTimeDomainData => {
                let mut data = vec![0; a.count(2)?];
                let node = node_as!(self, this, Analyser);
                if f == F::AnalyserNodeGetByteFrequencyData { node.get_byte_frequency_data(&mut data) } else { node.get_byte_time_domain_data(&mut data) }
                guest.put(a.u(1)?, &data).map(none)?
            }

            F::AudioBufferGetSampleRate => self.buffer(this)?.sample_rate().to_bits() as u64,
            F::AudioBufferGetLength => self.buffer(this)?.length() as u64,
            F::AudioBufferGetDuration => self.buffer(this)?.duration().to_bits(),
            F::AudioBufferGetNumberOfChannels => self.buffer(this)?.number_of_channels() as u64,
            F::AudioBufferCopyFromChannel | F::AudioBufferCopyToChannel => {
                let (at, count, channel, offset) = (a.u(1)?, a.n(2)?, a.n(3)?, a.n(4)?);
                let buffer = self.buffer(this)?;
                if channel >= buffer.number_of_channels() {
                    return Err(format!("IndexSizeError: no channel {channel}"));
                }
                // As many as both have, from `offset` on.
                let count = count.min(buffer.length().saturating_sub(offset));
                if count == 0 {
                    return Ok(0);
                }
                if f == F::AudioBufferCopyFromChannel {
                    guest.put_floats(at, &buffer.get_channel_data(channel)[offset..][..count])?;
                } else {
                    let samples = guest.floats(at, count)?;
                    buffer.get_channel_data_mut(channel)[offset..][..count].copy_from_slice(&samples);
                }
                0
            }
        })
    }
}

/// What a function that returns nothing returns.
trait Pass {
    fn pass(&self) -> u64 {
        0
    }
}
impl Pass for AudioParam {}
impl Pass for () {}
