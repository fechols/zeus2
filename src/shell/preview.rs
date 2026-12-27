//! The selected game's process belongs to the shelf until Play. Only Play
//! may transfer it to the foreground and authorize its storage broker.
use super::*;
use crate::library::Item;

pub const QUIET: f32 = 0.35;
const IDLE: Duration = Duration::from_secs(8);
const FADE_TIME: f32 = 0.300;

/// Smooth at the audio sample rate, independent of presentation cadence.
pub fn gain(bytes: &mut [u8], level: &mut f32, target: f32) {
    if *level == 1. && target == 1. {
        return;
    }
    for frame in bytes.as_chunks_mut::<8>().0 {
        let step = 1. / (48000. * 0.160);
        *level += (target - *level).clamp(-step, step);
        for sample in frame.as_chunks_mut::<4>().0 {
            let value = f32::from_le_bytes(*sample) * *level;
            sample.copy_from_slice(&value.to_le_bytes());
        }
    }
}

#[derive(Default)]
struct Spectate {
    since: Option<Instant>,
    last: Option<Instant>,
    hidden: bool,
    fade: f32,
    requested: bool,
}

impl Spectate {
    /// Return true when this input belongs only to the transition back.
    fn update(&mut self, now: Instant, activity: bool, reduced: bool) -> bool {
        let delta = now.duration_since(self.last.replace(now).unwrap_or(now)).as_secs_f32();
        let wake = self.hidden && activity;
        if activity {
            self.since = Some(now);
        }
        let idle = now.duration_since(*self.since.get_or_insert(now));
        self.hidden = !wake && (self.hidden || self.requested || idle >= IDLE);
        self.requested = false;
        let step = if reduced { 1. } else { delta / FADE_TIME };
        self.fade = (self.fade + if self.hidden { step } else { -step }).clamp(0., 1.);
        wake
    }
}

#[derive(Default)]
pub(super) struct Preview {
    opening: Option<Opening>,
    running: Option<Player>,
    retired: Option<Session>,
    // Retain this key after a fault or normal exit. Never repeatedly boot
    // an unsuitable cartridge while the selection stays on it.
    key: Option<(u64, PathBuf, String)>,
    watch: Spectate,
}

impl Preview {
    fn matches(&self, slot: u64, item: &Item) -> bool {
        self.key
            .as_ref()
            .is_some_and(|(s, path, digest)| *s == slot && *path == item.path && *digest == item.digest)
    }
    pub fn available(&self) -> bool {
        self.key.is_none() || self.opening.is_some() || self.running.is_some()
    }
    pub fn hidden(&self) -> bool {
        self.watch.hidden
    }

    fn retire(&mut self, sound: Option<&AudioStreamOwner>) {
        self.watch = Spectate::default();
        self.opening = None;
        if let Some(p) = self.running.take() {
            if let Some(s) = sound {
                let _ = s.clear();
            }
            // SDL can still have this picture queued for presentation.
            self.retired = Some(p.session);
        }
    }
    pub fn release(&mut self, ui: &mut Ui) {
        if let Some(session) = self.retired.take() {
            ui.forget();
            session.discard();
        }
    }
    pub fn clear(&mut self, sound: Option<&AudioStreamOwner>) {
        self.key = None;
        self.retire(sound);
    }
    pub fn select(&mut self, item: Option<&Item>, settings: &Settings, sound: Option<&AudioStreamOwner>, watch: bool) {
        let Some(item) = item.filter(|g| settings.player().can_play(&g.meta)) else {
            self.clear(sound);
            return;
        };
        let slot = settings.player().slot;
        if !self.matches(slot, item) {
            self.clear(sound);
            self.key = Some((slot, item.path.clone(), item.digest.clone()));
            self.opening = Some(Opening::new(
                &item.path,
                Some(&item.digest),
                false,
                item.meta.localized(&settings.locale).0,
            ));
            eprintln!("Preview requested: {}", item.meta.title);
        }
        self.watch.requested |= watch;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        input: &mut Input,
        sound: Option<&AudioStreamOwner>,
        settings: &mut Settings,
        root: &Path,
        bench: &Bench,
        eligible: bool,
        activity: bool,
    ) -> bool {
        let result = (|| -> Result<bool> {
            if let Some(o) = &self.opening {
                let session = match o.session.try_recv() {
                    Ok(s) => s?,
                    Err(crossbeam_channel::TryRecvError::Empty) => return Ok(false),
                    Err(e) => return Err(e.into()),
                };
                self.running = Some(start(
                    session,
                    &o.path,
                    o.expected.as_deref(),
                    false,
                    settings,
                    root,
                    ui,
                    bench,
                    true,
                )?);
                self.opening = None;
            }
            let Some(p) = self.running.as_mut() else { return Ok(false) };
            let c = settings.console;
            ensure!(settings.player().can_play(&p.session.manifest), "restricted");
            let fps = if c.fps == 0 { 60 } else { c.fps.min(60) };
            if p.advance(ui, input, &[], sound, Console { fps, ..c })? {
                self.retire(sound);
                return Ok(false);
            }
            if ui.game().is_none() {
                return Ok(false);
            }
            if p.shown.is_none() {
                p.shown = Some(Instant::now());
                eprintln!(
                    "Preview ready: {} ({} ms)",
                    p.session.manifest.title,
                    p.elapsed().as_millis() + p.stats.ready_ms
                );
            }
            // Let the landscape give way as soon as the first picture arrives.
            let left = 1. - p.shown.unwrap().elapsed().as_secs_f32() / 0.18;
            if left > 0. && !ui.reduced && eligible {
                ui.opacity = left * left;
                ui.backdrop(false);
                ui.opacity = 1.;
            }
            ui.live = true;
            if !eligible {
                self.watch = Spectate::default();
            }
            let wake = eligible && self.watch.update(Instant::now(), activity, c.reduce_motion);
            let t = self.watch.fade;
            ui.opacity = 1. - t * t * (3. - 2. * t);
            p.target_gain = if self.watch.hidden { 1. } else { QUIET };
            Ok(wake)
        })();
        result.unwrap_or_else(|e| {
            eprintln!("Preview unavailable: {e:#}");
            self.retire(sound);
            false
        })
    }

    /// Return the already running game or its in-flight open. A different
    /// save namespace (explicit sharing) needs a clean game initialization.
    #[allow(clippy::too_many_arguments)]
    pub fn play(
        &mut self,
        item: &Item,
        share: bool,
        settings: &mut Settings,
        root: &Path,
        bench: &Bench,
        input: &mut Input,
        sound: Option<&AudioStreamOwner>,
    ) -> Result<(Option<Player>, Option<Opening>)> {
        if !share && self.matches(settings.player().slot, item) {
            if let Some(p) = self.running.as_mut() {
                authorize(&p.session, Some(&item.digest), false, settings, root, bench)?;
                p.session.choose();
                p.preview_time = p.elapsed();
                p.preview = false;
                p.target_gain = 1.;
                p.stats.collect = bench.collect;
                p.gestures = Default::default();
                input.enter_game();
                eprintln!("Preview takeover: {}", item.meta.title);
                self.key = None;
                self.watch = Spectate::default();
                return Ok((self.running.take(), None));
            }
            if self.opening.is_some() {
                self.key = None;
                self.watch = Spectate::default();
                return Ok((None, self.opening.take()));
            }
        }
        self.clear(sound);
        Ok((
            None,
            Some(Opening::new(
                &item.path,
                Some(&item.digest),
                share,
                item.meta.localized(&settings.locale).0,
            )),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_live_time_counts_and_wake_is_consumed() {
        let t = Instant::now();
        let mut s = Spectate::default();
        assert!(!s.update(t, false, false));
        assert!(!s.update(t + IDLE - Duration::from_millis(1), false, false));
        assert!(!s.hidden);
        assert!(!s.update(t + IDLE, false, false));
        assert!(s.hidden);
        assert!(!s.update(t + IDLE + Duration::from_millis(305), false, false));
        assert_eq!(s.fade, 1.);
        assert!(s.update(t + IDLE + Duration::from_secs(1), true, true));
        assert_eq!(s.fade, 0.);
        assert!(!s.update(t + IDLE + Duration::from_secs(2), true, true));
        s.requested = true;
        s.update(t + IDLE + Duration::from_secs(3), false, true);
        assert_eq!(s.fade, 1.);
    }
    #[test]
    fn stereo_gain_is_smooth_and_reversible() {
        let mut level = QUIET;
        let mut data = 1f32.to_le_bytes().repeat(20000);
        gain(&mut data, &mut level, 1.);
        assert_eq!(level, 1.);
        assert_eq!(&data[..4], &data[4..8]);
        assert!(f32::from_le_bytes(data[..4].try_into().unwrap()) < 0.351);
        gain(&mut data, &mut level, QUIET);
        assert_eq!(level, QUIET);
    }
}
