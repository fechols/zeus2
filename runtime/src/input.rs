//! Input has its own pipe and clock. Waiting for a game frame or the GPU
//! never holds this lock. Each consumer uses its own sequence cursor.
use super::*;
use ipc::{EVENT_BYTES, INPUT_HZ, InputTick};
use std::sync::Condvar;

#[derive(Default)]
pub(super) struct Feed {
    pub state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
pub(super) struct State {
    pub hidden: bool,
    closed: bool,
    history: VecDeque<Arc<InputTick>>,
    pub events: Vec<VecDeque<u8>>,
    // Preserve one-tick Start and Select taps for slower gamepad readers.
    taps: Vec<[u8; 4]>,
}

impl State {
    pub fn latest(&self) -> Option<&InputTick> {
        self.history.back().map(AsRef::as_ref)
    }
    fn after(&self, cursor: u64) -> Option<Arc<InputTick>> {
        if self.hidden || self.latest()?.sequence <= cursor {
            return None;
        }
        let i = self.history.partition_point(|s| s.sequence <= cursor);
        self.history.get(i).cloned()
    }
    pub fn gamepads(&mut self, rank: usize) -> Vec<u8> {
        let mut pads = self.latest().map_or_else(Vec::new, |t| t.gamepads.clone());
        for (pad, taps) in pads
            .chunks_exact_mut(ipc::GAMEPAD_BYTES)
            .zip(std::mem::take(&mut self.taps[rank]))
        {
            for i in 0..2 {
                if taps & (1 << i) != 0 {
                    let at = 112 + (8 + i) * 16;
                    pad[at..at + 2].fill(1);
                    pad[at + 8..at + 16].copy_from_slice(&1f64.to_le_bytes());
                }
            }
        }
        pads
    }
    fn publish(&mut self, mut sample: InputTick) {
        // Keep a slow listener bounded. Each rank has a separate event
        // cursor; samples are immutable and shared by all readers.
        let visibility = self.hidden != sample.hidden;
        self.hidden = sample.hidden;
        for taps in &mut self.taps {
            for (mask, pad) in taps.iter_mut().zip(sample.gamepads.chunks_exact(ipc::GAMEPAD_BYTES)) {
                if pad[68] == 0 {
                    *mask = 0
                }
                for i in 0..2 {
                    if pad[112 + (8 + i) * 16] != 0 {
                        *mask |= 1 << i
                    }
                }
            }
        }
        for queue in &mut self.events {
            if visibility {
                queue.extend(event(ipc::VISIBILITYCHANGE))
            }
            queue.extend(&sample.events);
            let excess = queue.len().saturating_sub(ipc::MAX_EVENTS * EVENT_BYTES);
            queue.drain(..excess);
        }
        if self.history.len() == INPUT_HZ as usize {
            self.history.pop_front();
        }
        if visibility
            && !sample.hidden
            && let Some(pause) = self.latest()
        {
            // A tick reader sleeps while paused. Give it the synthetic
            // releases too so a key cannot stick across a pause.
            sample.events.splice(..0, pause.events.iter().copied());
        }
        if visibility || sample.hidden {
            self.history.clear()
        }
        self.history.push_back(Arc::new(sample));
    }
}
fn event(ty: u32) -> [u8; EVENT_BYTES] {
    let mut r = [0; EVENT_BYTES];
    r[..4].copy_from_slice(&ty.to_le_bytes());
    r
}

impl Feed {
    pub fn new(n: usize) -> Self {
        let state = State {
            taps: vec![[0; 4]; n],
            events: vec![VecDeque::new(); n],
            ..Default::default()
        };
        Self {
            state: Mutex::new(state),
            changed: Condvar::new(),
        }
    }

    pub fn close(&self) {
        self.state.lock().unwrap().closed = true;
        self.changed.notify_all();
    }

    pub fn before(&self, frame: &Frame) {
        let state = self.state.lock().unwrap();
        let mut state = self
            .changed
            .wait_while(state, |s| {
                !s.closed && !frame.quit && s.latest().map_or(0, |t| t.sequence) < frame.sequence
            })
            .unwrap();
        if frame.quit {
            let hidden = state.hidden;
            state.hidden = true;
            state.closed = true;
            for queue in &mut state.events {
                queue.clear();
                if !hidden {
                    queue.extend(event(ipc::VISIBILITYCHANGE))
                }
                queue.extend(event(ipc::PAGEHIDE));
            }
            self.changed.notify_all();
        }
    }

    pub fn start(sh: &Arc<Shared>, mut rx: File, mut tx: File) -> Result<()> {
        let shared = sh.clone();
        std::thread::Builder::new().name("input".into()).spawn(move || {
            let mut read = || -> Result<()> {
                loop {
                    let sample: InputTick = ipc::read(&mut rx, 1 << 20)?;
                    if sample.sequence == 0 {
                        shared.finish();
                        return Ok(());
                    }
                    if !sample.preview && shared.preview.load(Acquire) {
                        shared.jobs.choose(&shared)?;
                    }
                    {
                        let mut state = shared.input.state.lock().unwrap();
                        if !state.closed {
                            state.publish(sample)
                        }
                        shared.input.changed.notify_all();
                    }
                    if shared.launch.live {
                        let audio = shared.audio.take_audio();
                        let sensors = shared.wanted_sensors();
                        ipc::write(
                            &mut tx,
                            &ipc::DeviceOutput {
                                audio,
                                sensors,
                            },
                        )?;
                    }
                }
            };
            if let Err(e) = read() {
                let closed = shared.input.state.lock().unwrap().closed;
                if !closed {
                    shared.fail(format!("input stream: {e:#}"))
                }
            }
        })?;
        Ok(())
    }
}

pub(super) fn tick(c: &mut Call<'_>, a: &[u64]) -> Result<u64> {
    let mut bytes = [0; 8];
    c.memory.read(a[0], &mut bytes)?;
    let cursor = u64::from_le_bytes(bytes);
    let feed = &c.data.input;
    let sample = {
        let mut state = feed.state.lock().unwrap();
        loop {
            if state.closed {
                return Ok(0);
            }
            if let Some(t) = state.after(cursor) {
                break t;
            }
            if a[1] == 0 {
                return Ok(0);
            }
            state = feed.changed.wait(state).unwrap();
        }
    };
    const PADS: usize = 4 * ipc::GAMEPAD_BYTES;
    const MOTION: usize = ipc::SENSORS * ipc::SENSOR_BYTES;
    let mut header = [0; 16 + PADS + MOTION + 8];
    header[..8].copy_from_slice(&sample.sequence.to_le_bytes());
    header[8..16].copy_from_slice(&sample.timestamp.to_le_bytes());
    if !sample.gamepads.is_empty() {
        header[16..16 + PADS].copy_from_slice(&sample.gamepads)
    }
    if !sample.sensors.is_empty() {
        header[16 + PADS..16 + PADS + MOTION].copy_from_slice(&sample.sensors)
    }
    let n = (sample.events.len() / EVENT_BYTES).min(ipc::MAX_EVENTS);
    header[16 + PADS + MOTION..][..4].copy_from_slice(&(n as u32).to_le_bytes());
    c.memory.write(a[0], &header)?;
    c.memory
        .write(a[0] + header.len() as u64, &sample.events[..n * EVENT_BYTES])?;
    Ok(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pause_cancels_held_controls_for_both_kinds_of_reader() {
        let feed = Feed::new(1);
        let mut s = feed.state.lock().unwrap();
        s.publish(InputTick {
            sequence: 1,
            ..Default::default()
        });
        s.publish(InputTick {
            sequence: 2,
            hidden: true,
            events: event(2).to_vec(),
            ..Default::default()
        });
        assert!(s.after(1).is_none());
        s.publish(InputTick {
            sequence: 3,
            ..Default::default()
        });
        assert_eq!(s.after(1).unwrap().events, event(2));
        assert_eq!(s.events[0].len(), EVENT_BYTES * 3);
    }

    #[test]
    fn start_tap_reaches_legacy_pollers_once_each() {
        let feed = Feed::new(2);
        let mut s = feed.state.lock().unwrap();
        let mut gamepads = vec![0; 4 * ipc::GAMEPAD_BYTES];
        let at = 112 + 16 * 9;
        gamepads[68] = 1;
        gamepads[at] = 1;
        s.publish(InputTick {
            sequence: 1,
            gamepads: gamepads.clone(),
            ..Default::default()
        });
        gamepads[at] = 0;
        s.publish(InputTick {
            sequence: 2,
            gamepads,
            ..Default::default()
        });
        for rank in 0..2 {
            assert_eq!(s.gamepads(rank)[at], 1);
            assert_eq!(s.gamepads(rank)[at], 0);
        }
        assert_eq!(s.after(1).unwrap().gamepads[at], 0);
    }

    #[test]
    fn two_independent_readers_capture_a_stick_pulse_between_pictures() {
        let mut s = State {
            events: vec![VecDeque::new(); 2],
            ..Default::default()
        };
        for sequence in 1..=4 {
            let mut gamepads = vec![0; 4 * ipc::GAMEPAD_BYTES];
            let x: f64 = if matches!(sequence, 2 | 3) { 1. } else { 0. };
            gamepads[80..88].copy_from_slice(&x.to_le_bytes());
            s.publish(InputTick {
                sequence,
                gamepads,
                timestamp: (sequence - 1) as f64 * 1000. / 120.,
                events: event(sequence as u32).to_vec(),
                ..Default::default()
            });
        }
        for rank in 0..2 {
            let mut held = 0.;
            for i in 0..4 {
                let tick = s.after(i).unwrap();
                held += f64::from_le_bytes(tick.gamepads[80..88].try_into().unwrap()) / 120.;
                assert_eq!(s.events[rank].pop_front().unwrap(), (i + 1) as u8);
                s.events[rank].drain(..EVENT_BYTES - 1);
            }
            assert_eq!(held, 1. / 60.);
            assert!(s.after(4).is_none());
        }
        for sequence in 5..=130 {
            s.publish(InputTick {
                sequence,
                ..Default::default()
            });
        }
        assert_eq!(s.after(0).unwrap().sequence, 11);
    }
}
