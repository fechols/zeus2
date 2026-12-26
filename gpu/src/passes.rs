//! `Engine::report_passes`: what each render pass of a frame moves between the
//! GPU's memory and its tile memory.
//!
//! On the console's smallest machine (the Raspberry Pi 5, a tiling GPU)
//! a pass costs what it loads into its tiles and stores from them, more
//! than what it draws: an attachment whose load operation is Load is read
//! in, one whose store operation is Store is written out, and a resolve
//! target is written out. The report counts those bytes, pass by pass, as
//! the program asked for them. Off unless asked for: nothing is recorded
//! then.

use std::collections::HashMap;

/// One attachment of a pass.
struct Attachment {
    /// `c0`.. for colours, `r0`.. for their resolve targets, `d` and `s`.
    name: String,
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    samples: u32,
    /// "clear", "load", or "ro" (read only: loaded, never written).
    load: &'static str,
    /// "store", "discard", or "-" (read only).
    store: &'static str,
    bytes: u64,
}

struct Pass {
    label: String,
    attachments: Vec<Attachment>,
    draws: u64,
}

impl Pass {
    fn bytes_in(&self) -> u64 {
        self.attachments.iter().filter(|a| a.load == "load" || a.load == "ro").map(|a| a.bytes).sum()
    }
    fn bytes_out(&self) -> u64 {
        self.attachments.iter().filter(|a| a.store == "store").map(|a| a.bytes).sum()
    }
}

pub(crate) struct Report {
    /// A report every this many frames.
    every: u64,
    frames: u64,
    passes: Vec<Pass>,
    /// The pass being begun, before it has a handle.
    pending: Option<Pass>,
    /// An open pass's handle and its place in `passes`.
    open: HashMap<u64, usize>,
    /// A view's mip level, by its handle (a view does not say).
    mips: HashMap<u64, u32>,
    /// A render bundle's draws, by its handle.
    bundles: HashMap<u64, u64>,
}

/// The bytes of one texel of an attachment, per sample.
fn texel_bytes(format: wgpu::TextureFormat, aspect: Option<wgpu::TextureAspect>) -> u64 {
    use wgpu::TextureFormat as F;
    match (format, aspect) {
        (F::Depth16Unorm, _) => 2,
        (F::Depth24Plus | F::Depth32Float, _) => 4,
        (F::Stencil8, _) | (_, Some(wgpu::TextureAspect::StencilOnly)) => 1,
        (F::Depth24PlusStencil8, _) => 4,
        (F::Depth32FloatStencil8, _) => 4,
        (f, _) => f.block_copy_size(None).unwrap_or(4) as u64,
    }
}

fn mb(b: u64) -> f64 {
    b as f64 / (1024.0 * 1024.0)
}

impl Report {
    pub(crate) fn new(every: u64) -> Report {
        Report { every: every.max(1), frames: 0, passes: Vec::new(), pending: None, open: HashMap::new(), mips: HashMap::new(), bundles: HashMap::new() }
    }

    pub(crate) fn view_made(&mut self, handle: u64, mip: u32) {
        self.mips.insert(handle, mip);
    }

    /// The pass about to begin: `begun` gives it its handle.
    pub(crate) fn begin(&mut self, label: Option<&str>) {
        self.pending = Some(Pass { label: label.unwrap_or("(no label)").to_string(), attachments: Vec::new(), draws: 0 });
    }

    /// An attachment of the pending pass: `load`/`store` are webgpu.h's
    /// operations (0 for a part that is not used or read only).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn attachment(&mut self, name: String, view_handle: impl Into<u64>, view: &wgpu::TextureView, aspect: Option<wgpu::TextureAspect>, load: u32, store: u32, resolve: bool) {
        let view_handle: u64 = view_handle.into();
        let mip = self.mips.get(&view_handle).copied().unwrap_or(0);
        let Some(pass) = self.pending.as_mut() else { return };
        let t = view.texture();
        let (width, height, samples) = ((t.width() >> mip).max(1), (t.height() >> mip).max(1), t.sample_count());
        let (load, store) = if resolve {
            ("-", "store")
        } else if load == 0 && store == 0 {
            ("ro", "-")
        } else {
            (
                match load {
                    1 => "load",
                    _ => "clear",
                },
                match store {
                    2 => "discard",
                    _ => "store",
                },
            )
        };
        let bytes = width as u64 * height as u64 * samples as u64 * texel_bytes(t.format(), aspect);
        pass.attachments.push(Attachment { name, format: t.format(), width, height, samples, load, store, bytes });
    }

    pub(crate) fn begun(&mut self, handle: u64) {
        if let Some(pass) = self.pending.take() {
            self.open.insert(handle, self.passes.len());
            self.passes.push(pass);
        }
    }

    pub(crate) fn draw(&mut self, handle: u64) {
        if let Some(&i) = self.open.get(&handle) {
            self.passes[i].draws += 1;
        }
    }

    pub(crate) fn bundle_made(&mut self, handle: u64, draws: u64) {
        self.bundles.insert(handle, draws);
    }

    /// A bundle run in a pass: its draws are the pass's.
    pub(crate) fn bundle_run(&mut self, pass: u64, bundle: impl Into<u64>) {
        let bundle: u64 = bundle.into();
        if let (Some(&i), Some(&draws)) = (self.open.get(&pass), self.bundles.get(&bundle)) {
            self.passes[i].draws += draws;
        }
    }

    pub(crate) fn ended(&mut self, handle: u64) {
        self.open.remove(&handle);
    }

    /// A picture presented: the frame's report, if one is due, and a new
    /// frame.
    pub(crate) fn present(&mut self) {
        self.frames += 1;
        if self.frames % self.every == 0 {
            let (mut all_in, mut all_out) = (0, 0);
            for (n, p) in self.passes.iter().enumerate() {
                let (i, o) = (p.bytes_in(), p.bytes_out());
                all_in += i;
                all_out += o;
                let mut line = format!("zeus: pass {n:3} {:<40} draws {:5} in {:6.2} MB out {:6.2} MB", p.label, p.draws, mb(i), mb(o));
                for a in &p.attachments {
                    let samples = if a.samples > 1 { format!("x{}", a.samples) } else { String::new() };
                    line += &format!(" | {} {:?} {}x{}{} {}/{}", a.name, a.format, a.width, a.height, samples, a.load, a.store);
                }
                eprintln!("{line}");
            }
            eprintln!("zeus: frame {}: {} render passes, in {:.2} MB, out {:.2} MB", self.frames, self.passes.len(), mb(all_in), mb(all_out));
        }
        self.passes.clear();
        self.open.clear();
    }
}
