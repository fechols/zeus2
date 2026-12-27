//! The cartridge's surface: pictures of RGBA8 and no window. Either they
//! are shared with the console's process, which draws them itself (no
//! copy), or presenting copies the picture to a buffer that `take` reads.

use crate::share::{self, Picture};
use std::collections::VecDeque;

/// wgpu's alignment of a row copied to a buffer.
const ROW: u32 = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;

/// Shared pictures: one the cartridge draws, one the GPU may still be
/// drawing, one the console shows and one it showed before.
pub const SHARED: usize = 4;

#[derive(Default)]
pub(crate) struct Surface {
    /// The texture `wgpuSurfaceGetCurrentTexture` gives, once configured.
    pub texture: Option<wgpu::Texture>,
    /// The last picture presented, each row padded to `ROW`.
    picture: Option<wgpu::Buffer>,
    /// A picture was presented and not yet taken.
    presented: bool,
    /// The console asked for pictures it can open.
    pub share: bool,
    /// The shared pictures, and which of them `texture` is.
    ring: Vec<wgpu::Texture>,
    current: usize,
    /// How the console opens them, until it has been told.
    fresh: Vec<Picture>,
    /// Pictures presented and not handed over, oldest first, each with
    /// the GPU's work that draws it.
    drawn: VecDeque<(u32, wgpu::SubmissionIndex)>,
}

impl Surface {
    /// Shared pictures of this size, if the GPU can make them.
    pub fn configure_shared(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, size: (u32, u32), view_formats: &[wgpu::TextureFormat]) -> Result<(), String> {
        let made = (0..SHARED).map(|_| share::export(device, queue, size, view_formats)).collect::<Result<Vec<_>, _>>()?;
        (self.ring, self.fresh) = made.into_iter().unzip();
        (self.texture, self.current) = (Some(self.ring[0].clone()), 0);
        Ok(())
    }

    pub fn configure(&mut self, device: &wgpu::Device, texture: wgpu::Texture) {
        let size = u64::from((texture.width() * 4).next_multiple_of(ROW)) * u64::from(texture.height());
        let usage = wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ;
        self.picture = Some(device.create_buffer(&wgpu::BufferDescriptor { label: Some("the presented picture"), size, usage, mapped_at_creation: false }));
        (self.texture, self.presented) = (Some(texture), false);
    }

    pub fn unconfigure(&mut self) {
        *self = Surface { share: self.share, ..Surface::default() };
    }

    /// The bytes of the GPU's memory a surface of this size holds.
    pub fn bytes(&self, width: u32, height: u32) -> u64 {
        let picture = u64::from(width) * 4 * u64::from(height);
        if self.share { picture * SHARED as u64 } else { picture + u64::from((width.saturating_mul(4)).next_multiple_of(ROW)) * u64::from(height) }
    }

    /// False if the surface is not configured.
    pub fn present(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        let Some(texture) = &self.texture else { return false };
        let mut encoder = device.create_command_encoder(&Default::default());
        if !self.ring.is_empty() {
            encoder.transition_resources(std::iter::empty(), std::iter::once(wgpu::TextureTransition { texture, selector: None, state: share::HANDED }));
            // (No work was taken if the device is lost: nothing to show.)
            let Some(work) = queue.submit([encoder.finish()]) else { return false };
            self.drawn.push_back((self.current as u32, work));
            self.current = (self.current + 1) % self.ring.len();
            self.texture = Some(self.ring[self.current].clone());
            return true;
        }
        let Some(picture) = &self.picture else { return false };
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some((texture.width() * 4).next_multiple_of(ROW)), rows_per_image: None };
        encoder.copy_texture_to_buffer(texture.as_image_copy(), wgpu::TexelCopyBufferInfo { buffer: picture, layout }, texture.size());
        queue.submit([encoder.finish()]);
        self.presented = true;
        true
    }

    /// How the console opens the shared pictures, once after each configure.
    pub fn take_pictures(&mut self) -> Vec<Picture> {
        std::mem::take(&mut self.fresh)
    }

    /// Prefer the newest completed picture. If an older picture is
    /// queued, let the GPU keep drawing the new one while we hand it over.
    pub fn take_shared(&mut self, device: &wgpu::Device) -> Option<u32> {
        let done = |work: &wgpu::SubmissionIndex, wait| device.poll(wgpu::PollType::Wait { submission_index: Some(work.clone()), timeout: wait }).is_ok();
        let newest = self.drawn.len().checked_sub(1)?;
        // With no fallback, a transfer finishing just after this poll
        // would repeat the previous picture for a whole refresh. Give
        // that one fence half a millisecond. Input uses a separate pipe.
        let grace = if newest == 0 { std::time::Duration::from_micros(500) } else { std::time::Duration::ZERO };
        let ready = if done(&self.drawn[newest].1, Some(grace)) {
            newest
        } else {
            let before = newest.checked_sub(1)?;
            done(&self.drawn[before].1, None).then_some(before)?
        };
        let index = self.drawn[ready].0;
        self.drawn.drain(..=ready);
        Some(index)
    }

    /// The picture last presented, once: its width, height and RGBA8.
    pub fn take(&mut self, device: &wgpu::Device) -> Option<(u32, u32, Vec<u8>)> {
        let (texture, picture) = (self.texture.as_ref()?, self.picture.as_ref()?);
        if !std::mem::take(&mut self.presented) {
            return None;
        }
        let (width, height) = (texture.width(), texture.height());
        picture.map_async(wgpu::MapMode::Read, .., |_| {});
        device.poll(wgpu::PollType::wait_indefinitely()).ok()?;
        let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
        for row in picture.get_mapped_range(..).ok()?.chunks((width * 4).next_multiple_of(ROW) as usize) {
            rgba.extend_from_slice(&row[..width as usize * 4]);
        }
        picture.unmap();
        Some((width, height, rgba))
    }
}
