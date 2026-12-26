//! The `HRTF` panning model, from arithmetic alone: no table of measured
//! impulse responses, and no convolution. (Zeus: this file is not upstream's.)
//!
//! It is the structural model of C. P. Brown and R. O. Duda, "A Structural
//! Model for Binaural Sound Synthesis", IEEE Transactions on Speech and Audio
//! Processing 6(5), 1998, without its shoulder echo (which they left out of
//! their own tests). A sound reaches each ear through three parts:
//!
//! 1. the outer ear, which adds five echoes within 0.7 ms of the sound. How
//!    late each comes says how high the source is, and whether it is in
//!    front or behind;
//! 2. the way around a head that is a sphere, which takes longer to the far
//!    ear (Woodworth's formula);
//! 3. the head's shadow: a filter of one pole and one zero that lifts the
//!    high frequencies at the ear facing the source and cuts them at the
//!    other.
//!
//! The echoes are the same for both ears, so they are made once. The numbers
//! of parts 2 and 3 are the paper's; the echoes' are its Table I as it is
//! commonly reproduced.
//!
//! Where the source is heard changes once a render quantum. Over the quantum
//! every coefficient then goes from its old value to its new one in a
//! straight line, and the sound at each old delay fades into the sound at
//! the new one, so a moving source glides and never clicks. All of it is
//! short runs of samples with no branch in them, which the compiler turns
//! into AVX2 or NEON code; only the shadow filter's feedback, one multiply
//! and add a sample, goes sample by sample.

use std::f32::consts::{FRAC_1_SQRT_2, FRAC_PI_2, PI};

use crate::RENDER_QUANTUM_SIZE;

/// The head's radius in metres, and the speed of sound in metres a second.
const HEAD_RADIUS: f32 = 0.0875;
const SPEED_OF_SOUND: f32 = 343.;
/// Where an ear is: this far round from straight ahead.
const EAR_AZIMUTH: f32 = 100. * PI / 180.;
/// The head shadow's deepest cut of the high frequencies, and the angle
/// from the ear at which it is.
const ALPHA_MIN: f32 = 0.1;
const THETA_MIN: f32 = 150. * PI / 180.;
/// The outer ear's echoes: how strong, then how late in samples at 44.1 kHz
/// as `a * cos(azimuth / 2) * sin(d * (90° - elevation)) + b`.
const ECHOES: [(f32, f32, f32, f32); 5] = [
    (0.5, 1., 2., 1.),
    (-1., 5., 4., 0.5),
    (0.5, 5., 7., 0.5),
    (-0.25, 5., 11., 0.5),
    (0.25, 5., 13., 0.5),
];
/// The latest an echo comes, in samples at 44.1 kHz.
const ECHO_LIMIT: f32 = 18.;
const ECHO_RATE: f32 = 44_100.;

/// What one direction and distance ask of the filters.
#[derive(Clone, Copy)]
struct Target {
    /// How late each echo is, in samples.
    echoes: [f32; 5],
    /// Per ear (left, right): how late the sound is, in samples, and the
    /// shadow filter's two feed-forward coefficients.
    delay: [f32; 2],
    b0: [f32; 2],
    b1: [f32; 2],
    gain: f32,
}

const N: usize = RENDER_QUANTUM_SIZE;

/// How far through the quantum each sample is: 1/128 to 1.
const WAY: [f32; N] = {
    let mut way = [0.; N];
    let mut n = 0;
    while n < N {
        way[n] = (n + 1) as f32 / N as f32;
        n += 1;
    }
    way
};

/// Adds to `sum` the quantum that begins at `samples[history]`, `delay`
/// samples late (each sample between the two it falls between) and `weight`
/// times as loud: two plain runs of samples, which the compiler makes
/// vector code of.
#[inline(always)]
fn add_delayed(sum: &mut [f32; N], samples: &[f32], history: usize, delay: f32, weight: &[f32; N]) {
    let whole = delay as usize;
    let part = delay - whole as f32;
    let start = history - whole;
    let newer: &[f32; N] = samples[start..start + N].try_into().unwrap();
    let older: &[f32; N] = samples[start - 1..start - 1 + N].try_into().unwrap();
    for n in 0..N {
        sum[n] += weight[n] * (newer[n] + (older[n] - newer[n]) * part);
    }
}

/// The same for a delay that goes from `from` to `to` over the quantum: the
/// sound at the old delay fades into the sound at the new one. A delay that
/// stays is read once.
#[inline(always)]
fn add_gliding(sum: &mut [f32; N], samples: &[f32], history: usize, from: f32, to: f32, strength: f32) {
    if from == to {
        add_delayed(sum, samples, history, to, &[strength; N]);
    } else {
        let (mut out, mut into) = ([0.; N], [0.; N]);
        for n in 0..N {
            into[n] = strength * WAY[n];
            out[n] = strength - into[n];
        }
        add_delayed(sum, samples, history, from, &out);
        add_delayed(sum, samples, history, to, &into);
    }
}

/// Internal state of the HRTF renderer
pub(crate) struct HrtfState {
    sample_rate: f32,
    /// The shadow filter's pole, the same for every direction.
    a1: f32,
    /// What came in, and what the outer ear made of it: the last samples of
    /// the quanta before, then this quantum's.
    input: Vec<f32>,
    heard: Vec<f32>,
    input_history: usize,
    heard_history: usize,
    /// The shadow filters' memory, per ear: the last sample in and out.
    x1: [f32; 2],
    y1: [f32; 2],
    /// Where the last quantum ended.
    last: Option<Target>,
    output_interleaved: Vec<(f32, f32)>,
    tail: usize,
}

impl HrtfState {
    pub(crate) fn new(sample_rate: f32) -> Self {
        let beta = 2. * SPEED_OF_SOUND / HEAD_RADIUS;
        let a1 = (beta - 2. * sample_rate) / (beta + 2. * sample_rate);
        // The longest delays, and two samples more to read between.
        let input_history = (ECHO_LIMIT * sample_rate / ECHO_RATE).ceil() as usize + 2;
        let around = HEAD_RADIUS / SPEED_OF_SOUND * sample_rate * (1. + FRAC_PI_2);
        let heard_history = around.ceil() as usize + 2;
        // How long the shadow filter rings on, down to -100 dB.
        let ringing = (1e-5f32.ln() / a1.abs().max(1e-6).ln()).ceil() as usize;

        Self {
            sample_rate,
            a1,
            input: vec![0.; input_history + RENDER_QUANTUM_SIZE],
            heard: vec![0.; heard_history + RENDER_QUANTUM_SIZE],
            input_history,
            heard_history,
            x1: [0.; 2],
            y1: [0.; 2],
            last: None,
            output_interleaved: vec![(0., 0.); RENDER_QUANTUM_SIZE],
            tail: input_history + heard_history + ringing,
        }
    }

    /// What a source in the direction `[x, y, z]` (a unit vector: x to the
    /// right, y up, z ahead) asks of the filters.
    fn target(&self, direction: [f32; 3], gain: f32) -> Target {
        let [x, y, z] = direction;
        let rate = self.sample_rate;

        // The outer ear, in the paper's coordinates: the angle to the side,
        // and the angle round the axis through the ears (0 ahead, 90° above,
        // 180° behind, and on to 270° below).
        let side = x.clamp(-1., 1.).asin();
        let mut round = y.atan2(z);
        if round < -FRAC_PI_2 {
            round += 2. * PI;
        }
        let echoes = ECHOES.map(|(_, a, b, d)| {
            let late = a * (side / 2.).cos() * (d * (FRAC_PI_2 - round)).sin() + b;
            late.clamp(0., ECHO_LIMIT) * rate / ECHO_RATE
        });

        // The head, for each ear.
        let beta = 2. * SPEED_OF_SOUND / HEAD_RADIUS;
        let (mut delay, mut b0, mut b1) = ([0.; 2], [0.; 2], [0.; 2]);
        for (ear, side) in [-1f32, 1.].into_iter().enumerate() {
            // The angle between the source and the ear.
            let cos = (x * side * EAR_AZIMUTH.sin() + z * EAR_AZIMUTH.cos()).clamp(-1., 1.);
            let angle = cos.acos();
            // Straight to an ear that faces the source, round the head to
            // one that does not; and the radius more, so that none is early.
            let way = if angle < FRAC_PI_2 { -cos } else { angle - FRAC_PI_2 };
            delay[ear] = HEAD_RADIUS / SPEED_OF_SOUND * rate * (1. + way);
            let alpha = (1. + ALPHA_MIN / 2.) + (1. - ALPHA_MIN / 2.) * (angle / THETA_MIN * PI).cos();
            b0[ear] = (beta + 2. * alpha * rate) / (beta + 2. * rate);
            b1[ear] = (beta - 2. * alpha * rate) / (beta + 2. * rate);
        }

        // As loud as equal-power panning has a source straight ahead.
        Target { echoes, delay, b0, b1, gain: gain * FRAC_1_SQRT_2 }
    }

    pub(crate) fn process(
        &mut self,
        source: &[f32],
        new_distance_gain: f32,
        projected_source: [f32; 3],
    ) -> &[(f32, f32)] {
        let to = self.target(projected_source, new_distance_gain);
        // (The first quantum has nowhere to come from.)
        let from = self.last.unwrap_or(to);
        self.last = Some(to);

        // The quanta before move down, and this one comes in after them.
        let (ih, hh) = (self.input_history, self.heard_history);
        self.input.copy_within(N.., 0);
        self.heard.copy_within(N.., 0);
        let fresh = &mut self.input[ih..];
        let count = source.len().min(N);
        fresh[..count].copy_from_slice(&source[..count]);
        fresh[count..].fill(0.);

        // The outer ear: the sound, and its echoes.
        let input = &self.input[..];
        let mut heard: [f32; N] = input[ih..].try_into().unwrap();
        for (echo, (strength, ..)) in ECHOES.iter().enumerate() {
            add_gliding(&mut heard, input, ih, from.echoes[echo], to.echoes[echo], *strength);
        }
        self.heard[hh..].copy_from_slice(&heard);

        // The head: to each ear in its own time, through its own shadow.
        let heard = &self.heard[..];
        let a1 = self.a1;
        let mut ears = [[0.; N]; 2];
        for ear in 0..2 {
            let mut x = [0.; N];
            add_gliding(&mut x, heard, hh, from.delay[ear], to.delay[ear], 1.);
            // The filter's feed-forward half, and the distance's gain: each
            // sample by itself.
            let (b0, b0_step) = (from.b0[ear], to.b0[ear] - from.b0[ear]);
            let (b1, b1_step) = (from.b1[ear], to.b1[ear] - from.b1[ear]);
            let (gain, gain_step) = (from.gain, to.gain - from.gain);
            let v = &mut ears[ear];
            v[0] = (gain + gain_step * WAY[0]) * ((b0 + b0_step * WAY[0]) * x[0] + (b1 + b1_step * WAY[0]) * self.x1[ear]);
            for n in 1..N {
                v[n] = (gain + gain_step * WAY[n]) * ((b0 + b0_step * WAY[n]) * x[n] + (b1 + b1_step * WAY[n]) * x[n - 1]);
            }
            self.x1[ear] = x[N - 1];
            // Its feedback half: each sample from the one before.
            let mut y = self.y1[ear];
            for sample in v.iter_mut() {
                y = *sample - a1 * y;
                *sample = y;
            }
            self.y1[ear] = y;
        }
        for (n, out) in self.output_interleaved.iter_mut().enumerate() {
            *out = (ears[0][n], ears[1][n]);
        }

        &self.output_interleaved
    }

    /// How long the filters still sound after the last of the input.
    pub(crate) fn tail_time_samples(&self) -> usize {
        self.tail
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A click through the filters from one direction: both ears' answers.
    fn click(direction: [f32; 3]) -> (Vec<f32>, Vec<f32>) {
        let mut state = HrtfState::new(48_000.);
        let mut source = [0.; RENDER_QUANTUM_SIZE];
        source[0] = 1.;
        let (mut left, mut right) = (Vec::new(), Vec::new());
        for quantum in 0..3 {
            let input = if quantum == 0 { source } else { [0.; RENDER_QUANTUM_SIZE] };
            for (l, r) in state.process(&input, 1., direction) {
                left.push(*l);
                right.push(*r);
            }
        }
        (left, right)
    }

    fn first(samples: &[f32]) -> usize {
        samples.iter().position(|s| s.abs() > 1e-4).unwrap()
    }

    fn energy(samples: &[f32]) -> f32 {
        samples.iter().map(|s| s * s).sum()
    }

    #[test]
    fn ahead_is_the_same_in_both_ears() {
        let (left, right) = click([0., 0., 1.]);
        assert_eq!(left, right);
        // A steady sound comes through as loud as equal-power panning's.
        let sum: f32 = left.iter().sum();
        assert!((sum - FRAC_1_SQRT_2).abs() < 1e-3, "{sum}");
    }

    #[test]
    fn the_near_ear_is_first_and_louder() {
        let (left, right) = click([1., 0., 0.]);
        // 0.0875 m / 343 m/s * (1 + 100° - 90° in radians + cos 10°): 30
        // samples at 48 kHz between the ears.
        let apart = first(&left) - first(&right);
        assert!((28..=31).contains(&apart), "{apart} samples apart");
        assert!(energy(&right) > 4. * energy(&left));
        // And the other way round.
        let (other_left, other_right) = click([-1., 0., 0.]);
        assert_eq!((left, right), (other_right, other_left));
    }

    #[test]
    fn height_and_behind_change_the_echoes() {
        let ahead = click([0., 0., 1.]).0;
        for direction in [[0., 1., 0.], [0., 0., -1.], [0., -FRAC_1_SQRT_2, FRAC_1_SQRT_2]] {
            let there = click(direction).0;
            let differs = ahead.iter().zip(&there).any(|(a, b)| (a - b).abs() > 0.01);
            assert!(differs, "{direction:?}");
        }
    }

    #[test]
    fn a_moving_source_does_not_click() {
        // A steady input from a source that jumps from one side to the
        // other: no sample is far from the one before it.
        let mut state = HrtfState::new(48_000.);
        let source = [1.; RENDER_QUANTUM_SIZE];
        let mut left = Vec::new();
        for quantum in 0..8 {
            let x = if quantum < 4 { 1. } else { -1. };
            left.extend(state.process(&source, 1., [x, 0., 0.]).iter().map(|(l, _)| *l));
        }
        let settled = &left[RENDER_QUANTUM_SIZE..];
        let jump = settled.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0., f32::max);
        assert!(jump < 0.05, "a step of {jump}");
    }

    #[test]
    fn silence_follows_the_tail() {
        let mut state = HrtfState::new(48_000.);
        assert!(state.tail_time_samples() < 2 * RENDER_QUANTUM_SIZE);
        state.process(&[1.; RENDER_QUANTUM_SIZE], 1., [1., 0., 0.]);
        state.process(&[0.; RENDER_QUANTUM_SIZE], 1., [1., 0., 0.]);
        let after = state.process(&[0.; RENDER_QUANTUM_SIZE], 1., [1., 0., 0.]);
        assert!(after.iter().all(|(l, r)| l.abs() < 1e-4 && r.abs() < 1e-4));
    }

    /// How long the filters themselves take: `cargo test --release --lib
    /// how_long -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn how_long_a_quantum_takes() {
        let mut state = HrtfState::new(48_000.);
        let source: [f32; RENDER_QUANTUM_SIZE] = std::array::from_fn(|n| (n as f32 * 0.1).sin());
        const QUANTA: usize = 375 * 200;
        let started = std::time::Instant::now();
        let mut sum = 0.;
        for quantum in 0..QUANTA {
            let turn = quantum as f32 * 0.001;
            let out = state.process(&source, 1., [turn.sin(), 0.2, turn.cos()]);
            sum += out[0].0 + out[127].1;
        }
        let each = started.elapsed().as_secs_f64() / QUANTA as f64;
        println!("{:.0} ns a quantum, {:.0} us a source a second ({sum})", each * 1e9, each * 375. * 1e6);
    }
}
