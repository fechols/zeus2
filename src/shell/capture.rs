//! Queue a screenshot in the presentation submission. SDL resources stay
//! on the renderer thread. A bounded worker encodes and writes PNGs.
use super::{PixelFormat, Ui};
use anyhow::{Result, ensure};
use crossbeam_channel::{Receiver, Sender};
use sdl3_sys::{rect::SDL_Rect, render::SDL_Renderer};
use std::{ffi::c_void, path::PathBuf};

unsafe extern "C" {
    fn Zeus_SDLCapture(renderer: *mut SDL_Renderer, area: *const SDL_Rect) -> *mut c_void;
    fn Zeus_SDLCollect(renderer: *mut SDL_Renderer, ticket: *mut c_void, bytes: *mut u8) -> bool;
}
type Image = (u32, u32, Vec<u8>);
pub struct Captures {
    vulkan: bool,
    pending: Vec<(PathBuf, *mut c_void, u32, u32)>,
    writer: Sender<(PathBuf, Image)>,
    results: Receiver<Result<PathBuf>>,
    writing: usize,
}
impl Captures {
    pub fn new(ui: &Ui) -> Result<Self> {
        // SAFETY: the canvas owns the renderer for the whole session.
        let vulkan =
            unsafe { std::ffi::CStr::from_ptr(sdl3_sys::render::SDL_GetRendererName(ui.canvas.raw())) == c"vulkan" };
        let (writer, jobs) = crossbeam_channel::bounded::<(PathBuf, Image)>(4);
        let (done, results) = crossbeam_channel::unbounded();
        std::thread::Builder::new().name("screenshots".into()).spawn(move || {
            for (path, (w, h, rgba)) in jobs {
                let result = crate::save_png(&path, w, h, &rgba).map(|_| path);
                if done.send(result).is_err() {
                    break;
                }
            }
        })?;
        Ok(Self {
            vulkan,
            writer,
            results,
            pending: Vec::new(),
            writing: 0,
        })
    }
    pub fn request(&mut self, ui: &Ui, path: PathBuf, source: Option<&Image>) -> Result<()> {
        ensure!(self.pending.len() + self.writing < 4, "screenshot queue full");
        if let Some(image) = source {
            return self.write(path, image.clone());
        }
        if self.vulkan {
            let (w, h) = ui.canvas.output_size()?;
            let area = SDL_Rect {
                x: 0,
                y: 0,
                w: w as i32,
                h: h as i32,
            };
            // SAFETY: record on this renderer's thread before presenting.
            let ticket = unsafe { Zeus_SDLCapture(ui.canvas.raw(), &area) };
            ensure!(!ticket.is_null(), "recording screenshot: {}", sdl3::get_error());
            self.pending.push((path, ticket, w, h));
            Ok(())
        } else {
            let surface = ui.canvas.read_pixels(None)?.convert_format(PixelFormat::RGBA32)?;
            let (w, pitch) = (surface.width(), surface.pitch() as usize);
            let data = surface.with_lock(|p| {
                p.chunks(pitch)
                    .flat_map(|row| &row[..w as usize * 4])
                    .copied()
                    .collect()
            });
            self.write(path, (w, surface.height(), data))
        }
    }
    fn write(&mut self, path: PathBuf, image: Image) -> Result<()> {
        self.writer
            .try_send((path, image))
            .map_err(|_| anyhow::anyhow!("screenshot worker unavailable"))?;
        self.writing += 1;
        Ok(())
    }
    /// Called after Zeus_SDLReady confirms the previous submission's fence.
    pub fn collect(&mut self, ui: &Ui) -> Result<()> {
        for (path, ticket, w, h) in std::mem::take(&mut self.pending) {
            let mut bytes = vec![0; w as usize * h as usize * 4];
            // SAFETY: each staging allocation is consumed once. The destination
            // covers the complete area passed into Zeus_SDLCapture.
            ensure!(
                unsafe { Zeus_SDLCollect(ui.canvas.raw(), ticket, bytes.as_mut_ptr()) },
                "collecting screenshot: {}",
                sdl3::get_error()
            );
            self.write(path, (w, h, bytes))?;
        }
        Ok(())
    }
    pub fn poll(&mut self) -> Option<Result<PathBuf>> {
        let result = self.results.try_recv().ok()?;
        self.writing -= 1;
        Some(result)
    }
    pub fn finish(self) -> Result<()> {
        for _ in 0..self.writing {
            self.results.recv()??;
        }
        Ok(())
    }
}
