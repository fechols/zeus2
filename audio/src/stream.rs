//! Local compressed media. Only the decoder thread touches the cartridge.
//! The graph consumes bounded stereo PCM without waiting or allocating.
use super::*;
use std::{
    io::{self, Read, Seek, SeekFrom},
    sync::Condvar,
};
use symphonia::core::{
    codecs::{
        CodecParameters,
        audio::{AudioDecoder, AudioDecoderOptions, well_known::CODEC_ID_OPUS},
    },
    formats::{FormatReader, SeekMode, SeekTo, probe::Hint},
    io::{MediaSource, MediaSourceStream},
    units::{Time, Timestamp},
};
use web_audio_api::worklet::{AudioParamValues, AudioWorkletGlobalScope, AudioWorkletProcessor};

pub trait Asset: Send + Sync + 'static {
    fn length(&self) -> u64;
    fn read_at(&self, offset: u64, out: &mut [u8]) -> io::Result<()>;
}
struct File(Arc<dyn Asset>, u64);
impl Read for File {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = self.0.length().saturating_sub(self.1).min(out.len() as u64) as usize;
        if n > 0 {
            self.0.read_at(self.1, &mut out[..n])?;
            self.1 += n as u64;
        }
        Ok(n)
    }
}
impl Seek for File {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.1 = match pos {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::End(n) => self.0.length().checked_add_signed(n),
            SeekFrom::Current(n) => self.1.checked_add_signed(n),
        }
        .ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.1)
    }
}
impl MediaSource for File {
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        Some(self.0.length())
    }
}
fn probe(file: Arc<dyn Asset>) -> R<Box<dyn FormatReader>> {
    let data = MediaSourceStream::new(Box::new(File(file, 0)), Default::default());
    symphonia::default::get_probe()
        .probe(&Hint::new(), data, Default::default(), Default::default())
        .map_err(|e| e.to_string())
}
// Symphonia identifies Matroska S_TEXT/WEBVTT. WebM muxers instead
// write D_WEBVTT/SUBTITLES and prepend two lines to each cue. Recover
// those track numbers from the bounded header, leaving packet parsing,
// timestamps and duration to the normal demuxer.
fn webvtt_ids(file: &dyn Asset) -> R<Vec<u32>> {
    fn vint(src: &mut &[u8], id: bool) -> Option<u64> {
        let first = *src.first()?;
        let n = first.leading_zeros() as usize + 1;
        if n > 8 || (id && n > 4) {
            return None;
        }
        let (field, rest) = src.split_at_checked(n)?;
        *src = rest;
        let high = if id { first } else { first & (0xffu16 >> n) as u8 };
        Some(field[1..].iter().fold(u64::from(high), |v, &b| (v << 8) | u64::from(b)))
    }
    fn children(mut src: &[u8]) -> impl Iterator<Item = (u64, &[u8])> {
        std::iter::from_fn(move || {
            let id = vint(&mut src, true)?;
            let size = usize::try_from(vint(&mut src, false)?).ok()?;
            // The segment can be unknown-sized or extend beyond our prefix.
            let (data, rest) = src.split_at_checked(if id == 0x18538067 { size.min(src.len()) } else { size })?;
            src = rest;
            Some((id, data))
        })
    }
    let mut header = vec![0; file.length().min(1 << 20) as usize];
    file.read_at(0, &mut header).map_err(|e| e.to_string())?;
    let Some((_, tracks)) = children(&header)
        .find(|e| e.0 == 0x18538067)
        .and_then(|(_, segment)| children(segment).find(|e| e.0 == 0x1654ae6b))
    else {
        return Ok(vec![]);
    };
    let mut ids = Vec::new();
    for (_, entry) in children(tracks).filter(|e| e.0 == 0xae).take(64) {
        let mut number = None;
        let mut vtt = false;
        for (id, data) in children(entry) {
            match id {
                0xd7 if (1..=4).contains(&data.len()) => {
                    number = Some(data.iter().fold(0u32, |v, &b| (v << 8) | u32::from(b)));
                }
                0x86 => vtt = matches!(data, b"D_WEBVTT/SUBTITLES" | b"D_WEBVTT/CAPTIONS"),
                _ => {}
            }
        }
        if vtt && let Some(n) = number {
            ids.push(n);
        }
    }
    Ok(ids)
}
/// Wire format: sound/text counts, then length-prefixed UTF-8 languages.
/// Text records also carry a cue count, then start/end in µs and text.
pub fn movie_tracks(file: Arc<dyn Asset>) -> R<Vec<u8>> {
    use symphonia::core::codecs::subtitle::well_known::{CODEC_ID_TEXT_UTF8, CODEC_ID_WEBVTT};
    let mut reader = probe(file.clone())?;
    let webvtt = if reader.tracks().iter().any(|t| t.codec_params.is_none()) {
        webvtt_ids(&*file)?
    } else {
        Vec::new()
    };
    let mut sounds = vec![];
    let mut texts = vec![];
    for t in reader.tracks() {
        let lang = t.language.as_deref().unwrap_or("und").to_string();
        if lang.len() > 128 {
            return Err("invalid track tag".into());
        }
        match &t.codec_params {
            Some(CodecParameters::Audio(_)) => sounds.push(lang),
            Some(CodecParameters::Subtitle(s)) if [CODEC_ID_TEXT_UTF8, CODEC_ID_WEBVTT].contains(&s.codec) => {
                texts.push((t.id, lang, t.time_base, Vec::new()))
            }
            None if webvtt.contains(&t.id) => texts.push((t.id, lang, t.time_base, Vec::new())),
            _ => (),
        }
    }
    if texts.len() + sounds.len() > 64 {
        return Err("too many tracks".into());
    }
    let mut room = 4usize << 20;
    if !texts.is_empty() {
        while let Some(p) = reader.next_packet().map_err(|e| e.to_string())? {
            if let Some((_, _, Some(base), cues)) = texts.iter_mut().find(|t| t.0 == p.track_id) {
                room = room.checked_sub(32 + p.data.len()).ok_or("too many subtitles")?;
                let start = base.calc_time_saturating(p.pts).as_secs_f64() * 1e6;
                let duration = base.calc_duration(p.dur).map_or(0., |t| t.as_secs_f64()) * 1e6;
                let text = std::str::from_utf8(&p.data)
                    .map_err(|_| "subtitle encoding")?
                    .trim_end_matches('\0');
                let text = if webvtt.contains(&p.track_id) {
                    text.splitn(3, '\n').nth(2).ok_or("malformed WebVTT cue")?
                } else {
                    text
                };
                cues.push((start as u64, (start + duration) as u64, text.to_owned()));
            }
        }
    }
    fn string(v: &mut Vec<u8>, s: &str) {
        v.extend((s.len() as u32).to_le_bytes());
        v.extend(s.as_bytes());
    }
    let mut v = vec![];
    v.extend((sounds.len() as u32).to_le_bytes());
    v.extend((texts.len() as u32).to_le_bytes());
    for lang in sounds {
        string(&mut v, &lang);
    }
    for (_, lang, _, mut cues) in texts {
        string(&mut v, &lang);
        cues.sort_by_key(|c| c.0);
        v.extend((cues.len() as u32).to_le_bytes());
        for (a, b, text) in cues {
            v.extend(a.to_le_bytes());
            v.extend(b.to_le_bytes());
            string(&mut v, &text);
        }
    }
    Ok(v)
}
const RATE: u32 = 48000;
const MAX_STREAMS: usize = 16;
const AHEAD: usize = RATE as usize / 4;
const REFILL: usize = AHEAD / 2;
enum Codec {
    Native(Box<dyn AudioDecoder>),
    Opus(opusic_c::Decoder, usize, usize),
}
struct Reader {
    format: Box<dyn FormatReader>,
    track: u32,
    codec: Codec,
    duration: f64,
    rate: u32,
    skip: u64,
    phase: u64,
    block: Vec<Vec<f32>>,
    pcm: VecDeque<[f32; 2]>,
}
impl Reader {
    fn open(file: Arc<dyn Asset>, index: usize, seconds: f64) -> R<Self> {
        let mut format = probe(file.clone())?;
        let t = format
            .tracks()
            .iter()
            .filter(|t| matches!(t.codec_params, Some(CodecParameters::Audio(_))))
            .nth(index)
            .ok_or("no audio track")?;
        let (track, base) = (t.id, t.time_base);
        let info = format.media_info();
        let length = |b: symphonia::core::units::TimeBase, n: u64| {
            b.calc_time_saturating(Timestamp::new(n as i64)).as_secs_f64()
        };
        let duration = t
            .duration
            .zip(t.time_base)
            .or(info.duration.zip(info.time_base))
            .map_or(0., |(n, b)| length(b, n.get()));
        let params = t.codec_params.as_ref().unwrap().audio().unwrap();
        let mut codec = if params.codec == CODEC_ID_OPUS {
            let h = params
                .extra_data
                .as_deref()
                .filter(|b| b.len() >= 19 && b.starts_with(b"OpusHead") && b[18] == 0)
                .ok_or("invalid Opus header")?;
            let layout = match h[9] {
                1 => opusic_c::Channels::Mono,
                2 => opusic_c::Channels::Stereo,
                _ => return Err("expected mono or stereo Opus".into()),
            };
            let mut d = opusic_c::Decoder::new(layout, opusic_c::SampleRate::Hz48000).map_err(|e| format!("{e:?}"))?;
            d.set_gain(i16::from_le_bytes([h[16], h[17]]) as i32)
                .map_err(|e| format!("{e:?}"))?;
            Codec::Opus(d, h[9] as usize, u16::from_le_bytes([h[10], h[11]]) as usize)
        } else {
            Codec::Native(
                decode::decoders()
                    .make_audio_decoder(params, &AudioDecoderOptions::default().verify(true))
                    .map_err(|e| e.to_string())?,
            )
        };
        let mut skip = seconds;
        if seconds > 0.2
            && let Some(base) = base
        {
            let to = Time::try_from_secs_f64(seconds - 0.15).ok_or("invalid seek")?;
            if let Ok(pos) = format.seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time: to,
                    track_id: Some(track),
                },
            ) && base.calc_time_saturating(pos.actual_ts).as_secs_f64() <= seconds
            {
                skip -= base.calc_time_saturating(pos.actual_ts).as_secs_f64().max(0.);
                if pos.actual_ts.get() > 0
                    && let Codec::Opus(_, _, delay) = &mut codec
                {
                    *delay = 0;
                }
            } else {
                format = probe(file)?;
            }
        }
        Ok(Self {
            format,
            track,
            codec,
            duration,
            rate: 0,
            skip: (skip * RATE as f64).round() as u64,
            phase: 0,
            block: vec![],
            pcm: VecDeque::new(),
        })
    }
    fn decode(&mut self) -> R<bool> {
        let Some(p) = decode::next_packet(&mut *self.format, self.track)? else {
            return Ok(false);
        };
        let rate = match &mut self.codec {
            Codec::Native(d) => {
                let b = d.decode(&p).map_err(|e| e.to_string())?;
                let r = b.spec().rate();
                if b.spec().channels().count() > 8 {
                    return Err("too many channels".into());
                }
                b.copy_to_vecs_planar::<f32>(&mut self.block);
                r
            }
            Codec::Opus(d, channels, delay) => {
                let n = *channels;
                let mut buf = vec![0.; 5760 * n];
                let frames = d
                    .decode_float_to_slice(&p.data, &mut buf, false)
                    .map_err(|e| format!("{e:?}"))?;
                let first = (*delay).max(p.trim_start.get() as usize).min(frames);
                *delay = delay.saturating_sub(frames);
                let end = frames.saturating_sub(p.trim_end.get() as usize).max(first);
                self.block.resize_with(n, Vec::new);
                for (i, plane) in self.block.iter_mut().enumerate() {
                    plane.clear();
                    plane.extend(buf[first * n..end * n].chunks_exact(n).map(|f| f[i]));
                }
                RATE
            }
        };
        if !(8000..=384000).contains(&rate)
            || self.block.is_empty()
            || self.block[0].len() > 65536
            || self.rate != 0 && self.rate != rate
        {
            return Err("unsupported audio format".into());
        }
        self.rate = rate;
        let left = &self.block[0];
        let right = self.block.get(1).unwrap_or(left);
        let span = left.len() as u64 * RATE as u64;
        while self.phase < span {
            let i = (self.phase / RATE as u64) as usize;
            let t = (self.phase % RATE as u64) as f32 / RATE as f32;
            let sample = |v: &[f32]| v[i] + t * (v.get(i + 1).unwrap_or(&v[i]) - v[i]);
            if self.skip > 0 {
                self.skip -= 1
            } else {
                self.pcm.push_back([sample(left), sample(right)]);
            }
            self.phase += u64::from(rate);
        }
        self.phase -= span;
        Ok(true)
    }
}
#[derive(Default)]
struct Queue {
    frames: VecDeque<[f32; 2]>,
    position: u64,
    duration: f64,
    seek: Option<f64>,
    playing: bool,
    looping: bool,
    eof: bool,
    failed: bool,
    ended: bool,
    closed: bool,
}
pub(super) struct Transport {
    queue: Mutex<Queue>,
    wake: Condvar,
}
impl Transport {
    pub(super) fn close(&self) {
        lock(&self.queue).closed = true;
        self.wake.notify_one();
    }
    fn run(&self, mut reader: Reader, file: Arc<dyn Asset>, track: usize) -> R<()> {
        loop {
            // Sleep when full or at EOF. The mixer asks for a refill halfway
            // through the queue, leaving 125 ms for I/O and decoding.
            let mut q = self
                .wake
                .wait_while(lock(&self.queue), |q| {
                    !q.closed && q.seek.is_none() && (q.eof || q.frames.len() >= AHEAD)
                })
                .unwrap_or_else(|p| p.into_inner());
            if q.closed {
                return Ok(());
            }
            if let Some(time) = q.seek.take() {
                drop(q);
                // A seek reopens the reader under the same memory reservation.
                drop(reader);
                reader = Reader::open(file.clone(), track, time)?;
                continue;
            }
            if !reader.pcm.is_empty() {
                let n = reader.pcm.len().min(AHEAD - q.frames.len()).min(1024);
                q.frames.extend(reader.pcm.drain(..n));
                continue;
            }
            drop(q);
            if !reader.decode()? {
                let mut q = lock(&self.queue);
                if q.seek.is_none() {
                    q.eof = true;
                    if q.duration == 0. {
                        q.duration = (q.position + q.frames.len() as u64) as f64 / RATE as f64;
                    }
                }
            }
        }
    }
}
struct Render(Arc<Transport>);
impl AudioWorkletProcessor for Render {
    type ProcessorOptions = Arc<Transport>;
    fn constructor(t: Arc<Transport>) -> Self {
        Self(t)
    }
    fn process<'a, 'b>(
        &mut self,
        _: &'b [&'a [&'a [f32]]],
        outputs: &'b mut [&'a mut [&'a mut [f32]]],
        _: AudioParamValues<'b>,
        _: &'b AudioWorkletGlobalScope,
    ) -> bool {
        let Ok(mut q) = self.0.queue.try_lock() else {
            return true;
        };
        if q.closed {
            return false;
        }
        if !q.playing {
            return true;
        }
        let [l, r, ..] = &mut *outputs[0] else { return true };
        let before = q.frames.len();
        for (x, y) in l.iter_mut().zip(r.iter_mut()) {
            let Some([a, b]) = q.frames.pop_front() else {
                if q.eof {
                    if q.looping && !q.failed {
                        q.position = 0;
                        q.eof = false;
                        q.seek = Some(0.);
                        self.0.wake.notify_one();
                    } else {
                        q.ended = true;
                        q.playing = false;
                    }
                }
                break;
            };
            *x = a;
            *y = b;
            q.position += 1;
        }
        if before > REFILL && q.frames.len() <= REFILL {
            self.0.wake.notify_one();
        }
        true
    }
}
impl Engine {
    pub fn open_stream(&self, context: u64, file: Arc<dyn Asset>, track: usize) -> R<u64> {
        // Avoid opening and priming a decoder for a refused request. Check
        // again when inserting, since another rank may have changed the graph.
        {
            let state = lock(&self.state);
            state.context(context)?;
            if state.streams.len() >= MAX_STREAMS {
                return Err("stream limit".into());
            }
        }
        let mut reader = Reader::open(file.clone(), track, 0.)?;
        while reader.pcm.is_empty() {
            if !reader.decode()? {
                return Err("empty audio".into());
            }
        }
        let t = Arc::new(Transport {
            wake: Condvar::new(),
            queue: Mutex::new(Queue {
                frames: VecDeque::with_capacity(AHEAD),
                duration: reader.duration,
                ..Default::default()
            }),
        });
        let mut state = lock(&self.state);
        if state.streams.len() >= MAX_STREAMS {
            return Err("stream limit".into());
        }
        let options = AudioWorkletNodeOptions {
            number_of_inputs: 0,
            number_of_outputs: 1,
            output_channel_count: vec![2],
            parameter_data: HashMap::new(),
            processor_options: t.clone(),
            audio_node_options: Default::default(),
        };
        let handle = state.insert_node(context, |c| Kind::Worklet(AudioWorkletNode::new::<Render>(c, options)))?;
        let worker = t.clone();
        if let Err(e) = std::thread::Builder::new().name("stream".into()).spawn(move || {
            if worker.run(reader, file, track).is_err() {
                let mut q = lock(&worker.queue);
                q.failed = true;
                q.eof = true;
            }
        }) {
            t.close();
            state.remove(&self.shared, handle)?;
            return Err(e.to_string());
        }
        state.streams.insert(handle, t);
        Ok(handle)
    }
    pub fn stream_control(&self, handle: u64, op: u32, arg: u64) -> u64 {
        let Some(t) = lock(&self.state).streams.get(&handle).cloned() else {
            return 0;
        };
        let mut q = lock(&t.queue);
        if q.closed || q.failed && matches!(op, 600 | 602) {
            return 0;
        }
        match op {
            600 => {
                if q.ended {
                    q.position = 0;
                    q.ended = false;
                    q.eof = false;
                    q.seek = Some(0.);
                    t.wake.notify_one();
                }
                q.playing = true;
            }
            601 => q.playing = false,
            602 => {
                let time = f64::from_bits(arg);
                if !time.is_finite() || !(0.0..=86400.).contains(&time) || q.duration > 0. && time > q.duration {
                    return 0;
                }
                q.frames.clear();
                q.position = (time * RATE as f64).round() as u64;
                q.seek = Some(time);
                t.wake.notify_one();
                q.eof = false;
                q.ended = false;
            }
            603 => q.looping = arg != 0,
            604 => return (q.position as f64 / RATE as f64).to_bits(),
            605 => return q.duration.to_bits(),
            606 => {
                return if q.failed {
                    4
                } else if q.ended {
                    3
                } else if q.playing {
                    2
                } else {
                    1
                };
            }
            _ => return 0,
        }
        1
    }
    pub fn debug_pause(&self, on: bool) {
        let state = lock(&self.state);
        let ctx = state.context.clone().filter(|_| !state.asleep);
        drop(state);
        if let Some(ctx) = ctx {
            if on { ctx.suspend_sync() } else { ctx.resume_sync() }
        }
    }
}
