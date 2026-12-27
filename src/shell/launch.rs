//! The loading bar. A launch has seven stages (`ipc::stage`), and each has
//! the share of the bar that it took the last time this cartridge was
//! launched. A cartridge new to the console gets shares estimated from
//! its sizes.
use crate::{library::Launched, sandbox::Launching};
use std::{sync::atomic::Ordering::Relaxed, time::Instant};
use zeus_runtime::ipc::{Startup, stage::*};

/// The most of the bar shown before the game's first picture.
const NEARLY: f32 = 0.995;

/// What each stage is expected to take, in milliseconds, for a cartridge
/// that has not been launched here before.
fn estimate(l: &Launching) -> [f32; COUNT] {
    let megabytes = l.cart_bytes.load(Relaxed) as f32 / 1e6;
    let program = l.program_bytes.load(Relaxed) as f32;
    let pipelines = l.pipelines_bytes.load(Relaxed) as f32;
    let shaders = l.shaders.load(Relaxed) as f32;
    let mut ms = [0.; COUNT];
    ms[COPY] = 20. + megabytes * 2.5;
    ms[VERIFY] = 60. + megabytes * 3.;
    // Until the manifest has come, a game of ordinary size.
    ms[COMPILE] = if program == 0. { 120. } else { program / 50e3 };
    ms[DEVICE] = 150.;
    ms[SHADERS] = 1. + shaders * 0.7;
    ms[PIPELINES] = pipelines / 20.;
    ms[GAME] = 1500.;
    ms
}

/// What a finished launch took, to weigh the next one of the same cartridge.
pub fn measured(digest: &str, l: &Launching, startup: &Startup, game_ms: u128) -> Launched {
    let ms = |us: u64| (us / 1000).min(u64::from(u32::MAX)) as u32;
    let mut took = [0; COUNT];
    took[COPY] = l.copy_ms.load(Relaxed);
    took[VERIFY] = l.verify_ms.load(Relaxed);
    took[COMPILE] = ms(startup.compile_us);
    took[DEVICE] = ms(startup.device_us);
    took[SHADERS] = ms(startup.shaders_us);
    took[PIPELINES] = ms(startup.pipelines_us);
    took[GAME] = game_ms.min(u128::from(u32::MAX)) as u32;
    Launched { digest: digest.into(), bytes: l.cart_bytes.load(Relaxed), ms: took }
}

/// A stage with no count of its own goes by the clock: nine tenths of it
/// in the time it is expected to take, and the rest ever more slowly, so
/// that it is never shown as finished before it is.
fn clocked(elapsed_ms: f32, expected_ms: f32) -> f32 {
    let t = elapsed_ms / expected_ms.max(1.);
    if t < 1. { 0.9 * t } else { 0.9 + 0.09 * (1. - (1. - t).exp()) }
}

#[derive(Default)]
pub struct Bar {
    weights: Option<[f32; COUNT]>,
    /// When the stages that go by the clock began.
    device: Option<Instant>,
    game: Option<Instant>,
    shown: f32,
    last: Option<Instant>,
}
impl Bar {
    /// Give the stages their shares. `digest` is known once the cartridge
    /// has been read. Before that, a cartridge of the same size launched
    /// before is taken to be the same one.
    pub fn weigh(&mut self, history: &[Launched], digest: Option<&str>, l: &Launching) {
        let bytes = l.cart_bytes.load(Relaxed);
        let known = match digest {
            Some(digest) => history.iter().find(|h| h.digest == digest),
            None => history.iter().rev().find(|h| bytes != 0 && h.bytes == bytes),
        };
        self.weights = Some(match known {
            Some(h) => h.ms.map(|ms| ms.max(1) as f32),
            None => estimate(l),
        });
    }
    /// How much of the bar is filled, of 1. `ready` is when the game's
    /// process has built everything and the game itself is loading.
    pub fn fraction(&mut self, l: &Launching, ready: bool, now: Instant) -> f32 {
        let weights = self.weights.unwrap_or_else(|| estimate(l));
        let mut parts: [f32; COUNT] = std::array::from_fn(|stage| l.part(stage));
        let since = |from: &mut Option<Instant>| now.duration_since(*from.get_or_insert(now)).as_secs_f32() * 1000.;
        if parts[DEVICE] < 1. && parts[COMPILE] >= 1. {
            parts[DEVICE] = clocked(since(&mut self.device), weights[DEVICE]);
        }
        if ready && !l.reports.load(Relaxed) {
            parts[GAME] = clocked(since(&mut self.game), weights[GAME]);
        }
        // A stage that has begun follows the end of those before it.
        let begun = if ready { GAME } else { parts.iter().rposition(|&p| p > 0.).unwrap_or(0) };
        parts[..begun].fill(1.);
        let done: f32 = weights.iter().zip(parts).map(|(w, p)| w * p).sum();
        let target = (done / weights.iter().sum::<f32>().max(1.)).min(NEARLY);
        // Follow smoothly, and never go back: the shares can change once
        // the cartridge is known.
        let dt = self.last.replace(now).map_or(0., |last| now.duration_since(last).as_secs_f32());
        let step = (target - self.shown) * (1. - (-12. * dt).exp());
        self.shown = self.shown.max(self.shown + step.max(0.));
        self.shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn settle(bar: &mut Bar, l: &Launching, ready: bool, at: Instant) -> f32 {
        // Two readings a long time apart: the bar has caught up with its target.
        bar.fraction(l, ready, at);
        bar.fraction(l, ready, at)
    }
    fn history(ms: [u32; COUNT]) -> Vec<Launched> {
        vec![Launched { digest: "a".into(), bytes: 100, ms }]
    }

    #[test]
    fn stages_fill_their_measured_shares_in_order() {
        let l = Launching::default();
        let mut bar = Bar::default();
        bar.weigh(&history([100, 100, 200, 0, 0, 0, 600]), Some("a"), &l);
        let start = Instant::now();
        let mut at = start;
        let mut next = || {
            at += Duration::from_secs(10);
            at
        };
        assert_eq!(settle(&mut bar, &l, false, next()), 0.);
        l.set(COPY, 500);
        assert!((settle(&mut bar, &l, false, next()) - 0.05).abs() < 0.01);
        // A later stage has begun: the copy is over, whatever was last heard of it.
        l.set(VERIFY, 1000);
        assert!((settle(&mut bar, &l, false, next()) - 0.2).abs() < 0.01);
        l.set(COMPILE, 1000);
        l.set(DEVICE, 1000);
        l.set(PIPELINES, 1000);
        assert!((settle(&mut bar, &l, false, next()) - 0.4).abs() < 0.01);
    }

    #[test]
    fn the_bar_never_goes_back_or_fills_before_the_first_picture() {
        let l = Launching::default();
        let mut bar = Bar::default();
        let at = Instant::now();
        l.set(COPY, 1000);
        bar.fraction(&l, false, at);
        let before = settle(&mut bar, &l, false, at + Duration::from_secs(10));
        // The cartridge turns out to be one whose game loads for a long time.
        bar.weigh(&history([1, 1, 1, 1, 1, 1, 100_000]), Some("a"), &l);
        assert!(before > 0.);
        assert_eq!(settle(&mut bar, &l, false, at + Duration::from_secs(20)), before);
        // Long past the time the game was expected to take.
        bar.fraction(&l, true, at + Duration::from_secs(30));
        let late = settle(&mut bar, &l, true, at + Duration::from_secs(3000));
        assert!(late > before && late < 1.);
    }

    #[test]
    fn a_game_that_reports_is_believed_over_the_clock() {
        let l = Launching::default();
        let mut bar = Bar::default();
        bar.weigh(&history([0, 0, 0, 0, 0, 0, 1000]), Some("a"), &l);
        let at = Instant::now();
        l.reports.store(true, Relaxed);
        l.set(GAME, 250);
        bar.fraction(&l, true, at);
        let shown = settle(&mut bar, &l, true, at + Duration::from_secs(60));
        assert!((shown - 0.25).abs() < 0.01, "{shown}");
    }

    #[test]
    fn a_clocked_stage_is_nearly_done_when_expected_and_never_finished() {
        assert!((clocked(500., 1000.) - 0.45).abs() < 1e-6);
        assert!((clocked(1000., 1000.) - 0.9).abs() < 1e-6);
        assert!(clocked(1e9, 1000.) < 1.);
    }

    #[test]
    fn a_cartridge_of_the_same_size_is_recognized_before_it_is_read() {
        let l = Launching::default();
        l.cart_bytes.store(100, Relaxed);
        let mut bar = Bar::default();
        bar.weigh(&history([7; COUNT]), None, &l);
        assert_eq!(bar.weights, Some([7.; COUNT]));
        // It was another cartridge after all.
        bar.weigh(&history([7; COUNT]), Some("b"), &l);
        assert_ne!(bar.weights, Some([7.; COUNT]));
    }
}
