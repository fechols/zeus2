//! One playback device, with separate queues for the console and the game.
//! Pausing, discarding a preview or starting a game only clears the latter.
use super::{Console, Ui, mix_mono};
use anyhow::Result;
use sdl3::audio::{AudioDevice, AudioFormat, AudioSpec, AudioStreamOwner};

const PLAYER_TWO: &[u8] = include_bytes!("../../assets/player-two.flac");
const FRAMES: u32 = 86_400;
/// Stereo f32 at 48 kHz. Allow an extra input tick on the Pi, where a
/// single Stress frame can exceed the usual 24 ms playback reserve.
const BYTES_PER_MS: usize = 48 * 2 * size_of::<f32>();
const MARGIN: usize = BYTES_PER_MS * if cfg!(target_arch = "aarch64") { 32 } else { 24 };
const LATE: usize = BYTES_PER_MS * 48;

enum Chime {
    Ready(AudioStreamOwner),
    Playing(AudioStreamOwner),
}

pub(super) struct Sound {
    game: AudioStreamOwner,
    chime: Option<Chime>,
    device: AudioDevice,
    pub driver: &'static str,
}

impl Sound {
    pub fn open(sdl: &sdl3::Sdl, c: Console) -> Result<Self> {
        let audio = sdl.audio()?;
        let spec = AudioSpec { freq: Some(48000), channels: Some(2), format: Some(AudioFormat::F32LE) };
        let device = audio.open_playback_device(&spec)?;
        let game = audio.new_playback_stream(&spec, None)?;
        device.bind_stream(&game)?;

        // Fill the chime's queue before drawing. It can't play until bound.
        let prepare = || -> Result<Chime> {
            let mut pcm = zeus_audio::decode_stereo(PLAYER_TWO, FRAMES).map_err(anyhow::Error::msg)?;
            if c.mono {
                mix_mono(&mut pcm);
            }
            // An unbound SDL queue needs both formats. Binding it later
            // replaces the output format with the device's actual format.
            let stream = audio.new_playback_stream(&spec, Some(&spec))?;
            stream.put_data(&pcm)?;
            stream.flush()?;
            Ok(Chime::Ready(stream))
        };
        let chime = if c.mute || c.volume == 0 {
            None
        } else {
            prepare().inspect_err(|e| eprintln!("zeus2: startup sound unavailable: {e}")).ok()
        };
        Ok(Self { game, chime, device, driver: audio.current_audio_driver() })
    }

    pub fn set_volume(&self, c: Console) -> Result<()> {
        self.device.set_gain(if c.mute { 0. } else { f32::from(c.volume) / 100. })?;
        Ok(())
    }

    pub fn presented(&mut self, ui: &Ui) {
        self.chime = match self.chime.take() {
            Some(Chime::Ready(stream)) if ui.mark_visible() => {
                self.device.bind_stream(&stream)
                    .inspect_err(|e| eprintln!("zeus2: startup sound unavailable: {e}"))
                    .ok().map(|()| Chime::Playing(stream))
            }
            Some(Chime::Playing(stream)) if stream.available_bytes().unwrap_or(0) == 0 => None,
            other => other,
        };
    }

    pub fn clear_game(&self) {
        let _ = self.game.clear();
    }

    /// Report starvation and the number of stereo frames actually queued.
    pub fn queue_game(&self, mut audio: &mut [u8]) -> Result<(bool, usize)> {
        let mut queued = self.game.queued_bytes()? as usize;
        if queued >= 125 * BYTES_PER_MS {
            return Ok((false, 0));
        }
        let empty = queued == 0;
        if empty {
            // Give uneven batches a margin of silence to stay ahead by.
            // Of audio arriving late, play only the newest samples.
            let skip = audio.len().saturating_sub(LATE);
            audio = &mut audio[skip..];
            self.game.put_data(&[0; MARGIN])?;
            queued = MARGIN;
        }
        if let Some(Chime::Playing(stream)) = &self.chime {
            // Both queues count 48 kHz stereo input bytes. Allow for game
            // audio already ahead of this batch, including the initial margin.
            let left = stream.queued_bytes().unwrap_or(0) as usize;
            duck(audio, left.saturating_sub(queued));
        }
        self.game.put_data(audio)?;
        Ok((empty, audio.len() / (2 * size_of::<f32>())))
    }
}

/// Hold at 60% for the first 600 ms, then ease back over the last 1200 ms.
/// Follow the samples, independent of how often the window is redrawn.
fn duck(audio: &mut [u8], remaining: usize) {
    let overlap = remaining.min(audio.len());
    for (i, frame) in audio[..overlap].as_chunks_mut::<8>().0.iter_mut().enumerate() {
        let t = ((remaining - i * 8) as f64 / (1200 * BYTES_PER_MS) as f64).min(1.);
        let gain = (1. - 0.4 * t * t * (3. - 2. * t)) as f32;
        for sample in frame.as_chunks_mut::<4>().0 {
            *sample = (f32::from_le_bytes(*sample) * gain).to_le_bytes();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    fn player_two_matches_the_stereo_master() {
        let audio = zeus_audio::decode_stereo(PLAYER_TWO, FRAMES).unwrap();
        assert_eq!(audio.len(), 1800 * BYTES_PER_MS);
        // Hash the approved WAV's interleaved PCM16 samples, excluding its header.
        let mut hash = Sha256::new();
        for sample in audio.as_chunks::<4>().0 {
            let value = f32::from_le_bytes(*sample) * 32768.;
            assert_eq!(value, value as i16 as f32);
            hash.update((value as i16).to_le_bytes());
        }
        assert_eq!(hex::encode(hash.finalize()), "ffed243141ccf1aadde803701775076e31176ba0de97a31bd45b93e4e386f5fc");
    }

    #[test]
    fn game_level_follows_the_chime_across_batch_boundaries() {
        let duration = 1800 * BYTES_PER_MS;
        let mut audio = 1f32.to_le_bytes().repeat((duration + 8) / 4);
        let mut remaining = duration;
        for batch in audio.chunks_mut(128 * 8) {
            duck(batch, remaining);
            remaining = remaining.saturating_sub(batch.len());
        }
        let mut last = 0.;
        for [l, r] in audio.as_chunks::<4>().0.as_chunks::<2>().0 {
            assert_eq!(l, r);
            let gain = f32::from_le_bytes(*l);
            assert!(gain >= last && gain <= 1.);
            last = gain;
        }
        for (ms, expected) in [(0, 0.6), (600, 0.6), (1200, 0.8), (1800, 1.)] {
            assert_eq!(f32::from_le_bytes(audio.as_chunks::<4>().0[ms * BYTES_PER_MS / 4]), expected);
        }
    }
}
