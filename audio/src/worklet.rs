//! What runs on the render thread: the destination's capture, and an
//! AudioWorkletNode's exchange of quanta with the cartridge's thread.
//! Neither waits or allocates there.

use crate::{Guest, R, lock};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use web_audio_api::worklet::{AudioParamValues, AudioWorkletGlobalScope, AudioWorkletProcessor};

pub const QUANTUM: usize = 128;
/// The most floats kept for `Engine::take_audio`: 94 quanta of two
/// channels, a quarter of a second. Past it the oldest go.
pub const CAPTURE_LIMIT: usize = 94 * QUANTUM * 2;
/// Quanta on their way between the render thread and a worklet's thread:
/// the most the cartridge's processor may fall behind before silence.
const POOL: usize = 8;
/// Fixed scheduling allowance at 48 kHz (5.33 ms). A late processor should
/// produce a short gap, never permanently shift the graph out of sync.
const LATENCY: u64 = 2 * QUANTUM as u64;

/// The destination: what reaches it, as interleaved stereo.
pub struct Capture {
    pub out: Arc<Mutex<Vec<f32>>>,
    /// What `out` was too busy to take.
    pending: Vec<f32>,
}

impl Capture {
    pub fn new(out: Arc<Mutex<Vec<f32>>>) -> Capture {
        Capture { out, pending: Vec::with_capacity(CAPTURE_LIMIT) }
    }
}

/// Room made for `more` floats by dropping the oldest.
fn trim(to: &mut Vec<f32>, more: usize) {
    let over = (to.len() + more).saturating_sub(CAPTURE_LIMIT).min(to.len());
    to.drain(..over);
}

impl AudioWorkletProcessor for Capture {
    type ProcessorOptions = Capture;

    fn constructor(capture: Capture) -> Capture {
        capture
    }

    fn process<'a, 'b>(
        &mut self,
        inputs: &'b [&'a [&'a [f32]]],
        _: &'b mut [&'a mut [&'a mut [f32]]],
        _: AudioParamValues<'b>,
        _: &'b AudioWorkletGlobalScope,
    ) -> bool {
        trim(&mut self.pending, QUANTUM * 2);
        match inputs.first().map(|input| &input[..]) {
            Some([left, right, ..]) => self.pending.extend(left.iter().zip(right.iter()).flat_map(|(l, r)| [*l, *r])),
            Some([mono]) => self.pending.extend(mono.iter().flat_map(|m| [*m, *m])),
            _ => self.pending.extend([0.0; QUANTUM * 2]),
        }
        if let Ok(mut out) = self.out.try_lock() {
            trim(&mut out, self.pending.len());
            out.extend_from_slice(&self.pending);
            self.pending.clear();
        }
        true
    }
}

/// One quantum of a worklet: its inputs' channels, then its outputs', 128
/// floats each.
pub struct Quantum {
    frame: u64,
    samples: Vec<f32>,
}

/// A worklet node's processor on the render thread.
pub struct Bridge {
    to_guest: SyncSender<Quantum>,
    from_guest: Receiver<Quantum>,
    spare: Vec<Quantum>,
    early: Option<Quantum>,
    gone: Arc<AtomicBool>,
    input_channels: usize,
    input_floats: usize,
}

/// The same node's end for the cartridge's thread (`WorkletWait`).
pub struct Port {
    from_render: Mutex<Receiver<Quantum>>,
    to_render: SyncSender<Quantum>,
    /// The quantum the processor is working on.
    held: Mutex<Option<Quantum>>,
    pub gone: Arc<AtomicBool>,
    input_floats: usize,
}

pub fn pair(inputs: usize, input_channels: usize, outputs: usize, output_channels: usize) -> (Bridge, Port) {
    let input_floats = inputs * input_channels * QUANTUM;
    let floats = input_floats + outputs * output_channels * QUANTUM;
    let (to_guest, from_render) = sync_channel(POOL);
    let (to_render, from_guest) = sync_channel(POOL);
    let gone = Arc::new(AtomicBool::new(false));
    let spare = (0..POOL).map(|_| Quantum { frame: 0, samples: vec![0.0; floats] }).collect();
    (
        Bridge { to_guest, from_guest, spare, early: None, gone: gone.clone(), input_channels, input_floats },
        Port { from_render: Mutex::new(from_render), to_render, held: Mutex::new(None), gone, input_floats },
    )
}

impl Bridge {
    fn due(&mut self, now: u64) -> Option<Quantum> {
        // The guest returns quanta in order. The pool bounds the work on
        // this real-time thread even after an arbitrarily long interruption.
        while let Some(q) = self.early.take().or_else(|| self.from_guest.try_recv().ok()) {
            match (q.frame + LATENCY).cmp(&now) {
                std::cmp::Ordering::Less => self.spare.push(q),
                std::cmp::Ordering::Equal => return Some(q),
                std::cmp::Ordering::Greater => {
                    self.early = Some(q);
                    break;
                }
            }
        }
        None
    }
}

impl AudioWorkletProcessor for Bridge {
    type ProcessorOptions = Bridge;

    fn constructor(bridge: Bridge) -> Bridge {
        bridge
    }

    fn process<'a, 'b>(
        &mut self,
        inputs: &'b [&'a [&'a [f32]]],
        outputs: &'b mut [&'a mut [&'a mut [f32]]],
        _: AudioParamValues<'b>,
        scope: &'b AudioWorkletGlobalScope,
    ) -> bool {
        let done = self.due(scope.current_frame);
        let mut from = done.as_ref().map(|q| q.samples[self.input_floats..].chunks_exact(QUANTUM));
        for channel in outputs.iter_mut().flat_map(|output| output.iter_mut()) {
            match from.as_mut().and_then(|from| from.next()) {
                Some(samples) => channel.copy_from_slice(samples),
                None => channel.fill(0.0),
            }
        }
        self.spare.extend(done);
        // This quantum's inputs, for it to work on.
        if let Some(mut quantum) = self.spare.pop() {
            quantum.frame = scope.current_frame;
            let mut to = quantum.samples[..self.input_floats].chunks_exact_mut(QUANTUM);
            for input in inputs {
                for channel in 0..self.input_channels {
                    let Some(to) = to.next() else { break };
                    match input.get(channel) {
                        Some(samples) => to.copy_from_slice(samples),
                        None => to.fill(0.0),
                    }
                }
            }
            if let Err(TrySendError::Full(quantum) | TrySendError::Disconnected(quantum)) = self.to_guest.try_send(quantum) {
                self.spare.push(quantum);
            }
        }
        !self.gone.load(Ordering::Relaxed)
    }
}

impl Port {
    /// Hands in what the processor wrote at `outputs` for the quantum it
    /// held, then waits for the next and stores its inputs at `inputs` and
    /// its frame at `frame`. 0 once the node is gone.
    pub fn wait(&self, guest: &Guest, inputs: u64, outputs: u64, frame: u64) -> R<u64> {
        let mut held = lock(&self.held);
        let mut refused = Ok(());
        if let Some(mut quantum) = held.take() {
            let to = &mut quantum.samples[self.input_floats..];
            match guest.floats(outputs, to.len()) {
                Ok(samples) => to.copy_from_slice(&samples),
                Err(why) => {
                    to.fill(0.0);
                    refused = Err(why);
                }
            }
            // Never full: there are no more quanta than it has room for.
            let _ = self.to_render.try_send(quantum);
        }
        refused?;
        let from_render = lock(&self.from_render);
        let quantum = loop {
            if self.gone.load(Ordering::Relaxed) {
                return Ok(0);
            }
            match from_render.recv_timeout(Duration::from_millis(50)) {
                Ok(quantum) => break quantum,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Ok(0),
            }
        };
        let stored = guest.put_floats(inputs, &quantum.samples[..self.input_floats]).and_then(|()| guest.put(frame, &quantum.frame.to_le_bytes()));
        *held = Some(quantum);
        stored.map(|()| 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_quanta_never_shift_later_audio() {
        let (mut bridge, port) = pair(0, 1, 1, 1);
        let mut stalled = Vec::new();
        // Five minutes at 48 kHz. Include a full pool and a burst of late
        // completions each second, then check every subsequent deadline.
        let frames = 5 * 60 * 48000 / QUANTUM as u64;
        for n in 0..frames {
            let phase = n % 375;
            let now = n * QUANTUM as u64;
            if phase == 36 {
                for q in stalled.drain(..) {
                    port.to_render.try_send(q).unwrap();
                }
            }
            let out = bridge.due(now);
            if n < 2 || (22..38).contains(&phase) {
                assert!(out.is_none(), "stale output at {n}");
            } else {
                let q = out.expect("missed recovery deadline");
                assert_eq!(q.frame + LATENCY, now);
                bridge.spare.push(q);
            }
            if let Some(mut q) = bridge.spare.pop() {
                q.frame = now;
                if (20..36).contains(&phase) {
                    stalled.push(q);
                } else {
                    port.to_render.try_send(q).unwrap();
                }
            }
        }
    }
}
