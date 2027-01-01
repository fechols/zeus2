//! Owning audio and video objects. All callbacks stay on the creating rank.
use super::*;
use sys::*;

pub struct AudioContext(WAAudioContext);
pub struct PeriodicWave(WAPeriodicWave);
pub struct AudioBuffer(WAAudioBuffer);
pub struct AudioNode(WAAudioNode);
macro_rules! release {
    ($t:ident) => {
        impl Drop for $t {
            fn drop(&mut self) {
                unsafe { waRelease(self.0.cast()) }
            }
        }
    };
}
release!(AudioContext);
release!(PeriodicWave);
release!(AudioBuffer);
release!(AudioNode);
impl AudioContext {
    pub fn new_async() -> Promise<Self> {
        Promise::wrap(unsafe { waAudioContextCreateAsync() }, |p| {
            Ok(Self(unsafe { webPromiseTakeAudioContext(p) }))
        })
    }
    pub fn create_buffer_async(
        &self,
        channels: u32,
        frames: u32,
        rate: f32,
    ) -> Promise<AudioBuffer> {
        Promise::wrap(
            unsafe { waBaseAudioContextCreateBufferAsync(self.0, channels, frames, rate) },
            |p| Ok(AudioBuffer(unsafe { webPromiseTakeAudioBuffer(p) })),
        )
    }
    pub fn create_periodic_wave_async(
        &self,
        re: &[f32],
        im: &[f32],
        disable: bool,
    ) -> Promise<PeriodicWave> {
        if !re.is_empty() && !im.is_empty() && re.len() != im.len() {
            return Promise::err(WEB_INVALID);
        }
        let ptr = |s: &[f32]| {
            if s.is_empty() {
                std::ptr::null()
            } else {
                s.as_ptr()
            }
        };
        Promise::wrap(
            unsafe {
                waBaseAudioContextCreatePeriodicWaveAsync(
                    self.0,
                    ptr(re),
                    ptr(im),
                    re.len().max(im.len()),
                    disable,
                )
            },
            |p| Ok(PeriodicWave(unsafe { webPromiseTakePeriodicWave(p) })),
        )
    }
    pub fn convolver(&self) -> Result<AudioNode> {
        let n = unsafe { waBaseAudioContextCreateConvolver(self.0) };
        if n.is_null() {
            Err(Error(WEB_REFUSED))
        } else {
            Ok(AudioNode(n))
        }
    }
    pub fn state(&self) -> WAAudioContextState {
        unsafe { waBaseAudioContextGetState(self.0) }
    }
    pub fn on_state_change(&self, handler: Option<fn()>) {
        unsafe extern "C" fn invoke(data: *mut c_void) {
            let f: fn() = unsafe { std::mem::transmute(data) };
            f()
        }
        unsafe {
            if let Some(f) = handler {
                waBaseAudioContextSetOnStateChange(self.0, Some(invoke), f as *mut c_void);
            } else {
                waBaseAudioContextSetOnStateChange(self.0, None, std::ptr::null_mut());
            }
        }
    }
    pub fn new() -> Result<Self> {
        let c = unsafe { waAudioContextCreate() };
        if c.is_null() {
            Err(Error(WEB_REFUSED))
        } else {
            Ok(Self(c))
        }
    }
    pub fn decode(&self, data: &super::Buffer) -> Promise<AudioBuffer> {
        Promise::wrap(
            unsafe { waBaseAudioContextDecodeAudioData(self.0, data.0.0) },
            |p| {
                let b = unsafe { webPromiseTakeAudioBuffer(p) };
                if b.is_null() {
                    Err(Error(WEB_ENCODING))
                } else {
                    Ok(AudioBuffer(b))
                }
            },
        )
    }
    pub fn suspend(&self) -> Promise<()> {
        unit(unsafe { waAudioContextSuspend(self.0) })
    }
    pub fn resume(&self) -> Promise<()> {
        unit(unsafe { waAudioContextResume(self.0) })
    }
    pub async fn close(self) -> Result<()> {
        unit(unsafe { waAudioContextClose(self.0) }).await
    }
    pub fn oscillator(&self, hz: f32) -> Result<AudioNode> {
        unsafe {
            let node = waBaseAudioContextCreateOscillator(self.0);
            if node.is_null() {
                return Err(Error(WEB_REFUSED));
            }
            waAudioParamSetValue(waOscillatorNodeGetFrequency(node), hz);
            waAudioNodeConnect(node, waBaseAudioContextGetDestination(self.0), 0, 0);
            Ok(AudioNode(node))
        }
    }
}
impl AudioNode {
    pub fn ended(&self) -> Promise<()> {
        unit(unsafe { waAudioScheduledSourceNodeEnded(self.0) })
    }
    pub fn set_buffer_async(&self, impulse: Option<&AudioBuffer>) -> Promise<()> {
        let b = impulse.map_or(std::ptr::null_mut(), |b| b.0);
        unit(unsafe { waConvolverNodeSetBufferAsync(self.0, b) })
    }
    pub fn set_periodic_wave(&self, wave: &PeriodicWave) {
        unsafe { waOscillatorNodeSetPeriodicWave(self.0, wave.0) }
    }
    pub fn start(&self, time: f64) {
        unsafe { waAudioScheduledSourceNodeStart(self.0, time) }
    }
    pub fn stop(&self, time: f64) {
        unsafe { waAudioScheduledSourceNodeStop(self.0, time) }
    }
}
impl AudioBuffer {
    pub fn frames(&self) -> u32 {
        unsafe { waAudioBufferGetLength(self.0) }
    }
    pub fn channels(&self) -> u32 {
        unsafe { waAudioBufferGetNumberOfChannels(self.0) }
    }
}
pub struct VideoFrame(WCVideoFrame);
impl Drop for VideoFrame {
    fn drop(&mut self) {
        unsafe { wcVideoFrameClose(self.0) }
    }
}
impl VideoFrame {
    pub fn info(&self) -> Result<WCVideoFrameInfo> {
        let mut info = Default::default();
        check(unsafe { wcVideoFrameGetInfo(self.0, &mut info) })?;
        Ok(info)
    }
    pub fn copy(&self, format: u32) -> Promise<super::Buffer> {
        buffer(unsafe { wcVideoFrameCopyTo(self.0, format) })
    }
    pub fn upload(&self, q: &gpu::Queue, t: &gpu::Texture, plane: Option<u32>) -> Promise<()> {
        let dest = WGPUTexelCopyTextureInfo {
            texture: t.raw(),
            aspect: WGPUTextureAspect_All,
            ..Default::default()
        };
        unit(unsafe {
            match plane {
                Some(i) => wcVideoFrameCopyPlaneToTexture(self.0, i, q.raw(), &dest),
                None => wcVideoFrameCopyToTexture(self.0, q.raw(), &dest),
            }
        })
    }
}
fn check(status: u32) -> Result<()> {
    if status == WC_OK {
        Ok(())
    } else {
        Err(Error(status))
    }
}
pub struct Movie {
    reader: *mut AV1Reader,
    config: WCVideoDecoderConfig,
}
impl Drop for Movie {
    fn drop(&mut self) {
        unsafe { av1Close(self.reader) }
    }
}
pub struct Chunk {
    pub timestamp: i64,
    pub duration: i64,
    pub key: bool,
    pub bytes: Vec<u8>,
}
impl Movie {
    pub fn open(url: &str) -> Promise<Movie> {
        path(url, |s| {
            Promise::wrap(unsafe { av1Open(s) }, |p| {
                let mut config = Default::default();
                let reader = unsafe { av1TakeReader(p, &mut config) };
                if reader.is_null() {
                    Err(Error(WEB_ENCODING))
                } else {
                    Ok(Movie { reader, config })
                }
            })
        })
    }
    pub fn supported(&self) -> Promise<bool> {
        Promise::wrap(
            unsafe { wcVideoDecoderIsConfigSupported(&self.config) },
            |p| Ok(unsafe { webPromiseGetNumber(p) != 0 }),
        )
    }
    pub async fn seek(&mut self, time: i64) -> Result<i64> {
        Ok(number(unsafe { av1Seek(self.reader, time) }).await? as i64)
    }
    pub async fn read(&mut self) -> Result<Option<Chunk>> {
        Promise::wrap(unsafe { av1Read(self.reader) }, |p| {
            let mut c = WCEncodedVideoChunk::default();
            if !unsafe { av1GetChunk(p, &mut c) } {
                return Ok(None);
            }
            let bytes =
                unsafe { std::slice::from_raw_parts(c.data.cast::<u8>(), c.byteLength) }.to_vec();
            Ok(Some(Chunk {
                timestamp: c.timestamp,
                duration: c.duration,
                key: c.type_ == WC_KEY,
                bytes,
            }))
        })
        .await
    }
}
pub struct Decoder(WCVideoDecoder);
impl Drop for Decoder {
    fn drop(&mut self) {
        unsafe { wcVideoDecoderClose(self.0) }
    }
}
impl Decoder {
    pub fn new(movie: &Movie) -> Result<Self> {
        let decoder = unsafe { wcVideoDecoderCreateQueued() };
        if decoder.is_null() {
            return Err(Error(WEB_QUOTA));
        }
        let d = Decoder(decoder);
        check(unsafe { wcVideoDecoderConfigure(decoder, &movie.config) })?;
        Ok(d)
    }
    pub fn next_frame(&self) -> Option<Result<VideoFrame>> {
        let mut frame = std::ptr::null_mut();
        let status = unsafe { wcVideoDecoderNextFrame(self.0, &mut frame) };
        if status != WC_OK {
            return Some(Err(Error(status)));
        }
        (!frame.is_null()).then(|| Ok(VideoFrame(frame)))
    }
    pub fn next_frame_async(&self) -> Promise<Option<VideoFrame>> {
        Promise::wrap(unsafe { wcVideoDecoderNextFrameAsync(self.0) }, |p| {
            let frame = unsafe { webPromiseTakeVideoFrame(p) };
            Ok((!frame.is_null()).then(|| VideoFrame(frame)))
        })
    }
    pub fn decode_ready(&self) -> Promise<()> {
        unit(unsafe { wcVideoDecoderDecodeReady(self.0) })
    }
    pub fn decode(&self, c: &Chunk) -> Result<()> {
        check(unsafe {
            wcVideoDecoderDecode(
                self.0,
                &WCEncodedVideoChunk {
                    timestamp: c.timestamp,
                    duration: c.duration,
                    type_: if c.key { WC_KEY } else { WC_DELTA },
                    data: c.bytes.as_ptr().cast(),
                    byteLength: c.bytes.len(),
                },
            )
        })
    }
    pub fn flush(&self) -> Promise<()> {
        unit(unsafe { wcVideoDecoderFlush(self.0) })
    }
    pub fn reset(&self, movie: &Movie) -> Result<()> {
        check(unsafe { wcVideoDecoderReset(self.0) })?;
        check(unsafe { wcVideoDecoderConfigure(self.0, &movie.config) })
    }
}

impl AudioContext {
    /// Run a stereo processor in the audio helper. Each slice holds two
    /// 128-sample planes. The helper owns the closure until processing stops.
    pub fn worklet<F>(&self, process: F) -> Result<AudioNode>
    where
        F: FnMut(&[f32], &mut [f32], &WAAudioWorkletGlobalScope) -> bool + Send + 'static,
    {
        unsafe extern "C" fn run<F>(
            input: *const f32,
            output: *mut f32,
            scope: *const WAAudioWorkletGlobalScope,
            ptr: *mut c_void,
        ) -> bool
        where
            F: FnMut(&[f32], &mut [f32], &WAAudioWorkletGlobalScope) -> bool,
        {
            // Default options provide two disjoint stereo planes per port.
            unsafe {
                (&mut *ptr.cast::<F>())(
                    std::slice::from_raw_parts(input, 256),
                    std::slice::from_raw_parts_mut(output, 256),
                    &*scope,
                )
            }
        }
        unsafe extern "C" fn destroy<F>(ptr: *mut c_void) {
            unsafe { drop(Box::from_raw(ptr.cast::<F>())) }
        }
        let ptr = Box::into_raw(Box::new(process)).cast();
        let node = unsafe {
            waAudioWorkletNodeCreateOwned(
                self.0,
                std::ptr::null(),
                Some(run::<F>),
                ptr,
                Some(destroy::<F>),
            )
        };
        if node.is_null() {
            unsafe { destroy::<F>(ptr) };
            return Err(Error(WEB_REFUSED));
        }
        Ok(AudioNode(node))
    }
    pub fn source(&self, buffer: &AudioBuffer) -> Result<AudioNode> {
        let node = unsafe { waBaseAudioContextCreateBufferSource(self.0) };
        if node.is_null() {
            return Err(Error(WEB_REFUSED));
        }
        unsafe { waAudioBufferSourceNodeSetBuffer(node, buffer.0) }
        Ok(AudioNode(node))
    }
    pub fn connect(&self, node: &AudioNode) {
        unsafe {
            waAudioNodeConnect(node.0, waBaseAudioContextGetDestination(self.0), 0, 0);
        }
    }
}

/// A compressed audio node. Connect the node to a destination before play.
pub struct Stream(pub AudioNode);
impl AudioContext {
    pub fn open_stream(&self, url: &str, track: u32) -> Promise<Stream> {
        path(url, |s| {
            Promise::wrap(unsafe { zeusStreamOpen(self.0, s, track) }, |p| {
                let node = unsafe { zeusStreamTake(p) };
                if node.is_null() {
                    Err(Error(WEB_ENCODING))
                } else {
                    Ok(Stream(AudioNode(node)))
                }
            })
        })
    }
    pub fn open_film(&self, url: &str, track: u32) -> Promise<Film> {
        path(url, |s| {
            Promise::wrap(unsafe { zeusFilmOpen(self.0, s, track) }, |p| {
                let film = unsafe { zeusFilmTake(p) };
                if film.is_null() {
                    Err(Error(WEB_ENCODING))
                } else {
                    Ok(Film(film))
                }
            })
        })
    }
}
impl Stream {
    pub fn play(&self) -> bool {
        unsafe { zeusStreamPlay(self.0.0) }
    }
    pub fn pause(&self) {
        unsafe { zeusStreamPause(self.0.0) }
    }
    pub fn seek(&self, seconds: f64) -> bool {
        unsafe { zeusStreamSeek(self.0.0, seconds) }
    }
    pub fn set_loop(&self, on: bool) {
        unsafe { zeusStreamLoop(self.0.0, on) }
    }
    pub fn position(&self) -> f64 {
        unsafe { zeusStreamPosition(self.0.0) }
    }
    pub fn duration(&self) -> f64 {
        unsafe { zeusStreamDuration(self.0.0) }
    }
    pub fn state(&self) -> ZeusStreamState {
        unsafe { zeusStreamState(self.0.0) }
    }
}
/// Synchronized AV1 movie. Calls stay on the creating thread.
pub struct Film(*mut ZeusFilm);
impl Drop for Film {
    fn drop(&mut self) {
        unsafe { zeusFilmClose(self.0) }
    }
}
impl Film {
    pub fn play(&mut self) {
        unsafe { zeusFilmPlay(self.0) }
    }
    pub fn pause(&mut self) {
        unsafe { zeusFilmPause(self.0) }
    }
    pub fn seek(&mut self, seconds: f64) -> bool {
        unsafe { zeusFilmSeek(self.0, seconds) }
    }
    pub fn position(&self) -> f64 {
        unsafe { zeusFilmPosition(self.0) }
    }
    pub fn duration(&self) -> f64 {
        unsafe { zeusFilmDuration(self.0) }
    }
    pub fn set_loop(&mut self, on: bool) {
        unsafe { zeusFilmLoop(self.0, on) }
    }
    pub fn ended(&self) -> bool {
        unsafe { zeusFilmEnded(self.0) }
    }
    pub fn select_audio(&mut self, n: u32) -> bool {
        unsafe { zeusFilmSelectAudio(self.0, n) }
    }
    pub fn language(&self, text: bool, n: u32) -> Option<&str> {
        let s = unsafe { zeusFilmLanguage(self.0, text, n) };
        if s.is_null() {
            None
        } else {
            unsafe { std::ffi::CStr::from_ptr(s) }.to_str().ok()
        }
    }
    pub fn subtitle(&self, n: u32) -> Option<&str> {
        let s = unsafe { zeusFilmSubtitle(self.0, n) };
        if s.is_null() {
            None
        } else {
            unsafe { std::ffi::CStr::from_ptr(s) }.to_str().ok()
        }
    }
    pub fn update(&mut self) -> Result<Option<VideoFrame>> {
        let mut f = std::ptr::null_mut();
        check(unsafe { zeusFilmUpdate(self.0, &mut f) })?;
        Ok((!f.is_null()).then(|| VideoFrame(f)))
    }
}
