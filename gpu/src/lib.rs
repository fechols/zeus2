//! The console's GPU: `webgpu.h`'s functions, as a wasm32 cartridge calls
//! them, made on the host's GPU with wgpu (Vulkan). Shaders are SPIR-V 1.6
//! and go to the driver as they are; nothing here compiles a shader.
//!
//! # The host's side, all of it
//!
//! ```ignore
//! let mut gpu = zeus_gpu::Engine::new()?;             // the host's GPU, or why not
//! gpu.set_vram_budget(gpu.vram_total().unwrap_or(1 << 30) / 10 * 8);
//! // Before the cartridge starts: its shaders (SPIR-V bytes, little-endian
//! // words) and its pipeline list, so that none is made while it runs.
//! let wrong: Vec<String> = gpu.prepare_shaders(&modules, |_| {});
//! let made: usize = gpu.prepare_pipelines(&list, |_, _| {});
//! // While it runs: one function of the header (`call::*`, its place in
//! // the header) or of the console's own (`zeus::*`), its arguments as
//! // 64-bit words, and the caller's memory. Returns what the function
//! // returns (0 for none, and for a call refused).
//! let value: u64 = gpu.call(&memory, function, &args);
//! // The picture the cartridge last presented, as tightly packed RGBA8.
//! if let Some((width, height, rgba)) = gpu.take_frame() { /* show it */ }
//! // What to tell whoever builds the cartridge.
//! let misses: u64 = gpu.undeclared_pipelines();        // made while it ran
//! let list: Vec<u8> = gpu.pipeline_list();             // all made, for next time
//! for error in gpu.uncaptured() { /* log */ }       // refusals among them
//! ```
//!
//! Also: [`Engine::vram_held`], [`Engine::set_pipeline_cache`] and
//! [`Engine::pipeline_cache_data`] (the driver's own cache of compiled
//! pipelines, from run to run), [`Engine::report_passes`], [`source_hash`].
//!
//! What a cartridge can and cannot do to the host:
//! - A handle is a number this engine gave (a slot and the slot's
//!   generation), never a host address: one it did not give, or gave and
//!   took back, is refused.
//! - Every pointer is read through [`Memory`], which answers only for the
//!   caller's own memory; counts and lengths are bounded.
//! - wgpu validates every call but a shader's own code. An error is the
//!   device's (WebGPU's error scopes and uncaptured errors), a call this
//!   engine cannot make sense of is a refusal ([`Engine::refusals`]) and
//!   returns 0, and a panic inside a call is caught and refused the same way.
//!
//! Nothing here calls the cartridge back: what finishes later is an event
//! (`zeus::EVENTS`), given when the cartridge asks.
//!
//! The cartridge's `WGPUSurface` is a texture of RGBA8 and no window:
//! `wgpuSurfacePresent` keeps its picture for [`Engine::take_frame`].

mod calls;
mod conv;
mod memory;
mod passes;
mod recipe;
mod screen;
pub mod share;
mod shader;
mod vulkan;
use zeus_spirv as spirv;
#[cfg(test)]
mod tests;

use recipe::Recipe;
use std::collections::{HashMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use zeus as spec;
use zeus_gpu_abi as abi;
/// The header's functions' numbers, as `Engine::call` takes them.
pub use abi::call;
use abi::{Plain, enums};

/// The console's own calls and records, for what the header's functions
/// cannot do in one call (callbacks, mapped memory). The cartridge's
/// `webgpu.h` library makes them.
pub mod zeus {
    /// The most arguments a call has.
    pub const MAX_ARGS: u32 = 16;
    /// (instance, options): the adapter, or 0.
    pub const REQUEST_ADAPTER: u32 = 0x1000;
    /// (adapter, descriptor): the device, or 0.
    pub const REQUEST_DEVICE: u32 = 0x1001;
    /// (buffer, mode, offset, size): the future of a MAPPED event.
    pub const MAP_ASYNC: u32 = 0x1002;
    /// (queue): the future of a WORK_DONE event.
    pub const WORK_DONE: u32 = 0x1003;
    /// (device, event): the innermost error scope taken off and its error,
    /// if it caught one, stored as an event record (its status is
    /// `WGPUPopErrorScopeStatus`). Returns 1.
    pub const POP_ERROR_SCOPE: u32 = 0x1004;
    /// (events, room, wait): up to `room` event records stored at `events`;
    /// returns how many. With `wait` not 0 and none ready, waits for the
    /// GPU's work in hand to finish first.
    pub const EVENTS: u32 = 0x1005;
    /// (buffer, offset, size, to): the mapped bytes copied to memory.
    /// Returns a `WGPUStatus`.
    pub const MAPPED_READ: u32 = 0x1006;
    /// (buffer, offset, size, from): memory copied to the mapped bytes.
    /// Returns a `WGPUStatus`.
    pub const MAPPED_WRITE: u32 = 0x1007;

    /// An event record: the future it answers (64 bits; 0 for an error),
    /// its kind and status (32 bits each), the device (64 bits), an error's
    /// type (`WGPUErrorType`, 32 bits), the message's length (32 bits) and
    /// the message.
    pub const EVENT_FUTURE: u32 = 0;
    pub const EVENT_KIND: u32 = 8;
    pub const EVENT_STATUS: u32 = 12;
    pub const EVENT_DEVICE: u32 = 16;
    pub const EVENT_ERROR: u32 = 24;
    pub const EVENT_LENGTH: u32 = 28;
    pub const EVENT_MESSAGE: u32 = 32;
    pub const EVENT_BYTES: u32 = 512;
    /// A mapping finished: the status is a `WGPUMapAsyncStatus`.
    pub const EVENT_MAPPED: u32 = 1;
    /// The work submitted before WORK_DONE is finished: a
    /// `WGPUQueueWorkDoneStatus`.
    pub const EVENT_WORK_DONE: u32 = 2;
    /// An error no scope caught.
    pub const EVENT_ERROR_UNCAPTURED: u32 = 3;
}

type R<T> = Result<T, String>;

/// The caller's memory, as its CPU has it.
pub trait Memory {
    /// Address space that owns asynchronous callbacks.
    fn owner(&self) -> usize { 0 }
    /// `len` bytes at `addr`, or None if any of them is not memory.
    fn read(&self, addr: u64, len: usize) -> Option<Vec<u8>>;
    /// False, and nothing written, if any of the bytes is not memory that
    /// can be written.
    fn write(&self, addr: u64, bytes: &[u8]) -> bool;
}

/// The most bytes one read of a cartridge's memory may ask for.
const READ_LIMIT: usize = 1 << 30;
/// The most structures after one another (`nextInChain`).
const CHAIN_LIMIT: usize = 16;
const STATUS_SUCCESS: u64 = 1;
const STATUS_ERROR: u64 = 2;

/// Reads of the caller's memory.
struct Guest<'a>(&'a dyn Memory);

impl Guest<'_> {
    fn bytes(&self, addr: impl Into<u64>, len: usize) -> R<Vec<u8>> {
        let addr = addr.into();
        if len == 0 {
            return Ok(Vec::new());
        }
        if len > READ_LIMIT {
            return Err(format!("{len} bytes are too many to read at once"));
        }
        self.0.read(addr, len).ok_or_else(|| format!("{len} bytes at {addr:#x} are not the caller's memory"))
    }

    fn get<T: Plain>(&self, addr: impl Into<u64>) -> R<T> {
        let addr: u64 = addr.into();
        if addr == 0 {
            return Err(format!("a null pointer where {} is needed", std::any::type_name::<T>()));
        }
        Ok(T::from_bytes(&self.bytes(addr, size_of::<T>())?))
    }

    fn opt<T: Plain>(&self, addr: impl Into<u64>) -> R<Option<T>> {
        let addr: u64 = addr.into();
        if addr == 0 { Ok(None) } else { self.get(addr).map(Some) }
    }

    fn array<T: Plain>(&self, addr: impl Into<u64>, count: impl Into<u64>) -> R<Vec<T>> {
        let addr: u64 = addr.into();
        let count: u64 = count.into();
        if count == 0 {
            return Ok(Vec::new());
        }
        let len = usize::try_from(count).ok().and_then(|c| c.checked_mul(size_of::<T>())).ok_or("an array's count is too large")?;
        Ok(self.bytes(addr, len)?.chunks_exact(size_of::<T>()).map(T::from_bytes).collect())
    }

    /// A string of `length` bytes at `data`, or a C string with no length
    /// given; None where there is none (the header's "no string").
    fn text(&self, data: impl Into<u64>, length: Option<impl Into<u64>>) -> R<Option<String>> {
        let (data, length): (u64, Option<u64>) = (data.into(), length.map(Into::into));
        if data == 0 {
            return if matches!(length, None | Some(0)) { Ok(None) } else { Err("a string with a length and no bytes".into()) };
        }
        let bytes = match length {
            // A C string: read a little at a time, since what follows its
            // end may not be memory.
            None => {
                let mut out = Vec::new();
                'read: loop {
                    for step in [256usize, 1] {
                        if let Some(chunk) = self.0.read(data + out.len() as u64, step) {
                            match chunk.iter().position(|&b| b == 0) {
                                Some(end) => {
                                    out.extend_from_slice(&chunk[..end]);
                                    break 'read;
                                }
                                None => out.extend_from_slice(&chunk),
                            }
                            if out.len() > 1 << 20 {
                                return Err("a string without an end".into());
                            }
                            continue 'read;
                        }
                    }
                    return Err(format!("the string at {data:#x} runs out of the caller's memory"));
                }
                out
            }
            Some(length) => self.bytes(data, usize::try_from(length).map_err(|_| "a string's length is too large")?)?,
        };
        Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
    }

    fn put(&self, addr: impl Into<u64>, bytes: &[u8]) -> R<()> {
        let addr: u64 = addr.into();
        if self.0.write(addr, bytes) { Ok(()) } else { Err(format!("{} bytes at {addr:#x} cannot be written", bytes.len())) }
    }
}

enum Object {
    Instance,
    Adapter,
    /// Its place in `Engine::devices`.
    Device(usize),
    Queue(usize),
    Buffer(wgpu::Buffer),
    Texture(wgpu::Texture),
    TextureView(wgpu::TextureView, wgpu::TextureFormat),
    /// Its source's hash: `Engine::shaders` has the module.
    ShaderModule(u64),
    RenderPipeline(wgpu::RenderPipeline),
    ComputePipeline(wgpu::ComputePipeline),
    /// With its bindings, if the program made it (a pipeline's own, got
    /// from the pipeline, has none here).
    BindGroupLayout(wgpu::BindGroupLayout, Option<Arc<Vec<recipe::Binding>>>),
    /// A pipeline layout is its description: a pipeline made with one
    /// has it in its recipe, and the layout itself is made with the
    /// pipeline.
    PipelineLayout(Arc<recipe::Layout>),
    BindGroup(wgpu::BindGroup),
    Sampler(wgpu::Sampler),
    /// None once ended.
    ComputePass(Option<wgpu::ComputePass<'static>>),
    /// None once finished.
    CommandEncoder(Option<wgpu::CommandEncoder>),
    /// None once ended.
    RenderPass(Option<wgpu::RenderPass<'static>>),
    /// The screen's surface (`Engine::surface`): there is one.
    Surface,
    /// None once submitted.
    CommandBuffer(Option<wgpu::CommandBuffer>),
    /// With its kind (`query_type`) and how many queries it holds.
    QuerySet(wgpu::QuerySet, u32, u32),
    /// A render bundle being made; None once finished.
    BundleEncoder(Option<Bundle>),
    RenderBundle(wgpu::RenderBundle),
}

/// A render bundle being made: what it is to be drawn into, and its
/// commands so far. Any CPU may call, and the host's encoder of a bundle
/// stays on the thread that made it: so the commands are kept, and the
/// host's bundle is made of them when the program finishes its own.
struct Bundle {
    label: Option<String>,
    color_formats: Vec<Option<wgpu::TextureFormat>>,
    depth_stencil: Option<wgpu::RenderBundleDepthStencil>,
    sample_count: u32,
    commands: Vec<BundleCommand>,
}

enum BundleCommand {
    Pipeline(wgpu::RenderPipeline),
    BindGroup(u32, Option<wgpu::BindGroup>, Vec<u32>),
    /// The slot, the buffer, and the bytes of it from and to.
    VertexBuffer(u32, wgpu::Buffer, u64, u64),
    IndexBuffer(wgpu::Buffer, wgpu::IndexFormat, u64, u64),
    Draw(std::ops::Range<u32>, std::ops::Range<u32>),
    DrawIndexed(std::ops::Range<u32>, i32, std::ops::Range<u32>),
    DrawIndirect(wgpu::Buffer, u64),
    DrawIndexedIndirect(wgpu::Buffer, u64),
}

impl Bundle {
    /// The host's bundle of these commands.
    fn finish(self, device: &wgpu::Device, label: Option<&str>) -> wgpu::RenderBundle {
        let mut encoder = device.create_render_bundle_encoder(&wgpu::RenderBundleEncoderDescriptor {
            label: self.label.as_deref(),
            color_formats: &self.color_formats,
            depth_stencil: self.depth_stencil,
            sample_count: self.sample_count,
            multiview: None,
        });
        for command in &self.commands {
            match command {
                BundleCommand::Pipeline(pipeline) => encoder.set_pipeline(pipeline),
                BundleCommand::BindGroup(index, group, offsets) => encoder.set_bind_group(*index, group.as_ref(), offsets),
                BundleCommand::VertexBuffer(slot, buffer, from, to) => encoder.set_vertex_buffer(*slot, buffer.slice(*from..*to)),
                BundleCommand::IndexBuffer(buffer, format, from, to) => encoder.set_index_buffer(buffer.slice(*from..*to), *format),
                BundleCommand::Draw(vertices, instances) => encoder.draw(vertices.clone(), instances.clone()),
                BundleCommand::DrawIndexed(indices, base, instances) => encoder.draw_indexed(indices.clone(), *base, instances.clone()),
                BundleCommand::DrawIndirect(buffer, offset) => encoder.draw_indirect(buffer, *offset),
                BundleCommand::DrawIndexedIndirect(buffer, offset) => encoder.draw_indexed_indirect(buffer, *offset),
            }
        }
        encoder.finish(&wgpu::RenderBundleDescriptor { label })
    }
}

impl Object {
    fn kind(&self) -> &'static str {
        match self {
            Object::Instance => "an instance",
            Object::Adapter => "an adapter",
            Object::Device(_) => "a device",
            Object::Queue(_) => "a queue",
            Object::Buffer(_) => "a buffer",
            Object::Texture(_) => "a texture",
            Object::TextureView(..) => "a texture view",
            Object::ShaderModule(..) => "a shader module",
            Object::RenderPipeline(_) => "a render pipeline",
            Object::CommandEncoder(_) => "a command encoder",
            Object::RenderPass(..) => "a render pass",
            Object::ComputePipeline(_) => "a compute pipeline",
            Object::BindGroupLayout(..) => "a bind group layout",
            Object::PipelineLayout(_) => "a pipeline layout",
            Object::BindGroup(_) => "a bind group",
            Object::Sampler(_) => "a sampler",
            Object::ComputePass(_) => "a compute pass",
            Object::Surface => "a surface",
            Object::CommandBuffer(_) => "a command buffer",
            Object::QuerySet(..) => "a query set",
            Object::BundleEncoder(_) => "a render bundle encoder",
            Object::RenderBundle(_) => "a render bundle",
        }
    }
}

/// A handle is 32 bits: its slot's number + 1 in the low 20, and the
/// slot's generation above. A cartridge keeps it in a pointer, whose high
/// half is then 0 (anything else there is no handle).
const HANDLE_INDEX_BITS: u32 = 20;
const HANDLE_INDEX: u64 = (1 << HANDLE_INDEX_BITS) - 1;
/// Generations are 1 to this, then 1 again.
const HANDLE_GENERATIONS: u32 = (1 << (32 - HANDLE_INDEX_BITS)) - 1;

struct Slot {
    object: Option<Object>,
    /// Goes up each time the slot is given out, so an old handle of it is
    /// known for one.
    generation: u32,
    refs: u32,
    /// What it is counted as holding of the GPU's memory (`Engine::hold`):
    /// given back when it is destroyed or released, once.
    bytes: u64,
}

/// The most messages kept for the console's log between two askings.
const LOGGED: usize = 64;
/// An error a device reported: its `WGPUErrorType` and message.
type Reported = (u32, String);

/// A device as a cartridge has it. They are all the host's one device
/// (`Engine::device`), made before the cartridge starts so that its shaders
/// and pipelines can be too; what each has of its own is its errors.
struct DeviceState {
    owner: usize,
    /// The handle the cartridge was first given for it (events name it).
    handle: u64,
    /// The error scopes, innermost last: each one's filter and the first
    /// error it caught.
    scopes: Vec<(u32, Option<Reported>)>,
}

struct Event {
    future: u64,
    kind: u32,
    status: u32,
    device: u64,
    error: u32,
    message: String,
}

impl Event {
    fn record(&self) -> Vec<u8> {
        let mut r = vec![0u8; spec::EVENT_BYTES as usize];
        let room = (spec::EVENT_BYTES - spec::EVENT_MESSAGE) as usize;
        // Cut at a character.
        let mut len = self.message.len().min(room);
        while !self.message.is_char_boundary(len) {
            len -= 1;
        }
        r[spec::EVENT_FUTURE as usize..][..8].copy_from_slice(&self.future.to_le_bytes());
        r[spec::EVENT_KIND as usize..][..4].copy_from_slice(&self.kind.to_le_bytes());
        r[spec::EVENT_STATUS as usize..][..4].copy_from_slice(&self.status.to_le_bytes());
        r[spec::EVENT_DEVICE as usize..][..8].copy_from_slice(&self.device.to_le_bytes());
        r[spec::EVENT_ERROR as usize..][..4].copy_from_slice(&self.error.to_le_bytes());
        r[spec::EVENT_LENGTH as usize..][..4].copy_from_slice(&(len as u32).to_le_bytes());
        r[spec::EVENT_MESSAGE as usize..][..len].copy_from_slice(&self.message.as_bytes()[..len]);
        r
    }
}


/// Backing memory also used by the CPU on unified-memory adapters.
/// The device still has its own limit. Reserve in aggregate to avoid
/// rounding every small allocation up to a whole WebAssembly page.
pub trait SharedBudget: Send + Sync {
    fn take(&self, pages: u64) -> bool;
    fn give(&self, pages: u64);
}
const PAGE: u64 = 65536;

pub struct Engine {
    adapter: wgpu::Adapter,
    /// The host's device and its queue.
    device: wgpu::Device,
    queue: wgpu::Queue,
    slots: Vec<Slot>,
    free: Vec<usize>,
    devices: Vec<DeviceState>,
    /// The cartridge's device the call being made is on: its errors are
    /// that device's.
    current: Option<usize>,
    /// Errors wgpu reported, not yet given to a scope or made events.
    reported: Arc<Mutex<Vec<Reported>>>,
    /// What has finished or gone wrong, for EVENTS.
    events: Arc<Mutex<VecDeque<Event>>>,
    /// Futures given and not yet events.
    waiting: Arc<AtomicUsize>,
    next_future: u64,
    refusals: Vec<String>,
    /// Errors no scope of the cartridge's caught, for the console's log.
    uncaptured: Vec<String>,
    /// The bytes of the GPU's memory the cartridge is counted as holding
    /// (`memory`), the most it may, and what of them its surface holds.
    held: u64,
    /// The memory allowed the console's own pictures beside a cartridge's budget.
    own: u64,
    shared_budget: Option<Box<dyn SharedBudget>>,
    budget: u64,
    surface_held: u64,
    /// The call being refused is refused for want of memory.
    out_of_memory: bool,
    surface: screen::Surface,
    /// Shader modules by the hash of their words (`source_hash`).
    shaders: HashMap<u64, shader::Shader>,
    /// Render pipelines by the hash of their recipes' bytes.
    pipelines: HashMap<u64, wgpu::RenderPipeline>,
    /// And compute pipelines.
    compute_pipelines: HashMap<u64, wgpu::ComputePipeline>,
    /// The recipes' bytes of every pipeline made, in the order made.
    seen: Vec<Vec<u8>>,
    /// Pipelines made while the cartridge ran.
    undeclared: u64,
    pipeline_cache: Option<wgpu::PipelineCache>,
    /// `report_passes`.
    passes: Option<passes::Report>,
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.give(self.held);
    }
}

/// The hash a shader module is known by (in a pipeline list): XXH64 of its
/// SPIR-V's words as bytes in little-endian order.
pub fn source_hash(data: &[u8]) -> u64 {
    const P1: u64 = 0x9E37_79B1_85EB_CA87;
    const P2: u64 = 0xC2B2_AE3D_27D4_EB4F;
    const P3: u64 = 0x1656_67B1_9E37_79F9;
    const P4: u64 = 0x85EB_CA77_C2B2_AE63;
    const P5: u64 = 0x27D4_EB2F_1656_67C5;
    let round = |acc: u64, v: u64| acc.wrapping_add(v.wrapping_mul(P2)).rotate_left(31).wrapping_mul(P1);
    let u64_at = |b: &[u8]| u64::from_le_bytes(b[..8].try_into().unwrap());
    let (stripes, mut rest) = data.as_chunks::<32>();
    let mut h = if stripes.is_empty() {
        P5
    } else {
        let mut v = [P1.wrapping_add(P2), P2, 0, 0u64.wrapping_sub(P1)];
        for s in stripes {
            for (i, v) in v.iter_mut().enumerate() {
                *v = round(*v, u64_at(&s[8 * i..]));
            }
        }
        let mut h = v[0].rotate_left(1).wrapping_add(v[1].rotate_left(7)).wrapping_add(v[2].rotate_left(12)).wrapping_add(v[3].rotate_left(18));
        for v in v {
            h = (h ^ round(0, v)).wrapping_mul(P1).wrapping_add(P4);
        }
        h
    };
    h = h.wrapping_add(data.len() as u64);
    while rest.len() >= 8 {
        h = (h ^ round(0, u64_at(rest))).rotate_left(27).wrapping_mul(P1).wrapping_add(P4);
        rest = &rest[8..];
    }
    if rest.len() >= 4 {
        let v = u32::from_le_bytes(rest[..4].try_into().unwrap()) as u64;
        h = (h ^ v.wrapping_mul(P1)).rotate_left(23).wrapping_mul(P2).wrapping_add(P3);
        rest = &rest[4..];
    }
    for b in rest {
        h = (h ^ (*b as u64).wrapping_mul(P5)).rotate_left(11).wrapping_mul(P1);
    }
    h ^= h >> 33;
    h = h.wrapping_mul(P2);
    h ^= h >> 29;
    h = h.wrapping_mul(P3);
    h ^ h >> 32
}

#[cfg(test)]
fn words_bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

impl Engine {
    /// The console's GPU on this host. An error if the host has nothing
    /// that will do.
    pub fn new() -> Result<Engine, String> {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::VULKAN;
        let instance = wgpu::Instance::new(desc);
        let adapter = vulkan::adapter(&instance)?;
        let features = adapter.features() & (wgpu::Features::PIPELINE_CACHE | wgpu::Features::IMMEDIATES | wgpu::Features::PASSTHROUGH_SHADERS | conv::FEATURES);
        let mut limits = console_limits().or_worse_values_from(&adapter.limits());
        if features.contains(wgpu::Features::IMMEDIATES) {
            limits.max_immediate_size = IMMEDIATE_BYTES;
        }
        let (device, queue) = vulkan::open(&adapter, &wgpu::DeviceDescriptor {
            label: Some("the console's GPU"),
            required_limits: limits,
            required_features: features,
            ..Default::default()
        })?;
        let reported: Arc<Mutex<Vec<Reported>>> = Arc::default();
        let sink = reported.clone();
        device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| {
            let ty = conv::error_type(&e);
            // All of what was wrong, not only its kind.
            let message = match e {
                wgpu::Error::Validation { description, .. } | wgpu::Error::Internal { description, .. } => description,
                other => other.to_string(),
            };
            sink.lock().unwrap().push((ty, message));
        }));
        Ok(Engine {
            adapter,
            device,
            queue,
            slots: Vec::new(),
            free: Vec::new(),
            devices: Vec::new(),
            current: None,
            reported,
            events: Arc::default(),
            waiting: Arc::default(),
            next_future: 1,
            refusals: Vec::new(),
            uncaptured: Vec::new(),
            held: 0,
            own: 256 << 20,
            shared_budget: None,
            budget: u64::MAX,
            surface_held: 0,
            out_of_memory: false,
            surface: screen::Surface::default(),
            shaders: HashMap::new(),
            pipelines: HashMap::new(),
            compute_pipelines: HashMap::new(),
            seen: Vec::new(),
            undeclared: 0,
            pipeline_cache: None,
            passes: None,
        })
    }

    /// Register a manifest module, retaining its exact words. A pipeline
    /// recipe identifies a shader by hash, so ambiguous hashes are refused.
    pub fn prepare_shader(&mut self, bytes: &[u8]) -> R<()> {
        if !bytes.len().is_multiple_of(4) {
            return Err("incomplete SPIR-V words".into());
        }
        let hash = source_hash(bytes);
        if let Some(existing) = self.shaders.get(&hash) {
            return existing.matches(bytes).then_some(()).ok_or("ambiguous shader identifier".into());
        }
        let words = bytes.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes).collect();
        self.shaders.insert(hash, shader::Shader::new(&self.device, words)?);
        Ok(())
    }

    pub fn prepare_shaders(&mut self, modules: &[Vec<u8>], mut done: impl FnMut(usize)) -> Vec<String> {
        modules.iter().enumerate().filter_map(|(i, bytes)| {
            done(i);
            self.prepare_shader(bytes).err().map(|e| format!("shader {i}: {e}"))
        }).collect()
    }

    /// Report, every `every` frames, what each render pass of the frame
    /// loads into the GPU's tile memory and stores from it (`passes.rs`).
    pub fn report_passes(&mut self, every: u64) {
        self.passes = Some(passes::Report::new(every));
    }

    /// The picture the cartridge last presented, if it has presented one
    /// since this was last asked: its width, its height, and its texels
    /// as RGBA8, row after row with nothing between them.
    pub fn take_frame(&mut self) -> Option<(u32, u32, Vec<u8>)> {
        self.surface.take(&self.device)
    }

    /// Have the surface's pictures be ones the console's process can open
    /// (see `share`), if that process is on the GPU of this `uuid`: then
    /// `take_pictures` and `take_shared` say what `take_frame` would copy.
    /// False if it is another GPU, and the pictures are copied.
    pub fn share_screen(&mut self, uuid: [u8; 16]) -> bool {
        self.surface.share = share::device_uuid(&self.device) == Some(uuid);
        self.surface.share
    }

    /// How to open the shared pictures: all of them, once each time the
    /// cartridge has configured its surface.
    pub fn take_pictures(&mut self) -> Vec<share::Picture> {
        self.surface.take_pictures()
    }

    /// Which shared picture to show now, if a new one is finished.
    pub fn take_shared(&mut self) -> Option<u32> {
        self.surface.take_shared(&self.device)
    }

    /// Calls refused since this was last asked: each names its function.
    pub fn refusals(&mut self) -> Vec<String> {
        std::mem::take(&mut self.refusals)
    }

    /// Errors since this was last asked that no error scope caught (calls
    /// refused among them): the first 64. They belong in the console's log.
    pub fn uncaptured(&mut self) -> Vec<String> {
        std::mem::take(&mut self.uncaptured)
    }

    /// The host's GPU and its driver, by name.
    pub fn driver(&self) -> String {
        let i = self.adapter.get_info();
        format!("{} ({} {})", i.name, i.driver, i.driver_info)
    }

    /// One function of the header, or of the console's own: what it
    /// returns (0 for those that return nothing, and for one refused).
    pub fn call(&mut self, memory: &dyn Memory, function: u32, args: &[u64]) -> u64 {
        let g = Guest(memory);
        self.checked(function, |e| calls::Calls::dispatch(e, &g, function, args))
    }

    /// Native staging bytes from the video decoder. Only the destination
    /// descriptor comes from guest memory. Use the ordinary queue error scopes.
    pub fn upload_video(&mut self, memory: &dyn Memory, queue: u64, destination: u64,
                        rgba: bool, width: u32, height: u32, bytes: &[u8]) -> bool {
        self.checked(call::QUEUE_WRITE_TEXTURE, |e| {
            if !matches!(e.object(queue)?, Object::Queue(_)) {
                return Err("a video upload needs a queue".into());
            }
            e.device(queue)?;
            let to: abi::abi32::TexelCopyTextureInfo = Guest(memory).get(destination)?;
            let t = e.texture(to.texture)?;
            let format = t.format().remove_srgb_suffix();
            let expected = if rgba { wgpu::TextureFormat::Rgba8Unorm } else { wgpu::TextureFormat::R8Unorm };
            let row = width.checked_mul(if rgba { 4 } else { 1 }).ok_or("video row too wide")?;
            let mip = to.mip_level;
            if format != expected || t.dimension() != wgpu::TextureDimension::D2 || t.sample_count() != 1
                || !t.usage().contains(wgpu::TextureUsages::COPY_DST) || mip >= t.mip_level_count()
                || width == 0 || height == 0 || row as u64 * height as u64 != bytes.len() as u64
                || to.origin.x as u64 + width as u64 > (t.width() >> mip).max(1) as u64
                || to.origin.y as u64 + height as u64 > (t.height() >> mip).max(1) as u64
                || to.origin.z >= t.depth_or_array_layers() || conv::aspect(to.aspect)? != wgpu::TextureAspect::All {
                return Err(format!("invalid video destination for {width}x{height} {expected:?}"));
            }
            e.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &t, mip_level: mip, aspect: wgpu::TextureAspect::All,
                    origin: wgpu::Origin3d { x: to.origin.x, y: to.origin.y, z: to.origin.z },
                }, bytes,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(height) },
                wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            );
            Ok(1)
        }) == 1
    }

    fn checked(&mut self, function: u32, f: impl FnOnce(&mut Self) -> R<u64>) -> u64 {
        let value = match catch_unwind(AssertUnwindSafe(|| f(self))) {
            Ok(Ok(v)) => v,
            Ok(Err(why)) => {
                self.refuse(function, why);
                0
            }
            Err(panic) => {
                let why = panic.downcast_ref::<String>().cloned().or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()));
                self.refuse(function, why.unwrap_or_else(|| "the host's GPU library gave up".into()));
                0
            }
        };
        self.sort_errors();
        value
    }

    fn refuse(&mut self, function: u32, why: String) {
        let name = match function {
            f if (f as usize) < abi::CALLS.len() => abi::CALLS[f as usize].to_string(),
            spec::REQUEST_ADAPTER => "wgpuInstanceRequestAdapter".into(),
            spec::REQUEST_DEVICE => "wgpuAdapterRequestDevice".into(),
            spec::MAP_ASYNC => "wgpuBufferMapAsync".into(),
            spec::WORK_DONE => "wgpuQueueOnSubmittedWorkDone".into(),
            spec::POP_ERROR_SCOPE => "wgpuDevicePopErrorScope".into(),
            spec::EVENTS => "wgpuInstanceProcessEvents".into(),
            spec::MAPPED_READ => "wgpuBufferGetMappedRange".into(),
            spec::MAPPED_WRITE => "wgpuBufferUnmap".into(),
            f => format!("function {f:#x}"),
        };
        let message = format!("{name}: {why}");
        // A program with a device hears of it as that device's error too.
        let kind = match std::mem::take(&mut self.out_of_memory) {
            true => enums::error_type::OUT_OF_MEMORY,
            false => enums::error_type::VALIDATION,
        };
        self.reported.lock().unwrap().push((kind, message.clone()));
        if self.refusals.len() < LOGGED {
            self.refusals.push(message);
        }
    }

    /// Give each error the devices reported to the scope that catches it,
    /// or make it an event.
    fn sort_errors(&mut self) {
        let reported = std::mem::take(&mut *self.reported.lock().unwrap());
        // The device the call was on, or the newest: with none there is
        // nobody to tell.
        let Some(d) = self.current.take().or(self.devices.len().checked_sub(1)).map(|d| &mut self.devices[d]) else {
            let room = LOGGED.saturating_sub(self.uncaptured.len());
            self.uncaptured.extend(reported.into_iter().take(room).map(|(_, message)| message));
            return;
        };
        for (ty, message) in reported {
            match d.scopes.iter_mut().rev().find(|(filter, _)| conv::catches(*filter, ty)) {
                Some((_, caught)) => {
                    caught.get_or_insert((ty, message));
                }
                None => {
                    if self.uncaptured.len() < LOGGED {
                        self.uncaptured.push(message.clone());
                    }
                    self.events.lock().unwrap().push_back(Event {
                        future: 0,
                        kind: spec::EVENT_ERROR_UNCAPTURED,
                        status: 0,
                        device: d.handle,
                        error: ty,
                        message,
                    })
                }
            }
        }
    }

    // ---- Handles ----

    fn insert(&mut self, object: Object) -> u64 {
        let index = self.free.pop().unwrap_or_else(|| {
            // (A call that panics is one refused: `call`.)
            assert!((self.slots.len() as u64) < HANDLE_INDEX, "the console has no more than {HANDLE_INDEX} objects at once");
            self.slots.push(Slot { object: None, generation: 0, refs: 0, bytes: 0 });
            self.slots.len() - 1
        });
        let slot = &mut self.slots[index];
        slot.generation = if slot.generation >= HANDLE_GENERATIONS { 1 } else { slot.generation + 1 };
        slot.object = Some(object);
        slot.refs = 1;
        (slot.generation as u64) << HANDLE_INDEX_BITS | (index as u64 + 1)
    }

    /// `insert`, of an object counted as holding `bytes` (`hold`).
    fn insert_held(&mut self, object: Object, bytes: u64) -> u64 {
        let handle = self.insert(object);
        self.slots[(handle & HANDLE_INDEX) as usize - 1].bytes = bytes;
        handle
    }

    /// What the object of a handle holds is given back (it is destroyed).
    fn let_go(&mut self, handle: u64) -> R<()> {
        let bytes = std::mem::take(&mut self.slot(handle)?.bytes);
        self.give(bytes);
        Ok(())
    }


    // ---- The GPU's memory ----

    /// Which compressed formats the host's GPU reads: 1 for BC, 2 for ETC2,
    /// 4 for ASTC, added.
    pub fn compression(&self) -> u32 {
        let has = |f, bit| if self.device.features().contains(f) { bit } else { 0 };
        has(wgpu::Features::TEXTURE_COMPRESSION_BC, 1) | has(wgpu::Features::TEXTURE_COMPRESSION_ETC2, 2) | has(wgpu::Features::TEXTURE_COMPRESSION_ASTC, 4)
    }

    /// The size of the host GPU's own memory in bytes, as its driver says
    /// it (Vulkan's device-local heaps; all the heaps, on a GPU that shares
    /// the system's memory and names none so). None if it does not say.
    pub fn vram_total(&self) -> Option<u64> {
        memory::total(&self.device)
    }

    /// The most bytes of the GPU's memory the cartridge may hold: a buffer
    /// or texture past it is not made, and is WebGPU's out-of-memory
    /// error. Without one there is no limit but the driver's.
    pub fn set_vram_budget(&mut self, bytes: u64) {
        self.budget = bytes;
    }

    /// The bytes the cartridge is counted as holding now: its buffers'
    /// sizes and its textures' every level, layer and sample (an estimate:
    /// what the driver adds for itself is not in it).
    pub fn vram_held(&self) -> u64 {
        self.held
    }

    /// Set once before the first allocation.
    pub fn share_budget(&mut self, budget: impl SharedBudget + 'static) {
        assert_eq!(self.held, 0);
        if !matches!(self.adapter.get_info().device_type, wgpu::DeviceType::DiscreteGpu | wgpu::DeviceType::VirtualGpu) {
            self.shared_budget = Some(Box::new(budget));
        }
    }

    fn give(&mut self, bytes: u64) {
        let before = self.held;
        self.held -= bytes;
        if let Some(budget) = &self.shared_budget {
            budget.give(before.div_ceil(PAGE) - self.held.div_ceil(PAGE));
        }
    }

    /// The memory the host's library has behind buffers and textures now,
    /// less what the console's own may take: what a cartridge holds in
    /// fact, however it is counted.
    fn in_use(&self) -> u64 {
        let counters = self.device.get_internal_counters().hal;
        ((counters.buffer_memory.read() + counters.texture_memory.read()).max(0) as u64).saturating_sub(self.own)
    }

    /// Counts `bytes` more as the cartridge's, or refuses.
    fn hold(&mut self, bytes: u64) -> R<()> {
        // A released texture is given back, and its memory stays for as
        // long as a view, a bind group or a command of the cartridge's
        // has it: so what is really there is counted too, where it is more.
        let mut held = self.held;
        if self.budget != u64::MAX {
            if bytes > self.budget.saturating_sub(held.max(self.in_use())) {
                // (What was let go of is freed when the device is next asked.)
                let _ = self.device.poll(wgpu::PollType::Poll);
            }
            held = held.max(self.in_use());
        }
        if bytes > self.budget.saturating_sub(held) {
            self.out_of_memory = true;
            return Err(format!(
                "out of GPU memory: {} MB more would pass the {} MB a cartridge has here ({} MB held)",
                bytes.div_ceil(1 << 20),
                self.budget >> 20,
                held >> 20
            ));
        }
        if let Some(budget) = &self.shared_budget
            && !budget.take((self.held + bytes).div_ceil(PAGE) - self.held.div_ceil(PAGE)) {
            self.out_of_memory = true;
            return Err("out of shared CPU/GPU memory".into());
        }
        self.held += bytes;
        Ok(())
    }

    /// What to count of an object just made, given that `bytes` were held
    /// for it and the device had reported `before` errors: nothing if the
    /// making was an error (there is then no memory behind it).
    fn made(&mut self, bytes: u64, before: usize) -> u64 {
        if self.reported.lock().unwrap().len() > before {
            self.give(bytes);
            return 0;
        }
        bytes
    }

    fn reported_so_far(&self) -> usize {
        self.reported.lock().unwrap().len()
    }

    fn slot(&mut self, handle: u64) -> R<&mut Slot> {
        let index = if handle > u32::MAX as u64 { 0 } else { (handle & HANDLE_INDEX) as usize };
        match index.checked_sub(1).and_then(|i| self.slots.get_mut(i)) {
            Some(slot) if slot.object.is_some() && slot.generation as u64 == handle >> HANDLE_INDEX_BITS => Ok(slot),
            _ if handle == 0 => Err("a null handle".into()),
            _ => Err(format!("{handle:#x} is not a handle the console gave (or it was released)")),
        }
    }

    fn object(&mut self, handle: impl Into<u64>) -> R<&mut Object> {
        let handle: u64 = handle.into();
        Ok(self.slot(handle)?.object.as_mut().unwrap())
    }

    /// Returns 1 when that was the last reference and the object is gone.
    fn release(&mut self, handle: u64) -> R<u64> {
        let slot = self.slot(handle)?;
        slot.refs -= 1;
        if slot.refs > 0 {
            return Ok(0);
        }
        // A device's state stays: what was made with it may outlive the
        // handle.
        slot.object = None;
        let bytes = std::mem::take(&mut slot.bytes);
        self.give(bytes);
        self.free.push((handle & HANDLE_INDEX) as usize - 1);
        Ok(1)
    }

    fn device(&mut self, handle: impl Into<u64>) -> R<usize> {
        let handle: u64 = handle.into();
        match self.object(handle)? {
            Object::Device(d) | Object::Queue(d) => {
                let d = *d;
                self.current = Some(d);
                Ok(d)
            }
            other => Err(format!("{} where a device is needed", other.kind())),
        }
    }


    fn future(&mut self, owner: usize) -> u64 {
        // (The top bit is the cartridge's library's.)
        self.next_future += 1;
        ((owner as u64) << 56) | ((self.next_future - 1) & ((1u64 << 56) - 1))
    }

    fn surface(&mut self, handle: impl Into<u64>) -> R<()> {
        let handle: u64 = handle.into();
        match self.object(handle)? {
            Object::Surface => Ok(()),
            other => Err(format!("{} where a surface is needed", other.kind())),
        }
    }

    fn buffer(&mut self, handle: impl Into<u64>) -> R<wgpu::Buffer> {
        let handle: u64 = handle.into();
        match self.object(handle)? {
            Object::Buffer(b) => Ok(b.clone()),
            other => Err(format!("{} where a buffer is needed", other.kind())),
        }
    }

    fn texture(&mut self, handle: impl Into<u64>) -> R<wgpu::Texture> {
        let handle: u64 = handle.into();
        match self.object(handle)? {
            Object::Texture(t) => Ok(t.clone()),
            other => Err(format!("{} where a texture is needed", other.kind())),
        }
    }

    fn view(&mut self, handle: impl Into<u64>) -> R<wgpu::TextureView> {
        let handle: u64 = handle.into();
        Ok(self.view_with_format(handle)?.0)
    }

    fn view_with_format(&mut self, handle: impl Into<u64>) -> R<(wgpu::TextureView, wgpu::TextureFormat)> {
        let handle: u64 = handle.into();
        match self.object(handle)? {
            Object::TextureView(v, format) => Ok((v.clone(), *format)),
            other => Err(format!("{} where a texture view is needed", other.kind())),
        }
    }

    /// A shader module's source's hash (`Engine::shaders` has the module).
    fn module_hash(&mut self, handle: impl Into<u64>) -> R<u64> {
        let handle: u64 = handle.into();
        match self.object(handle)? {
            Object::ShaderModule(hash) => Ok(*hash),
            other => Err(format!("{} where a shader module is needed", other.kind())),
        }
    }

    fn encoder(&mut self, handle: u64) -> R<&mut wgpu::CommandEncoder> {
        match self.object(handle)? {
            Object::CommandEncoder(e) => e.as_mut().ok_or("the command encoder is finished".into()),
            other => Err(format!("{} where a command encoder is needed", other.kind())),
        }
    }

    fn query_set(&mut self, handle: impl Into<u64>) -> R<wgpu::QuerySet> {
        let handle: u64 = handle.into();
        match self.object(handle)? {
            Object::QuerySet(q, ..) => Ok(q.clone()),
            other => Err(format!("{} where a query set is needed", other.kind())),
        }
    }

    fn bundle(&mut self, handle: u64) -> R<&mut Bundle> {
        match self.object(handle)? {
            Object::BundleEncoder(b) => b.as_mut().ok_or("the render bundle encoder is finished".into()),
            other => Err(format!("{} where a render bundle encoder is needed", other.kind())),
        }
    }

    /// Whether the console's GPU has what WebGPU calls feature `name`
    /// (`WGPUFeatureName`) on this host.
    fn has_feature(&self, name: u32) -> bool {
        conv::feature(name).is_some_and(|f| self.device.features().contains(f))
    }

    fn compute_pass(&mut self, handle: u64) -> R<&mut wgpu::ComputePass<'static>> {
        match self.object(handle)? {
            Object::ComputePass(p) => p.as_mut().ok_or("the compute pass has ended".into()),
            other => Err(format!("{} where a compute pass is needed", other.kind())),
        }
    }

    /// The layout of a pipeline: its own, or the one its stages imply.
    fn layout_or_implied<'a>(&self, layout: &'a Option<recipe::Layout>, stages: &[(&shader::Shader, shader::Stage, Option<&str>)]) -> R<std::borrow::Cow<'a, recipe::Layout>> {
        Ok(match layout {
            Some(l) => std::borrow::Cow::Borrowed(l),
            None => std::borrow::Cow::Owned(shader::implied(stages, self.device.limits().max_bind_groups)?),
        })
    }

    fn module(&self, hash: u64) -> R<&shader::Shader> {
        self.shaders.get(&hash).ok_or("a pipeline of a shader module the cartridge does not have".into())
    }

    /// The compute pipeline the caller describes: one made before the
    /// cartridge started if its list had it, or made now and counted.
    fn compute_pipeline(&mut self, recipe: recipe::Compute, label: Option<String>) -> R<wgpu::ComputePipeline> {
        let bytes = recipe.to_bytes();
        let hash = source_hash(&bytes);
        if let Some(p) = self.compute_pipelines.get(&hash) {
            return Ok(p.clone());
        }
        let pipeline = shader::validated(&self.device, || self.make_compute_pipeline(&recipe, label.as_deref()))?;
        self.compute_pipelines.insert(hash, pipeline.clone());
        self.seen.push(bytes);
        self.undeclared += 1;
        Ok(pipeline)
    }

    fn make_compute_pipeline(&self, r: &recipe::Compute, label: Option<&str>) -> R<wgpu::ComputePipeline> {
        let module = self.module(r.module)?;
        let described = self.layout_or_implied(&r.layout, &[(module, shader::Stage::Compute, r.entry.as_deref())])?;
        let stage = module.stage(&self.device, &described, shader::Stage::Compute, r.entry.as_deref(), None)?;
        let layout = self.pipeline_layout(&described)?;
        Ok(self.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label,
            layout: Some(&layout),
            module: &stage.module,
            entry_point: Some(&stage.entry),
            compilation_options: Default::default(),
            cache: self.pipeline_cache.as_ref(),
        }))
    }

    /// The description of the pipeline layout a pipeline was given; none
    /// for no handle (the layout its shaders imply).
    fn layout_of(&mut self, handle: impl Into<u64>) -> R<Option<recipe::Layout>> {
        let handle: u64 = handle.into();
        match handle {
            0 => Ok(None),
            handle => match self.object(handle)? {
                Object::PipelineLayout(l) => Ok(Some((**l).clone())),
                other => Err(format!("{} where a pipeline layout is needed", other.kind())),
            },
        }
    }

    fn bind_group_layout(&self, bindings: &[recipe::Binding], label: Option<&str>) -> R<wgpu::BindGroupLayout> {
        let entries = bindings.iter().map(conv::layout_entry).collect::<R<Vec<_>>>()?;
        for e in &entries {
            if let wgpu::BindingType::StorageTexture { format, access, .. } = e.ty {
                conv::check_storage(format, access, self.device.features())?;
            }
        }
        Ok(self.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label, entries: &entries }))
    }

    /// The pipeline layout a description is of. Its groups' layouts are
    /// made again here: two layouts of the same bindings are one to the
    /// GPU, so a bind group made with the program's fits the pipeline.
    fn pipeline_layout(&self, l: &recipe::Layout) -> R<wgpu::PipelineLayout> {
        let groups = l.groups.iter().map(|g| g.as_ref().map(|b| self.bind_group_layout(b, None)).transpose()).collect::<R<Vec<_>>>()?;
        let groups: Vec<Option<&wgpu::BindGroupLayout>> = groups.iter().map(Option::as_ref).collect();
        Ok(self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor { label: None, bind_group_layouts: &groups, immediate_size: l.immediate_size }))
    }

    /// A draw in the pass, for `--pass-report`.
    fn counted_draw(&mut self, handle: u64) {
        if let Some(r) = self.passes.as_mut() {
            r.draw(handle);
        }
    }

    fn pass(&mut self, handle: u64) -> R<&mut wgpu::RenderPass<'static>> {
        match self.object(handle)? {
            Object::RenderPass(p) => p.as_mut().ok_or("the render pass has ended".into()),
            other => Err(format!("{} where a render pass is needed", other.kind())),
        }
    }

    fn owned_event(&self, e: &Event, owner: usize) -> bool {
        if e.future != 0 {
            (e.future >> 56) as usize == owner
        } else {
            self.devices.iter().any(|d| d.handle == e.device && d.owner == owner)
        }
    }

    /// EVENTS: up to `room` event records stored at `at`.
    fn events(&mut self, g: &Guest, at: u64, room: u64, wait: bool) -> R<u64> {
        let _ = self.device.poll(wgpu::PollType::Poll);
        if wait && !self.events.lock().unwrap().iter().any(|e| self.owned_event(e, g.0.owner())) && self.waiting.load(Ordering::SeqCst) > 0 {
            let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        }
        // What the polls found wrong becomes events too.
        self.sort_errors();
        let mut given = 0;
        while given < room {
            let mut events = self.events.lock().unwrap();
            let Some(index) = events.iter().position(|e| self.owned_event(e, g.0.owner())) else { break };
            let event = events.remove(index).unwrap();
            if let Err(e) = g.put(at + given * spec::EVENT_BYTES as u64, &event.record()) {
                events.insert(index, event);
                return Err(e);
            }
            given += 1;
        }
        Ok(given)
    }

    fn check_attachment(&self, format: wgpu::TextureFormat, samples: u32) -> R<wgpu::TextureFormatFeatures> {
        conv::check_texture(format, wgpu::TextureUsages::RENDER_ATTACHMENT, samples, self.device.features())
    }

    /// The pipeline a recipe describes, made now. Its modules are ones
    /// this engine has made.
    fn make_render_pipeline(&self, r: &Recipe, label: Option<&str>) -> R<wgpu::RenderPipeline> {
        let locations: Vec<u32> = r.buffers.iter().flat_map(|b| b.attributes.iter().map(|a| a.2)).collect();
        let (vertex_module, fragment_module) = (self.module(r.vertex)?, r.fragment.as_ref().map(|f| self.module(f.module)).transpose()?);
        let mut stages = vec![(vertex_module, shader::Stage::Vertex, r.vertex_entry.as_deref())];
        if let (Some(module), Some(f)) = (fragment_module, &r.fragment) {
            stages.push((module, shader::Stage::Fragment, f.entry.as_deref()));
        }
        let described = self.layout_or_implied(&r.layout, &stages)?;
        let vertex = vertex_module.stage(&self.device, &described, shader::Stage::Vertex, r.vertex_entry.as_deref(), Some(&locations))?;
        // Each buffer's attributes, then the layouts that borrow them.
        let mut attributes = Vec::new();
        for b in &r.buffers {
            let list = b
                .attributes
                .iter()
                .map(|&(format, offset, shader_location)| Ok(wgpu::VertexAttribute { format: conv::vertex_format(format)?, offset, shader_location }))
                .collect::<R<Vec<_>>>()?;
            attributes.push(list);
        }
        let mut buffers = Vec::new();
        for (b, attributes) in r.buffers.iter().zip(&attributes) {
            // No step mode and no attributes: a slot left out.
            buffers.push(if b.step_mode == 0 && attributes.is_empty() {
                None
            } else {
                Some(wgpu::VertexBufferLayout { array_stride: b.stride, step_mode: conv::step_mode(b.step_mode)?, attributes })
            });
        }

        let face = |f: [u32; 4]| conv::stencil_face(&abi::StencilFaceState { compare: f[0], fail_op: f[1], depth_fail_op: f[2], pass_op: f[3] });
        let depth_stencil = match &r.depth_stencil {
            None => None,
            Some(s) => Some(wgpu::DepthStencilState {
                format: conv::format(s.format)?,
                depth_write_enabled: match s.depth_write {
                    enums::optional_bool::FALSE => Some(false),
                    enums::optional_bool::TRUE => Some(true),
                    _ => None,
                },
                depth_compare: conv::compare(s.depth_compare)?,
                stencil: wgpu::StencilState { front: face(s.faces[0])?, back: face(s.faces[1])?, read_mask: s.read_mask, write_mask: s.write_mask },
                bias: wgpu::DepthBiasState { constant: s.bias, slope_scale: s.slope_scale, clamp: s.clamp },
            }),
        };

        let [samples, mask, alpha_to_coverage] = r.multisample;
        if let Some(ds) = &depth_stencil {
            self.check_attachment(ds.format, samples)?;
        }
        let fragment = match (fragment_module, &r.fragment) {
            (Some(module), Some(f)) => Some(module.stage(&self.device, &described, shader::Stage::Fragment, f.entry.as_deref(), None)?),
            _ => None,
        };
        let mut targets = Vec::new();
        for t in r.fragment.iter().flat_map(|f| &f.targets) {
            let part = |c: [u32; 3]| conv::blend_component(&abi::BlendComponent { operation: c[0], src_factor: c[1], dst_factor: c[2] });
            targets.push(match conv::format_or_none(t.format)? {
                None => None,
                Some(format) => {
                    let caps = self.check_attachment(format, samples)?;
                    if t.blend.is_some() && !caps.flags.contains(wgpu::TextureFormatFeatureFlags::BLENDABLE) {
                        return Err(format!("{format:?} is not blendable on the console"));
                    }
                    let blend = match t.blend {
                        None => None,
                        Some(b) => Some(wgpu::BlendState { color: part(b[0])?, alpha: part(b[1])? }),
                    };
                    Some(wgpu::ColorTargetState { format, blend, write_mask: conv::color_writes(t.write_mask)? })
                }
            });
        }

        let [topology, strip, front_face, cull_mode, unclipped_depth] = r.primitive;
        let layout = self.pipeline_layout(&described)?;
        Ok(self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label,
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &vertex.module,
                entry_point: Some(&vertex.entry),
                compilation_options: Default::default(),
                buffers: &buffers,
            },
            primitive: wgpu::PrimitiveState {
                topology: conv::topology(topology)?,
                strip_index_format: if strip == 0 { None } else { Some(conv::index_format(strip)?) },
                front_face: conv::front_face(front_face)?,
                cull_mode: conv::cull_mode(cull_mode)?,
                unclipped_depth: unclipped_depth != 0,
                ..Default::default()
            },
            depth_stencil,
            multisample: wgpu::MultisampleState {
                count: samples,
                mask: mask as u64,
                alpha_to_coverage_enabled: alpha_to_coverage != 0,
            },
            fragment: fragment.as_ref().map(|stage| wgpu::FragmentState {
                module: &stage.module,
                entry_point: Some(&stage.entry),
                compilation_options: Default::default(),
                targets: &targets,
            }),
            multiview_mask: None,
            cache: self.pipeline_cache.as_ref(),
        }))
    }

    /// The pipeline the caller describes: one made before the cartridge
    /// started if its list had it, or made now and counted.
    fn render_pipeline(&mut self, recipe: Recipe, label: Option<String>) -> R<wgpu::RenderPipeline> {
        let bytes = recipe.to_bytes();
        let hash = source_hash(&bytes);
        if let Some(p) = self.pipelines.get(&hash) {
            return Ok(p.clone());
        }
        let pipeline = shader::validated(&self.device, || self.make_render_pipeline(&recipe, label.as_deref()))?;
        self.pipelines.insert(hash, pipeline.clone());
        self.seen.push(bytes);
        self.undeclared += 1;
        Ok(pipeline)
    }

    /// Before the cartridge starts: the pipelines of a list (a cartridge's,
    /// or one an earlier run of it left: `pipeline_list`) made, after
    /// `prepare_shaders`. How many were made; one whose shader modules the
    /// cartridge does not have, or that the host's library will not take,
    /// is left out.
    pub fn prepare_pipelines(&mut self, list: &[u8], mut done: impl FnMut(usize, usize)) -> usize {
        let mut made = 0;
        let list = recipe::list_from_bytes(list);
        let count = list.len();
        for (i, bytes) in list.into_iter().enumerate() {
            done(i, count);
            let hash = source_hash(&bytes);
            if self.pipelines.contains_key(&hash) || self.compute_pipelines.contains_key(&hash) {
                continue;
            }
            if recipe::is_compute(&bytes) {
                let Ok(p) = shader::validated(&self.device, || self.make_compute_pipeline(&recipe::Compute::from_bytes(&bytes)?, None)) else { continue };
                self.compute_pipelines.insert(hash, p);
            } else {
                let Ok(p) = shader::validated(&self.device, || self.make_render_pipeline(&Recipe::from_bytes(&bytes)?, None)) else { continue };
                self.pipelines.insert(hash, p);
            }
            self.seen.push(bytes);
            made += 1;
        }
        made
    }

    /// Every pipeline made so far, before the cartridge started and since,
    /// as a list `prepare_pipelines` takes: what a cartridge is built with
    /// so that none is made while it runs.
    pub fn pipeline_list(&self) -> Vec<u8> {
        recipe::list_to_bytes(self.seen.iter())
    }

    /// Pipelines made while the cartridge ran, so far: ones its list did
    /// not have, each a pause the list would have spared it.
    pub fn undeclared_pipelines(&self) -> u64 {
        self.undeclared
    }

    /// Give the host's driver what it kept of the pipelines it made in
    /// earlier runs (`pipeline_cache_data`), before any is made. Nothing
    /// happens on a host whose driver keeps none.
    pub fn set_pipeline_cache(&mut self, data: Option<&[u8]>) {
        if !self.device.features().contains(wgpu::Features::PIPELINE_CACHE) {
            return;
        }
        // SAFETY: the data is what this driver gave, or wgpu finds it is
        // not (it checks a header of its own) and starts from nothing
        // (`fallback`).
        self.pipeline_cache =
            Some(unsafe { self.device.create_pipeline_cache(&wgpu::PipelineCacheDescriptor { label: Some("the console's pipelines"), data, fallback: true }) });
    }

    /// What the host's driver has to keep for the next run.
    pub fn pipeline_cache_data(&self) -> Option<Vec<u8>> {
        self.pipeline_cache.as_ref()?.get_data()
    }
}

/// Where a buffer's range ends: `size` bytes from `offset`, or the rest
/// (`WGPU_WHOLE_SIZE`), inside the buffer.
fn whole(buffer: &wgpu::Buffer, offset: u64, size: u64) -> R<u64> {
    let end = if size == u64::MAX { Some(buffer.size()) } else { offset.checked_add(size) };
    end.filter(|&end| offset <= end && end <= buffer.size()).ok_or("the range is not inside the buffer".into())
}

/// How many bytes of immediates a pipeline has (what Vulkan promises of
/// push constants).
const IMMEDIATE_BYTES: u32 = 128;

/// What a device may do: the same on every console, what both the smallest
/// console's GPU (the Pi 5's V3D 7.1) and a desktop's may, measured: of
/// each limit the lesser, of each alignment the greater. So a program that
/// works on one console works on any. The Pi's has less than WebGPU's
/// defaults of two: textures of 7680 texels a side (not 8192), and 15
/// values passed between shader stages (not 16). Where the host's GPU has
/// less still, the limit is the host's.
fn console_limits() -> wgpu::Limits {
    wgpu::Limits {
        max_texture_dimension_1d: 7680,
        max_texture_dimension_2d: 7680,
        max_texture_dimension_3d: 7680,
        max_texture_array_layers: 2048,
        max_bind_groups: 8,
        max_bind_groups_plus_vertex_buffers: 24,
        max_bindings_per_bind_group: 67_108_863,
        max_dynamic_uniform_buffers_per_pipeline_layout: 8,
        max_dynamic_storage_buffers_per_pipeline_layout: 4,
        max_sampled_textures_per_shader_stage: 16,
        max_samplers_per_shader_stage: 24,
        max_storage_buffers_per_shader_stage: 8,
        max_storage_buffers_in_vertex_stage: 8,
        max_storage_buffers_in_fragment_stage: 8,
        max_storage_textures_per_shader_stage: 4,
        max_storage_textures_in_vertex_stage: 4,
        max_storage_textures_in_fragment_stage: 4,
        max_uniform_buffers_per_shader_stage: 16,
        max_uniform_buffer_binding_size: 64 << 10,
        max_storage_buffer_binding_size: 1 << 30,
        max_vertex_buffers: 16,
        max_buffer_size: 1 << 30,
        max_vertex_attributes: 16,
        max_vertex_buffer_array_stride: 2048,
        max_inter_stage_shader_variables: 15,
        min_uniform_buffer_offset_alignment: 64,
        min_storage_buffer_offset_alignment: 32,
        max_color_attachments: 8,
        max_color_attachment_bytes_per_sample: 128,
        max_compute_workgroup_storage_size: 32768,
        max_compute_invocations_per_workgroup: 256,
        max_compute_workgroup_size_x: 256,
        max_compute_workgroup_size_y: 256,
        max_compute_workgroup_size_z: 64,
        max_compute_workgroups_per_dimension: 65535,
        // (wgpu's own limits, of what no console has a feature for, as wgpu leaves them.)
        ..wgpu::Limits::defaults()
    }
}
