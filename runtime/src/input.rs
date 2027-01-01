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
    pub width: u32,
    pub hidden: bool,
    locked: bool,
    pub locks: std::collections::HashMap<u32, usize>,
    sensor_state: Vec<[u8; ipc::SENSORS]>,
    sensor_sequence: u64,
    closed: bool,
    history: VecDeque<Arc<InputTick>>,
    pub events: Vec<VecDeque<u8>>,
    // Preserve one-tick Start and Select taps for slower gamepad readers.
    taps: Vec<[u16; 4]>,
}

impl State {
    fn resize(&mut self, width: u32) {
        if width != 0 && width != self.width {
            self.width = width;
            for rank in 0..self.events.len() {
                self.push(rank, event(ipc::RESIZE));
            }
        }
    }

    fn push(&mut self, rank: usize, record: [u8; EVENT_BYTES]) {
        let q = &mut self.events[rank];
        if q.len() >= ipc::MAX_EVENTS * EVENT_BYTES {
            q.drain(..EVENT_BYTES);
        }
        q.extend(record);
    }

    pub fn lock_error(&mut self, rank: usize) {
        let mut e = event(ipc::POINTERLOCKERROR);
        e[8] = self.locked as u8;
        self.push(rank, e);
    }
    pub fn lock_result(&mut self, id: u32, ok: bool) {
        if let Some(rank) = self.locks.remove(&id)
            && !ok
        {
            self.lock_error(rank);
        }
    }
    pub fn stop_sensor(&mut self, rank: usize, sensor: usize) {
        self.sensor_state[rank][sensor] = 0;
        let q = &mut self.events[rank];
        // Drop undelivered notifications without touching the raw tick history.
        let mut offset = 0;
        while offset < q.len() {
            if (ipc::SENSORACTIVATE..=ipc::SENSORERROR).contains(&u32::from(q[offset])) && q[offset + 8] == sensor as u8
            {
                q.drain(offset..offset + EVENT_BYTES);
            } else {
                offset += EVENT_BYTES;
            }
        }
    }
    // Synthesize once per game turn from the most recent acknowledged sample.
    fn notify_sensors(&mut self, wanted: &[std::sync::atomic::AtomicU8]) {
        let Some(sample) = self.history.back().cloned() else {
            return;
        };
        if sample.hidden || sample.preview || self.sensor_sequence == sample.sequence {
            return;
        }
        self.sensor_sequence = sample.sequence;
        for (rank, mask) in wanted.iter().enumerate() {
            let active = mask.load(Relaxed) & sample.sampled_sensors;
            for sensor in 0..ipc::SENSORS {
                if active & (1 << sensor) == 0 {
                    continue;
                }
                let start = sensor * ipc::SENSOR_BYTES;
                let reading = sample
                    .sensors
                    .get(start..start + ipc::SENSOR_BYTES)
                    .filter(|r| r[24..] != [0; 8]);
                let status = if reading.is_some() {
                    ipc::SENSORACTIVATE
                } else {
                    ipc::SENSORERROR
                };
                let mut e = event(status);
                e[8] = sensor as u8;
                if let Some(r) = reading {
                    e[16..48].copy_from_slice(r)
                } else {
                    e[12] = 4
                } // WEB_REFUSED
                if self.sensor_state[rank][sensor] != status as u8 {
                    self.sensor_state[rank][sensor] = status as u8;
                    self.push(rank, e);
                }
                if reading.is_some() {
                    e[..4].copy_from_slice(&ipc::SENSORREADING.to_le_bytes());
                    self.push(rank, e);
                }
            }
        }
    }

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
            for i in 0..16 {
                if taps & (1 << i) != 0 {
                    let at = 112 + i * 16;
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
            for (n, (mask, pad)) in taps
                .iter_mut()
                .zip(sample.gamepads.chunks_exact(ipc::GAMEPAD_BYTES))
                .enumerate()
            {
                if pad[68] == 0 {
                    *mask = 0;
                    continue;
                }
                if let Some(mapped) = sample.taps {
                    *mask |= mapped[n];
                    continue;
                }
                for i in 0..2 {
                    if pad[112 + (8 + i) * 16] != 0 {
                        *mask |= 1 << (8 + i)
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
            sensor_state: vec![[0; ipc::SENSORS]; n],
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

    pub fn before(&self, frame: &Frame, sensors: &[std::sync::atomic::AtomicU8]) {
        let state = self.state.lock().unwrap();
        let mut state = self
            .changed
            .wait_while(state, |s| {
                !s.closed && !frame.quit && s.latest().map_or(0, |t| t.sequence) < frame.sequence
            })
            .unwrap();
        for &(id, ref result) in &frame.device_results {
            state.lock_result(id, matches!(result, ipc::DeviceResult::Complete));
        }
        if !frame.quit && state.locked != frame.locked {
            state.locked = frame.locked;
            let mut e = event(ipc::POINTERLOCKCHANGE);
            e[8] = frame.locked as u8;
            for rank in 0..state.events.len() {
                state.push(rank, e);
            }
        }
        if !frame.quit && !frame.pump {
            state.resize(frame.width);
            state.notify_sensors(sensors);
        }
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
                            shared.physics.pause(sample.hidden);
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
    fn resize_reaches_each_rank_once_per_new_width() {
        let feed = Feed::new(2);
        let mut state = feed.state.lock().unwrap();
        state.width = 1280;
        for width in [0, 1280, 1720, 1720, 0] {
            state.resize(width);
        }
        assert_eq!(state.width, 1720);
        for q in &state.events {
            assert_eq!(q.len(), EVENT_BYTES);
            assert_eq!(q[0], ipc::RESIZE as u8);
        }
    }

    #[test]
    fn notifications_are_per_rank_and_do_not_change_tick_history() {
        use std::sync::atomic::AtomicU8;
        let feed = Feed::new(2);
        let mut s = feed.state.lock().unwrap();
        let wanted = [AtomicU8::new(1), AtomicU8::new(2)];
        for sequence in 1..=2 {
            let mut sensors = vec![0; 64];
            sensors[24..32].copy_from_slice(&(sequence as f64).to_le_bytes());
            s.publish(InputTick {
                sequence,
                sensors,
                sampled_sensors: 3,
                ..Default::default()
            });
        }
        s.notify_sensors(&wanted);
        s.notify_sensors(&wanted);
        assert_eq!(s.events[0].len(), 2 * EVENT_BYTES);
        assert_eq!(s.events[0][0], 16);
        assert_eq!(s.events[0][EVENT_BYTES], 17);
        assert_eq!(s.events[1][0], 18);
        assert_eq!(s.events[1][8], 1);
        assert_eq!(s.events[1].len(), EVENT_BYTES);
        assert!(s.after(0).unwrap().events.is_empty());
        assert!(s.after(1).unwrap().events.is_empty());
        s.stop_sensor(0, 0);
        assert!(s.events[0].is_empty());
        s.locks.insert(5, 0);
        s.lock_result(5, false);
        s.lock_result(5, false);
        assert_eq!(s.events[0].len(), EVENT_BYTES);
        assert_eq!(s.events[0][0], 20);
        assert_eq!(s.events[1].len(), EVENT_BYTES);
    }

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
