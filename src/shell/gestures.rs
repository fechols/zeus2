//! Reserve Guide, Start+Select on one pad and a long Start for the shell.
//! Sample every poll and deliver a short press only on a game frame.
use super::{HOLD, Instant, input::GAMEPAD_BYTES};

const SELECT: u8 = 1;
const START: u8 = 2;
const GUIDE: u8 = 4;
const BUTTONS: [(usize, u8); 3] = [(8, SELECT), (9, START), (16, GUIDE)];

#[derive(Default)]
struct Pad {
    armed: bool,
    neutral: bool,
    down: u8,
    since: Option<Instant>,
    taps: u8,
}

#[derive(Default)]
pub(super) struct Gestures([Pad; 4]);

impl Gestures {
    pub fn poll(&mut self, pads: &[u8], now: Instant, playing: bool) -> bool {
        let mut toggle = false;
        for (pad, record) in self.0.iter_mut().zip(pads.as_chunks::<GAMEPAD_BYTES>().0) {
            if record[68] == 0 {
                *pad = Pad::default();
                continue;
            }
            // Wait for the launch or resume press to clear on each pad.
            // Another player can already play with a different controller.
            if !pad.neutral {
                pad.neutral = record[80..112].as_chunks::<8>().0.iter().all(|v| f64::from_le_bytes(*v).abs() < 0.25)
                    && record[112..].chunks_exact(16).all(|b| b[0] == 0);
            }
            let mut down = 0;
            for (button, bit) in BUTTONS {
                if record[112 + button * 16] != 0 {
                    down |= bit;
                }
            }
            // Reconnect, launch and menu transitions require a fresh press.
            if !pad.armed {
                pad.armed = down == 0;
                continue;
            }
            let long = (pad.down | down) & START != 0
                && now.duration_since(*pad.since.get_or_insert(now)) >= HOLD;
            if down & GUIDE != 0 || down == (START | SELECT) || long {
                toggle = true;
                *pad = Pad::default();
                continue;
            }
            if down & START == 0 {
                pad.since = None;
            }
            pad.taps = if playing && pad.neutral {
                pad.taps | (pad.down & !down)
            } else {
                0
            };
            pad.down = down;
        }
        toggle
    }

    /// Consume all reserved taps while typing, even on simultaneous pads.
    pub fn keyboard_start(&mut self) -> bool {
        let mut accept = false;
        for pad in &mut self.0 {
            accept |= std::mem::take(&mut pad.taps) & START != 0;
        }
        accept
    }

    pub fn progress(&self) -> f32 {
        self.0
            .iter()
            .filter_map(|p| p.since)
            .map(|t| t.elapsed().as_secs_f32() / HOLD.as_secs_f32())
            .fold(0., f32::max)
    }

    pub fn frame(&mut self, pads: &[u8]) -> Vec<u8> {
        let mut out = pads.to_vec();
        for (pad, record) in self
            .0
            .iter_mut()
            .zip(out.as_chunks_mut::<GAMEPAD_BYTES>().0)
        {
            if !pad.neutral {
                record[80..].fill(0);
                continue;
            }
            for (button, bit) in BUTTONS {
                let at = 112 + button * 16;
                record[at..at + 16].fill(0);
                if pad.taps & bit != 0 {
                    record[at..at + 2].fill(1);
                    record[at + 8..at + 16].copy_from_slice(&1f64.to_le_bytes());
                }
            }
            pad.taps = 0;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(a: u8, b: u8) -> Vec<u8> {
        let mut v = vec![0; GAMEPAD_BYTES * 2];
        for (r, bits) in v.as_chunks_mut::<GAMEPAD_BYTES>().0.iter_mut().zip([a, b]) {
            r[68] = 1;
            for (button, bit) in BUTTONS {
                r[112 + button * 16] = u8::from(bits & bit != 0);
            }
        }
        v
    }

    #[test]
    fn launch_and_resume_wait_for_each_pad_separately() {
        let mut g = Gestures::default();
        let t = Instant::now();
        let mut pads = sample(0, 0);
        pads[112] = 1;
        pads[96..104].copy_from_slice(&1f64.to_le_bytes());
        g.poll(&pads, t, true);
        pads[GAMEPAD_BYTES + 112] = 1;
        g.poll(&pads, t, true);
        let frame = g.frame(&pads);
        assert_eq!(frame[68], 1);
        assert_eq!(frame[112], 0);
        assert_eq!(frame[GAMEPAD_BYTES + 112], 1);
        pads[112] = 0;
        g.poll(&pads, t, true);
        assert_eq!(&g.frame(&pads)[96..104], &[0; 8]);
        g.poll(&sample(0, 0), t, true);
        assert_eq!(g.frame(&pads), pads);
    }

    #[test]
    fn taps_survive_slow_frames_and_do_not_combine_across_pads() {
        let mut g = Gestures::default();
        let t = Instant::now();
        let zero = sample(0, 0);
        let split = sample(START, SELECT);
        g.poll(&zero, t, true);
        assert!(!g.poll(&split, t, true));
        assert_eq!(g.frame(&split), zero);
        assert!(!g.poll(&zero, t, true));
        g.poll(&zero, t, true);
        let taps = g.frame(&zero);
        assert_eq!(taps[112 + 9 * 16], 1);
        assert_eq!(taps[GAMEPAD_BYTES + 112 + 8 * 16], 1);
        assert_eq!(g.frame(&zero), zero);
    }

    #[test]
    fn keyboard_accepts_only_a_short_start_once() {
        let t = Instant::now();
        let zero = sample(0, 0);
        let mut g = Gestures::default();
        g.poll(&zero, t, true);
        assert!(!g.poll(&sample(START, START), t, true));
        assert!(!g.keyboard_start());
        assert!(!g.poll(&zero, t, true));
        assert!(g.keyboard_start());
        assert!(!g.keyboard_start());
        assert_eq!(g.frame(&zero), zero);
        for buttons in [START, START | SELECT] {
            g.poll(&zero, t, true);
            let toggle = g.poll(&sample(buttons, 0), t, true);
            assert!(toggle || g.poll(&sample(buttons, 0), t + HOLD, true));
            g.poll(&zero, t + HOLD, true);
            assert!(!g.keyboard_start());
        }
    }

    #[test]
    fn gestures_are_consumed_until_released() {
        let t = Instant::now();
        let zero = sample(0, 0);
        for gesture in [START, START | SELECT, GUIDE] {
            let mut g = Gestures::default();
            let held = sample(0, gesture);
            assert!(!g.poll(&held, t, true));
            g.poll(&zero, t, true);
            assert_eq!(g.poll(&held, t, true), gesture != START);
            assert_eq!(g.poll(&held, t + HOLD, true), gesture == START);
            assert!(!g.poll(&held, t + HOLD, false));
            assert!(!g.poll(&zero, t + HOLD, true));
            assert_eq!(g.frame(&zero), zero);
            g.poll(&sample(START, 0), t, true);
            g.poll(&vec![0; zero.len()], t, true);
            assert!(!g.poll(&zero, t + HOLD, true));
            assert_eq!(g.frame(&zero), zero);
        }
    }
}
