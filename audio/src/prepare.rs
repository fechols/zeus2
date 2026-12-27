//! Game-thread validation and reservations. Only publication needs the graph lock.
use super::*;

type Built = (AudioContext, AudioWorkletNode, AudioListener);

pub(super) fn build_context(shared: &Shared) -> R<Built> {
    let context = AudioContext::try_new(AudioContextOptions {
        sample_rate: Some(SAMPLE_RATE),
        sink_id: "none".into(),
        ..Default::default()
    })
    .map_err(|e| e.to_string())?;
    // The destination is the engine's own node: what comes in
    // is kept for `take_audio`.
    let capture = AudioWorkletNode::new::<worklet::Capture>(
        &context,
        AudioWorkletNodeOptions {
            number_of_inputs: 1,
            number_of_outputs: 0,
            output_channel_count: Vec::new(),
            parameter_data: HashMap::new(),
            processor_options: worklet::Capture::new(shared.audio.clone()),
            audio_node_options: AudioNodeOptions {
                channel_count: 2,
                channel_count_mode: ChannelCountMode::Explicit,
                channel_interpretation: ChannelInterpretation::Speakers,
            },
        },
    );
    let listener = context.listener();
    Ok((context, capture, listener))
}

impl State {
    pub(super) fn install_context(
        &mut self,
        shared: &Shared,
        (context, capture, listener): Built,
    ) -> R<u64> {
        if self.context_handle != 0 {
            let _ = self.remove(shared, self.context_handle);
        }
        self.context = Some(Arc::new(context));
        self.asleep = false;
        self.context_handle = self.insert(Object::Context)?;
        self.destination = self.insert(Object::Node(Node::new(Kind::Destination(capture))))?;
        self.listener = self.insert(Object::Listener(listener))?;
        Ok(self.context_handle)
    }
}

const QUOTA: u64 = 1;
const INVALID: u64 = 3;
const ABORTED: u64 = 5;
const BUSY: u64 = 7;

pub type Job = Box<dyn FnOnce() -> Result<u64, u64> + Send>;

/// Also rolls back if the runtime cannot reserve a result ticket.
struct Reservation {
    state: Arc<Mutex<State>>,
    context: u64,
    bytes: u64,
}
impl Drop for Reservation {
    fn drop(&mut self) {
        let mut s = lock(&self.state);
        s.preparing -= 1;
        if self.context == 0 {
            s.creating = false;
        } else if s.context_handle == self.context && s.context.is_some() {
            s.held -= self.bytes;
        }
    }
}

enum Request {
    Context,
    Buffer(usize, usize, f32),
    Wave(PeriodicWaveOptions),
    Impulse(u64, Option<AudioBuffer>, bool, Arc<()>),
}

impl Engine {
    pub fn watch_state(&self, owner: usize, handle: u64, callback: u64, user: u64) -> bool {
        let mut s = lock(&self.state);
        if handle == 0 || s.context_handle != handle {
            return false;
        }
        lock(&self.shared.events).retain(|e| e.0 != owner || e.2 != handle);
        if callback == 0 {
            s.watchers.remove(&owner);
        } else {
            s.watchers.insert(owner, [callback, user]);
        }
        true
    }

    pub fn ended(&self, handle: u64) -> Option<bool> {
        let s = lock(&self.state);
        let n = s.node_ref(handle).ok()?;
        matches!(
            n.kind,
            Kind::BufferSource(_) | Kind::ConstantSource(_) | Kind::Oscillator(_)
        )
        .then(|| n.ended.load(Ordering::Acquire))
    }

    pub fn prepare(&self, memory: &dyn Memory, op: u32, args: &[u64]) -> Result<Job, u64> {
        let mut s = lock(&self.state);
        if s.preparing >= 16 {
            return Err(BUSY);
        }
        let mut bytes = 0;
        let mut handle = s.context_handle;
        let request = match (op, args) {
            (10, []) => {
                if s.creating || s.context.is_some() {
                    return Err(BUSY);
                }
                handle = 0;
                s.creating = true;
                Request::Context
            }
            (11, &[c, ch, len, rate]) if s.context(c).is_ok() => {
                let rate = f32::from_bits(rate as u32);
                if !(1..=32).contains(&ch)
                    || !(1..=u32::MAX as u64).contains(&len)
                    || !(8000.0..=96000.0).contains(&rate)
                {
                    return Err(INVALID);
                }
                bytes = ch * len * 4;
                Request::Buffer(ch as usize, len as usize, rate)
            }
            (12, &[c, re, im, count, disable])
                if s.context(c).is_ok() && (2..=8192).contains(&count) && disable <= 1 =>
            {
                let terms = |at| {
                    if at == 0 {
                        Ok(None)
                    } else {
                        Guest(memory)
                            .floats(at, count as usize)
                            .map(Some)
                            .map_err(|_| INVALID)
                    }
                };
                Request::Wave(PeriodicWaveOptions {
                    real: terms(re)?,
                    imag: terms(im)?,
                    disable_normalization: disable != 0,
                })
            }
            (13, &[node, b]) => {
                let Kind::Convolver(n) = &s.node_ref(node).map_err(|_| INVALID)?.kind else {
                    return Err(INVALID);
                };
                let normalize = n.normalize();
                let buffer = if b == 0 {
                    None
                } else {
                    let buffer = s.buffer(b).map_err(|_| INVALID)?;
                    if ![1, 2, 4].contains(&buffer.number_of_channels())
                        || buffer.sample_rate() != SAMPLE_RATE
                    {
                        return Err(INVALID);
                    }
                    bytes = buffer_bytes(buffer);
                    Some(buffer.clone())
                };
                let token = Arc::new(());
                if s.held + bytes > BUFFER_LIMIT {
                    return Err(QUOTA);
                }
                s.impulses.insert(node, token.clone());
                Request::Impulse(node, buffer, normalize, token)
            }
            _ => return Err(INVALID),
        };
        if s.held + bytes > BUFFER_LIMIT {
            return Err(QUOTA);
        }
        s.held += bytes;
        s.preparing += 1;
        let mut reservation = Reservation {
            state: self.state.clone(),
            context: handle,
            bytes,
        };
        let context = s.context.clone();
        let shared = self.shared.clone();
        Ok(Box::new(move || {
            let state = reservation.state.clone();
            let current = || {
                let s = lock(&state);
                if handle != 0 && (s.context_handle != handle || s.context.is_none()) {
                    Err(ABORTED)
                } else {
                    Ok(s)
                }
            };
            let result = catch_unwind(AssertUnwindSafe(|| {
                drop(current()?);
                match request {
                    Request::Context => {
                        let built = build_context(&shared).map_err(|_| INVALID)?;
                        current()?
                            .install_context(&shared, built)
                            .map_err(|_| QUOTA)
                    }
                    Request::Buffer(ch, len, rate) => {
                        let buffer = AudioBuffer::from(vec![vec![0.; len]; ch], rate);
                        let mut s = current()?;
                        s.held -= std::mem::take(&mut reservation.bytes);
                        s.insert_buffer(buffer).map_err(|_| QUOTA)
                    }
                    Request::Wave(options) => {
                        let wave = PeriodicWave::new(context.as_deref().ok_or(ABORTED)?, options);
                        current()?.insert(Object::Wave(wave)).map_err(|_| QUOTA)
                    }
                    Request::Impulse(node, buffer, normalize, token) => {
                        let valid = |s: &State| {
                            s.impulses
                                .get(&node)
                                .is_some_and(|id| Arc::ptr_eq(id, &token))
                        };
                        if !valid(&*current()?) {
                            return Err(ABORTED);
                        }
                        let impulse = buffer
                            .map(|b| ConvolverNode::prepare_buffer(b, normalize, SAMPLE_RATE));
                        let mut s = current()?;
                        if !valid(&s) {
                            return Err(ABORTED);
                        }
                        s.impulses.remove(&node);
                        let Kind::Convolver(n) = &mut s.node(node).map_err(|_| ABORTED)?.kind
                        else {
                            return Err(ABORTED);
                        };
                        if let Some(i) = impulse {
                            n.install_buffer(i)
                        } else {
                            n.clear_buffer()
                        }
                        Ok(0)
                    }
                }
            }))
            .unwrap_or(Err(INVALID));
            drop(reservation);
            result
        }))
    }
}
