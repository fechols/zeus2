//! Queue a screenshot in the presentation submission. SDL resources stay
//! on the renderer thread. A bounded worker encodes and writes PNGs.
use super::{PixelFormat, Ui};
use anyhow::{Result, ensure};
use crossbeam_channel::{Receiver, Sender};
use sdl3_sys::{rect::SDL_Rect, render::SDL_Renderer};
use std::{ffi::c_void, path::PathBuf};

unsafe extern "C" {
    fn Zeus_SDLFinishCaptures(renderer: *mut SDL_Renderer) -> bool;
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
    pub fn new(vulkan: bool) -> Result<Self> {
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
            // Only the menu and SDL's windowless software tests can get here.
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
        self.drain(ui, true)
    }
    fn drain(&mut self, ui: &Ui, save: bool) -> Result<()> {
        // Consume every ticket even if conversion or a previous write failed.
        let mut result = Ok(());
        for (path, ticket, w, h) in std::mem::take(&mut self.pending) {
            let mut bytes = if save {
                vec![0; w as usize * h as usize * 4]
            } else {
                Vec::new()
            };
            let dest = if save { bytes.as_mut_ptr() } else { std::ptr::null_mut() };
            // SAFETY: each ticket is consumed once and its recorded extent
            // matches the destination. A null destination discards the copy.
            let ok = unsafe { Zeus_SDLCollect(ui.canvas.raw(), ticket, dest) };
            if save {
                result = result.and(if ok {
                    self.write(path, (w, h, bytes))
                } else {
                    Err(anyhow::anyhow!("collecting screenshot: {}", sdl3::get_error()))
                });
            }
        }
        result
    }
    pub fn poll(&mut self) -> Option<Result<PathBuf>> {
        let result = self.results.try_recv().ok()?;
        self.writing -= 1;
        Some(result)
    }
    pub fn finish(mut self, ui: &Ui, presented: bool) -> Result<()> {
        let mut result = Ok(());
        if !self.pending.is_empty() {
            // SAFETY: the window is still alive. Only the last submission
            // can be pending, and gameplay has already stopped.
            let ready = unsafe { Zeus_SDLFinishCaptures(ui.canvas.raw()) };
            result = self.drain(ui, ready && presented);
            if !ready {
                result = Err(anyhow::anyhow!("the last screenshot could not finish"));
            }
        }
        for _ in 0..self.writing {
            result = result.and(self.results.recv()?.map(|_| ()));
        }
        result
    }
}
