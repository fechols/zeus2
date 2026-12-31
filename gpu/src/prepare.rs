//! The host holds native resources across asynchronous submissions. No guest
//! pointer is dereferenced once the submitting call returns.
use super::*;
use abi::abi64 as desc;

pub(super) fn destination(memory:&dyn Memory, at:u64) -> R<desc::TexelCopyTextureInfo> {
    let g = Guest(memory);
    if memory.wide() {return g.get(at);}
    let t:abi::abi32::TexelCopyTextureInfo = g.get(at)?;
    Ok(desc::TexelCopyTextureInfo { texture:t.texture.into(), mip_level:t.mip_level,
        origin:desc::Origin3D {x:t.origin.x,y:t.origin.y,z:t.origin.z}, aspect:t.aspect })
}
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

type Work = Box<dyn FnOnce() + Send>;
type Upload = Box<dyn FnOnce(&[u8]) -> R<()> + Send>;

// WebError values in webpromise.h.
const QUOTA: u32 = 1;
const INVALID: u32 = 3;
const ABORTED: u32 = 5;
const BUSY: u32 = 7;

pub(super) struct Resize {
    id: u32,
    owner: usize,
    device: usize,
    reserved: u64,
    result: Receiver<(Option<share::Allocate>, R<screen::Prepared>)>,
    cancelled: bool,
}

impl Engine {
    pub fn upload_job(&mut self, memory: &dyn Memory, a: &[u64]) -> R<Upload> {
        let g = Guest(memory);
        let q = *a.first().ok_or("missing queue")?;
        if !matches!(self.object(q)?, Object::Queue(_)) {
            return Err("invalid queue".into());
        }
        let device = self.device(q)?;
        let queue = self.queue.clone();
        let gpu = self.device.clone();
        let lost = self.devices[device].invalid.clone();
        match *a {
            [_, buffer, offset, _, start, size] => {
                let b = self.buffer(buffer)?;
                if !b.usage().contains(wgpu::BufferUsages::COPY_DST)
                    || offset % 4 != 0
                    || size % 4 != 0
                    || offset.checked_add(size).is_none_or(|end| end > b.size())
                {
                    return Err("invalid buffer range".into());
                }
                let end = start.checked_add(size).ok_or("invalid source range")?;
                Ok(Box::new(move |data| {
                    let bytes = data
                        .get(start as usize..end as usize)
                        .ok_or("short source")?;
                    if lost.load(std::sync::atomic::Ordering::Acquire) {
                        return Err("device lost".into());
                    }
                    shader::validated(&gpu, || {
                        queue.write_buffer(&b, offset, bytes);
                        Ok(())
                    })
                }))
            }
            [_, dst, layout, _, size] => {
                let to = destination(memory,dst)?;
                let l: desc::TexelCopyBufferLayout = g.get(layout)?;
                let s: desc::Extent3D = g.get(size)?;
                // A display texture may already have been handed back to SDL
                // when the worker runs. Only ordinary textures are eligible.
                if self.slot(to.texture.into())?.surface {
                    return Err("display texture".into());
                }
                let t = self.texture(to.texture)?;
                let aspect = conv::aspect(to.aspect)?;
                let origin = wgpu::Origin3d {
                    x: to.origin.x,
                    y: to.origin.y,
                    z: to.origin.z,
                };
                let mip = to.mip_level;
                let extent = wgpu::Extent3d {
                    width: s.width,
                    height: s.height,
                    depth_or_array_layers: s.depth_or_array_layers,
                };
                let stride = |v| (v != u32::MAX).then_some(v);
                let layout = wgpu::TexelCopyBufferLayout {
                    offset: l.offset,
                    bytes_per_row: stride(l.bytes_per_row),
                    rows_per_image: stride(l.rows_per_image),
                };
                if !t.usage().contains(wgpu::TextureUsages::COPY_DST)
                    || t.sample_count() != 1
                    || mip >= t.mip_level_count()
                {
                    return Err("invalid texture destination".into());
                }
                Ok(Box::new(move |data| {
                    if lost.load(std::sync::atomic::Ordering::Acquire) {
                        return Err("device lost".into());
                    }
                    // Use the same block, layer, aspect and layout validation
                    // as a normal write, with errors captured on this thread.
                    shader::validated(&gpu, || {
                        queue.write_texture(
                            wgpu::TexelCopyTextureInfo {
                                texture: &t,
                                mip_level: mip,
                                origin,
                                aspect,
                            },
                            data,
                            layout,
                            extent,
                        );
                        Ok(())
                    })
                }))
            }
            _ => Err("invalid arguments".into()),
        }
    }

    pub fn begin_resize(
        &mut self,
        memory: &dyn Memory,
        surface: u64,
        at: u64,
        worker: &Sender<Work>,
    ) -> Result<u32, u32> {
        self.reap_cancelled();
        if self.resize.is_some() {
            return Err(BUSY);
        }
        let g = Guest(memory);
        self.surface(surface).map_err(|_| INVALID)?;
        let c: desc::SurfaceConfiguration = if memory.wide() { g.get(at).map_err(|_|INVALID)? } else {
            let src:abi::abi32::SurfaceConfiguration = g.get(at).map_err(|_|INVALID)?;
            desc::SurfaceConfiguration {
                next_in_chain:src.next_in_chain.into(), device:src.device.into(), format:src.format, usage:src.usage,
                width:src.width, height:src.height, view_format_count:src.view_format_count.into(),
                view_formats:src.view_formats.into(), alpha_mode:src.alpha_mode, present_mode:src.present_mode
            }
        };
        if !matches!(self.object(c.device), Ok(Object::Device(_))) {
            return Err(INVALID);
        }
        let device = self.device(c.device).map_err(|_| ABORTED)?;
        let format = conv::format(c.format).map_err(|_| INVALID)?;
        let size = (c.width, c.height);
        if !self.valid_surface_size(c.width, c.height)
            || format.remove_srgb_suffix() != wgpu::TextureFormat::Rgba8Unorm
            || c.view_format_count > 16
        {
            return Err(INVALID);
        }
        let views = g
            .array::<u32>(c.view_formats, c.view_format_count)
            .map_err(|_| INVALID)?
            .into_iter()
            .map(conv::format)
            .collect::<R<Vec<_>>>()
            .map_err(|_| INVALID)?;
        if views
            .iter()
            .any(|f| f.remove_srgb_suffix() != format.remove_srgb_suffix())
        {
            return Err(INVALID);
        }
        let usage = if c.usage == 0 {
            wgpu::TextureUsages::RENDER_ATTACHMENT
        } else {
            conv::texture_usage(c.usage).map_err(|_| INVALID)?
        };
        let shared = self.surface.allocate.is_some()
            && format == wgpu::TextureFormat::Rgba8Unorm
            && share::USAGE.contains(usage);
        let id = self.resize_id.checked_add(1).ok_or(QUOTA)?;
        // Copy mode includes pitch padding. Reserve enough for fallback too.
        let reserved = screen::Surface::bytes(c.width, c.height, false);
        if self.hold(reserved).is_err() {
            // The refusal is reported through the promise, not as the next
            // refused call's error type.
            self.out_of_memory = false;
            return Err(QUOTA);
        }
        self.resize_id = id;
        let (tx, result) = mpsc::channel();
        let gpu = self.device.clone();
        let queue = self.queue.clone();
        let mut allocate = self.surface.allocate.take();
        let job = move || {
            let prepared = shader::validated(&gpu, || {
                if shared {
                    match screen::Prepared::configure_shared(
                        allocate.as_mut().unwrap(),
                        &gpu,
                        &queue,
                        size,
                        &views,
                    ) {
                        Ok(p) => return Ok(p),
                        Err(_) => allocate = None,
                    }
                }
                let texture = gpu.create_texture(&wgpu::TextureDescriptor {
                    label: Some("replacement surface"),
                    size: wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: usage | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &views,
                    texture_binding_view_dimension: None,
                });
                Ok(screen::Prepared::configure(&gpu, texture))
            });
            let _ = tx.send((allocate, prepared));
        };
        if worker.send(Box::new(job)).is_err() {
            self.give(reserved);
            return Err(ABORTED);
        }
        self.resize = Some(Resize {
            id,
            owner: memory.owner(),
            device,
            reserved,
            result,
            cancelled: false,
        });
        Ok(id)
    }

    // A synchronous configure supersedes pending work. Keep its memory
    // charged until the worker has dropped the unpublished generation.
    pub(super) fn cancel_resize(&mut self) {
        self.acquired = None;
        if let Some(p) = &mut self.resize {
            p.cancelled = true;
        }
        self.reap_cancelled();
    }
    // A synchronous configure needs the allocator back before it chooses
    // between shared and copied pictures. The job never takes the engine.
    pub(super) fn cancel_resize_and_wait(&mut self) {
        self.acquired = None;
        let Some(p) = self.resize.take() else { return };
        if let Ok((allocate, _)) = p.result.recv() {
            self.surface.allocate = allocate;
        }
        self.give(p.reserved);
    }
    pub(super) fn reap_cancelled(&mut self) {
        let Some(p) = &self.resize else { return };
        if !p.cancelled {
            return;
        }
        match p.result.try_recv() {
            Err(TryRecvError::Empty) => return,
            Ok((allocate, _)) => self.surface.allocate = allocate,
            Err(TryRecvError::Disconnected) => {}
        }
        let reserved = self.resize.take().unwrap().reserved;
        self.give(reserved);
    }

    /// Only the submitting rank commits, at an event turn outside an
    /// acquire/present pair. The FIFO retains its original leases.
    pub fn poll_resize(&mut self, owner: usize, id: u32, closing: bool) -> Option<u32> {
        self.reap_cancelled();
        let Some(p) = &mut self.resize else {
            return Some(ABORTED);
        };
        if p.id != id || p.owner != owner || p.cancelled {
            return Some(ABORTED);
        }
        if closing || self.devices[p.device].lost || self.loss.get().is_some() {
            p.cancelled = true;
            return Some(ABORTED);
        }
        if self.acquired.is_some() {
            return None;
        }
        let result = match p.result.try_recv() {
            Err(TryRecvError::Empty) => return None,
            other => other,
        };
        let reserved = self.resize.take().unwrap().reserved;
        let Ok((allocate, ready)) = result else {
            self.give(reserved);
            return Some(ABORTED);
        };
        self.surface.allocate = allocate;
        let Ok(prepared) = ready else {
            self.give(reserved);
            return Some(QUOTA);
        };
        let old = std::mem::replace(&mut self.surface_held, reserved);
        let refund = self.surface.unconfigure(old);
        self.surface.install(prepared);
        self.give(refund);
        Some(0)
    }
}
