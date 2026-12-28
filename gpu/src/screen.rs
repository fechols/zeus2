//! FIFO output. The producer only enqueues copies and fences. The progress
//! thread waits for the GPU and unpads rows outside the engine mutex.
use crate::share;
use std::collections::VecDeque;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, SyncSender},
};

const ROW: u32 = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
pub const SHARED: usize = share::SLOTS;
const COPIES: usize = 3;

#[derive(Default)]
pub struct Completed {
    /// Snapshot at present time, before the progress thread sees this image.
    pub scaling: u8,
    pub sequence: u64,
    pub generation: u64,
    pub index: Option<u32>,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub readback_us: u64,
}
struct Pending {
    image: Completed,
    source: Option<wgpu::Buffer>,
    ready: Receiver<bool>,
    started: std::time::Instant,
}
struct Lease {
    sequence: u64,
    generation: u64,
    index: usize,
    // Keep each generation alive until its last presentation is acknowledged.
    _ring: Arc<Vec<wgpu::Texture>>,
}
pub(crate) struct Surface {
    pub scaling: u8,
    pub allocate: Option<share::Allocate>,
    pub texture: Option<wgpu::Texture>,
    ring: Arc<Vec<wgpu::Texture>>,
    current: usize,
    grant: u64,
    leases: VecDeque<Lease>,
    generation: u64,
    next: u64,
    free: Vec<wgpu::Buffer>,
    pending: VecDeque<(u64, u64)>,
    work: SyncSender<Pending>,
    complete: Receiver<Result<(Completed, Option<wgpu::Buffer>), String>>,
    stop: Arc<AtomicBool>,
    retired: Vec<(u64, u64)>,
}
impl Drop for Surface {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}
impl Surface {
    pub fn new(device: &wgpu::Device) -> Result<Self, String> {
        let (work, inbox) = mpsc::sync_channel::<Pending>(SHARED);
        let (finished, complete) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (closed, gpu) = (stop.clone(), device.clone());
        std::thread::Builder::new()
            .name("gpu-progress".into())
            .spawn(move || {
                while !closed.load(Ordering::Acquire) {
                    let mut p = match inbox.recv_timeout(std::time::Duration::from_millis(2)) {
                        Ok(p) => p,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(_) => {
                            let _ = gpu.poll(wgpu::PollType::Poll);
                            continue;
                        }
                    };
                    let result = (|| {
                        loop {
                            if closed.load(Ordering::Acquire) {
                                return Err("surface closed".to_string());
                            }
                            let _ = gpu.poll(wgpu::PollType::Poll);
                            match p.ready.recv_timeout(std::time::Duration::from_micros(100)) {
                                Ok(true) => break,
                                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                                _ => return Err("GPU failed to complete a picture".into()),
                            }
                        }
                        if let Some(buffer) = &p.source {
                            let row = p.image.width * 4;
                            let view = buffer.get_mapped_range(..).map_err(|e| e.to_string())?;
                            p.image.rgba.reserve_exact(row as usize * p.image.height as usize);
                            for pixels in view.chunks(row.next_multiple_of(ROW) as usize) {
                                p.image.rgba.extend_from_slice(&pixels[..row as usize]);
                            }
                            drop(view);
                            buffer.unmap();
                        }
                        p.image.readback_us = p.started.elapsed().as_micros() as u64;
                        Ok((p.image, p.source))
                    })();
                    if finished.send(result).is_err() {
                        break;
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            scaling: 0,
            work,
            complete,
            stop,
            allocate: None,
            texture: None,
            ring: Arc::default(),
            current: 0,
            grant: 0,
            leases: VecDeque::new(),
            generation: 0,
            next: 0,
            free: vec![],
            pending: VecDeque::new(),
            retired: vec![],
        })
    }
    pub fn install(&mut self, p: Prepared) {
        self.texture = p.texture;
        self.free = p.free;
        self.ring = Arc::new(p.ring);
        self.grant = p.grant;
        self.select();
    }
    pub fn unconfigure(&mut self, held: u64) -> u64 {
        self.retired.push((self.generation, held));
        self.generation += 1;
        self.ring = Arc::default();
        self.grant = 0;
        self.texture = None;
        self.free.clear();
        self.refund()
    }
    fn refund(&mut self) -> u64 {
        let mut released = 0;
        self.retired.retain(|&(g, n)| {
            if self.leases.iter().any(|l| l.generation == g)
                || self.pending.iter().any(|&(_, generation)| generation == g)
            {
                true
            } else {
                released += n;
                false
            }
        });
        released
    }
    pub fn bytes(width: u32, height: u32, shared: bool) -> u64 {
        let row = u64::from(width) * 4;
        let total = if shared {
            row * SHARED as u64
        } else {
            row + row.next_multiple_of(ROW as u64) * COPIES as u64
        };
        total.saturating_mul(height.into())
    }
    fn select(&mut self) {
        if self.ring.is_empty() {
            return;
        }
        let free = (0..self.ring.len()).find(|&i| {
            !self
                .leases
                .iter()
                .any(|l| l.generation == self.generation && l.index == i)
        });
        self.texture = free.map(|i| {
            self.current = i;
            self.ring[i].clone()
        });
    }
    pub fn blocked(&self) -> bool {
        self.pending.len() >= SHARED
            || (!self.ring.is_empty() && self.texture.is_none())
            || (self.texture.is_some() && self.ring.is_empty() && self.free.is_empty())
    }
    pub fn outstanding(&self) -> usize {
        self.pending.len()
    }
    pub fn acknowledge(&mut self, seq: u64, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<u64, String> {
        if seq > 0 {
            for lease in &self.leases {
                if lease.sequence <= seq && lease.generation == self.generation {
                    share::acquire(device, queue, &self.ring[lease.index])?;
                }
            }
            self.leases.retain(|l| l.sequence > seq);
            self.select();
        }
        Ok(self.refund())
    }
    pub fn present(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> bool {
        if self.blocked() {
            return false;
        }
        let Some(texture) = &self.texture else { return false };
        let started = std::time::Instant::now();
        let mut encoder = device.create_command_encoder(&Default::default());
        let mut image = Completed {
            scaling: self.scaling,
            sequence: self.next + 1,
            ..Default::default()
        };
        let (tx, ready) = mpsc::channel();
        let source = if !self.ring.is_empty() {
            encoder.transition_resources(
                std::iter::empty(),
                std::iter::once(wgpu::TextureTransition {
                    texture,
                    selector: None,
                    state: share::HANDED,
                }),
            );
            let transitions = encoder.finish();
            let mut encoder = device.create_command_encoder(&Default::default());
            if share::transfer(device, &mut encoder, texture, false).is_err() || queue.submit([transitions, encoder.finish()]).is_none() {
                return false;
            }
            queue.on_submitted_work_done(move || {
                let _ = tx.send(true);
            });
            image.index = Some(self.current as u32);
            image.generation = self.grant;
            self.leases.push_back(Lease {
                sequence: image.sequence,
                generation: self.generation,
                index: self.current,
                _ring: self.ring.clone(),
            });
            self.select();
            None
        } else {
            let buffer = self.free.pop().unwrap();
            image.width = texture.width();
            image.height = texture.height();
            let layout = wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some((image.width * 4).next_multiple_of(ROW)),
                rows_per_image: None,
            };
            encoder.copy_texture_to_buffer(
                texture.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout,
                },
                texture.size(),
            );
            if queue.submit([encoder.finish()]).is_none() {
                self.free.push(buffer);
                return false;
            }
            buffer.map_async(wgpu::MapMode::Read, .., move |r| {
                let _ = tx.send(r.is_ok());
            });
            Some(buffer)
        };
        self.next += 1;
        self.pending.push_back((self.next, self.generation));
        self.work
            .try_send(Pending {
                image,
                source,
                ready,
                started,
            })
            .is_ok()
    }
    pub fn take(&mut self) -> Result<Option<Completed>, String> {
        let (image, buffer) = match self.complete.try_recv() {
            Ok(v) => v?,
            Err(mpsc::TryRecvError::Empty) => return Ok(None),
            Err(_) => return Err("GPU progress worker stopped".into()),
        };
        let (sequence, generation) = self.pending.pop_front().ok_or("unexpected picture")?;
        if sequence != image.sequence {
            return Err("out of order GPU picture".into());
        }
        if generation == self.generation
            && let Some(b) = buffer
        {
            self.free.push(b)
        }
        Ok(Some(image))
    }
}

/// Resources for a configuration that has not been made visible yet.
/// The old FIFO, leases and sequence numbers stay on the live surface.
#[derive(Default)]
pub(super) struct Prepared {
    pub texture: Option<wgpu::Texture>,
    free: Vec<wgpu::Buffer>,
    ring: Vec<wgpu::Texture>,
    grant: u64,
}
impl Prepared {
    pub fn configure_shared(
        allocate: &mut share::Allocate,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        size: (u32, u32),
        views: &[wgpu::TextureFormat],
    ) -> Result<Self, String> {
        let mutable = views.iter().any(|&v| v != wgpu::TextureFormat::Rgba8Unorm);
        let grant = allocate(size.0, size.1, mutable)?;
        let ring = grant.handles.into_iter()
            .map(|h| share::import(device, queue, size, views, h, grant.bytes, grant.memory_type))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self { grant: grant.generation, ring, ..Default::default() })
    }
    pub fn configure(device: &wgpu::Device, texture: wgpu::Texture) -> Self {
        let size = u64::from((texture.width() * 4).next_multiple_of(ROW)) * u64::from(texture.height());
        let free = (0..COPIES)
            .map(|_| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("FIFO readback"),
                    size,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                })
            })
            .collect();
        Self { texture: Some(texture), free, ..Default::default() }
    }
}
