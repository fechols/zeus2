//! `decodeAudioData`: a sound file's bytes to samples at the context's rate.
//!
//! Open formats only, and three of them: FLAC, and Vorbis and Opus in Ogg.
//! (Not WAV: FLAC holds the same samples in less of a cartridge.) Symphonia
//! reads the containers and decodes all but Opus, which libopus decodes.
//! Only these are named in the registries below, so no other decoder that
//! Symphonia was built with is linked into the console. Nothing here encodes.

use std::sync::OnceLock;
use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::well_known::CODEC_ID_OPUS;
use symphonia::core::codecs::audio::{AudioCodecParameters, AudioDecoderOptions};
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::{Hint, Probe};
use symphonia::core::formats::{FormatOptions, FormatReader, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::default::{codecs, formats};

/// What libopus decodes at, whatever rate the sound was recorded at.
const OPUS_RATE: u32 = 48000;
/// The longest Opus packet: 120 ms.
const OPUS_FRAMES: usize = 5760;

fn probe() -> &'static Probe {
    static PROBE: OnceLock<Probe> = OnceLock::new();
    PROBE.get_or_init(|| {
        let mut probe = Probe::new();
        probe.register_format::<formats::FlacReader<'_>>();
        probe.register_format::<formats::OggReader<'_>>();
        probe
    })
}

fn decoders() -> &'static CodecRegistry {
    static DECODERS: OnceLock<CodecRegistry> = OnceLock::new();
    DECODERS.get_or_init(|| {
        let mut registry = CodecRegistry::new();
        registry.register_audio_decoder::<codecs::FlacDecoder>();
        registry.register_audio_decoder::<codecs::VorbisDecoder>();
        registry
    })
}

/// A sound file's channels of samples, at `rate`. No more than `limit`
/// bytes of them are made.
pub(crate) fn decode(data: Vec<u8>, rate: f32, limit: u64) -> Result<Vec<Vec<f32>>, String> {
    let stream = MediaSourceStream::new(Box::new(std::io::Cursor::new(data)), Default::default());
    let mut format =
        probe().probe(&Hint::new(), stream, FormatOptions::default(), MetadataOptions::default()).map_err(|e| format!("not a FLAC or Ogg file: {e}"))?;
    let track = format.default_track(TrackType::Audio).ok_or("no sound in the file")?;
    let track_id = track.id;
    let Some(CodecParameters::Audio(params)) = track.codec_params.clone() else {
        return Err("no sound in the file".into());
    };
    let room = |channels: &[Vec<f32>]| {
        let bytes = channels.iter().map(|c| c.len() as u64 * 4).sum::<u64>();
        if bytes > limit { Err(format!("more than {limit} bytes of samples in an AudioBuffer")) } else { Ok(()) }
    };

    let (channels, from) = if params.codec == CODEC_ID_OPUS {
        (opus(&mut *format, track_id, &params, &room)?, OPUS_RATE as f32)
    } else {
        symphonia(&mut *format, track_id, &params, &room)?
    };
    if channels.is_empty() {
        return Ok(vec![Vec::new()]);
    }
    let channels = resample(channels, from, rate);
    room(&channels)?;
    Ok(channels)
}

/// The next packet of the track, or None at the end of the file (and where
/// the file is cut short).
fn next_packet(format: &mut dyn FormatReader, track_id: u32) -> Result<Option<symphonia::core::packet::Packet>, String> {
    loop {
        match format.next_packet() {
            Ok(Some(packet)) if packet.track_id == track_id => return Ok(Some(packet)),
            Ok(Some(_)) => continue,
            Ok(None) => return Ok(None),
            Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(e) => return Err(e.to_string()),
        }
    }
}

fn symphonia(
    format: &mut dyn FormatReader,
    track_id: u32,
    params: &AudioCodecParameters,
    room: &dyn Fn(&[Vec<f32>]) -> Result<(), String>,
) -> Result<(Vec<Vec<f32>>, f32), String> {
    // (The checksums in the container are verified.)
    let mut decoder = decoders().make_audio_decoder(params, &AudioDecoderOptions::default().verify(true)).map_err(|e| format!("{e} ({})", params.codec))?;
    let mut channels: Vec<Vec<f32>> = Vec::new();
    let mut rate = None;
    let mut planes = Vec::new();
    while let Some(packet) = next_packet(format, track_id)? {
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            // One packet that is damaged is skipped.
            Err(Error::DecodeError(_) | Error::IoError(_)) => continue,
            Err(e) => return Err(e.to_string()),
        };
        let this = decoded.spec().rate();
        if *rate.get_or_insert(this) != this {
            return Err("the sample rate changes within the file".into());
        }
        planes.clear();
        decoded.copy_to_vecs_planar::<f32>(&mut planes);
        if channels.is_empty() {
            channels = vec![Vec::new(); planes.len()];
        }
        if channels.len() != planes.len() {
            return Err("the channel count changes within the file".into());
        }
        for (channel, plane) in channels.iter_mut().zip(&planes) {
            channel.extend_from_slice(plane);
        }
        room(&channels)?;
    }
    Ok((channels, rate.unwrap_or(OPUS_RATE) as f32))
}

/// Opus in Ogg (RFC 7845), of one or two channels.
fn opus(
    format: &mut dyn FormatReader,
    track_id: u32,
    params: &AudioCodecParameters,
    room: &dyn Fn(&[Vec<f32>]) -> Result<(), String>,
) -> Result<Vec<Vec<f32>>, String> {
    // The identification header: "OpusHead", version, channels, pre-skip,
    // the rate recorded at, the gain (Q7.8 dB), the channel mapping family.
    let head = params.extra_data.as_deref().filter(|head| head.len() >= 19 && head.starts_with(b"OpusHead")).ok_or("no Opus header")?;
    let (count, family) = (head[9] as usize, head[18]);
    let layout = match (family, count) {
        (0, 1) => opusic_c::Channels::Mono,
        (0, 2) => opusic_c::Channels::Stereo,
        _ => return Err("Opus of more than two channels".into()),
    };
    let mut skip = u16::from_le_bytes([head[10], head[11]]) as usize;
    let gain = i16::from_le_bytes([head[16], head[17]]);
    let mut decoder = opusic_c::Decoder::new(layout, opusic_c::SampleRate::Hz48000).map_err(|e| format!("Opus: {e:?}"))?;
    if gain != 0 {
        decoder.set_gain(gain as i32).map_err(|e| format!("Opus: {e:?}"))?;
    }

    let mut channels = vec![Vec::new(); count];
    let mut pcm = vec![0.0f32; OPUS_FRAMES * count];
    while let Some(packet) = next_packet(format, track_id)? {
        let Ok(frames) = decoder.decode_float_to_slice(&packet.data, &mut pcm, false) else {
            continue;
        };
        // What is not sound: the header's pre-skip at the start (the
        // decoder's own delay), and the padding the container marks on the
        // last packet.
        let start = (packet.trim_start.get() as usize).max(skip).min(frames);
        skip -= skip.min(frames);
        let end = frames - (packet.trim_end.get() as usize).min(frames - start);
        for frame in pcm[start * count..end * count].chunks_exact(count) {
            for (channel, sample) in channels.iter_mut().zip(frame) {
                channel.push(*sample);
            }
        }
        room(&channels)?;
    }
    Ok(channels)
}

/// To another rate, by linear interpolation: the first and last samples
/// stay where they are.
fn resample(channels: Vec<Vec<f32>>, from: f32, to: f32) -> Vec<Vec<f32>> {
    let length = channels[0].len();
    if (from - to).abs() <= 0.1 || length == 0 {
        return channels;
    }
    let target = (length as f64 * to as f64 / from as f64).ceil() as usize;
    let step = if target > 1 { (length - 1) as f64 / (target - 1) as f64 } else { 0.0 };
    channels
        .iter()
        .map(|channel| {
            (0..target)
                .map(|i| {
                    let at = i as f64 * step;
                    let before = (at.floor() as usize).min(length - 1);
                    let after = (before + 1).min(length - 1);
                    let k = (at - before as f64) as f32;
                    (1.0 - k) * channel[before] + k * channel[after]
                })
                .collect()
        })
        .collect()
}
