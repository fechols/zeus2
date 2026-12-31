//! Native triangle rendering and optional low-resolution phosphor history.
//! No second device, surface, queue submission, or readback.
//!
//! The shaders are the console's own, compiled to SPIR-V before the build
//! (`shaders/build.sh`) and given to the driver as they are: wgpu reads
//! nothing from them, so every layout here is written out.
use super::*;
use std::borrow::Cow;
use wgpu::{Device, PipelineCache, RenderPipeline, Texture, TextureView};

fn srgb(f: F) -> bool {
    matches!(f, F::Rgba8UnormSrgb | F::Bgra8UnormSrgb)
}

pub(crate) fn supported(f: F) -> bool {
    matches!(f, F::Rgba8Unorm | F::Bgra8Unorm | F::Rgba8UnormSrgb | F::Bgra8UnormSrgb)
}

pub(super) struct Geometry {
    buffer: wgpu::Buffer,
    stops: wgpu::BindGroup,
    vertices: u64,
    indices: u64,
    pub(super) count: u32,
}
impl Geometry {
    pub(super) fn size(m: &Mesh) -> u64 {
        ((m.stops.len() * 8).max(8) + m.vertices.len() * size_of::<Vertex>() + m.indices.len() * 4) as u64
    }
    pub(super) fn new(d: &Device, m: &Mesh, p: &Pipelines) -> R<Self> {
        let vertices = (m.stops.len() * 8).max(8);
        let indices = vertices + m.vertices.len() * size_of::<Vertex>();
        let buffer = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("SVG geometry"),
            size: Self::size(m),
            usage: B::VERTEX | B::INDEX | B::STORAGE,
            mapped_at_creation: true,
        });
        {
            let mut bytes = buffer.slice(..).get_mapped_range_mut().map_err(|e| format!("SVG buffer mapping: {e}"))?;
            if !m.stops.is_empty() {
                bytes.slice(..m.stops.len() * 8).copy_from_slice(bytemuck::cast_slice(&m.stops));
            }
            if !m.indices.is_empty() {
                bytes.slice(vertices..indices).copy_from_slice(bytemuck::cast_slice(&m.vertices));
                bytes.slice(indices..).copy_from_slice(bytemuck::cast_slice(&m.indices));
            }
        }
        buffer.unmap();
        let stops = d.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("SVG gradient stops"),
            layout: &p.stops,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer: &buffer,
                    offset: 0,
                    size: wgpu::BufferSize::new(vertices as u64),
                }),
            }],
        });
        Ok(Self { buffer, stops, vertices: vertices as u64, indices: indices as u64, count: m.indices.len() as u32 })
    }
}

macro_rules! spv {
    ($name:literal) => {
        include_bytes!(concat!("shaders/", $name, ".spv")).as_slice()
    };
}

pub(in crate) fn module(d: &Device, label: &str, bytes: &[u8]) -> wgpu::ShaderModule {
    let words = bytes.as_chunks::<4>().0.iter().map(|w| u32::from_le_bytes(*w)).collect::<Vec<_>>();
    // SAFETY: the words are the checked-in output of glslc, which spirv-val
    // passed for Vulkan 1.3. Nothing of a cartridge's is in them.
    unsafe {
        d.create_shader_module_passthrough(wgpu::ShaderModuleDescriptorPassthrough {
            label: Some(label),
            entry_points: Cow::Owned(vec![wgpu::PassthroughShaderEntryPoint { name: "main".into(), workgroup_size: (0, 0, 0) }]),
            spirv: Some(Cow::Owned(words)),
            ..Default::default()
        })
    }
}

struct Paint {
    normal: RenderPipeline,
    clipped: RenderPipeline,
    push: RenderPipeline,
    pop: RenderPipeline,
    layer: RenderPipeline,
}

/// What a sprite pipeline is made for.
#[derive(PartialEq, Eq, Hash, Clone, Copy)]
pub(super) struct SpriteKey {
    format: F,
    samples: u32,
    clip: bool,
    /// 0 normal, 1 add, 2 multiply, 3 screen.
    blend: u32,
    /// The pixel shader: 1 an sRGB texture, 2 an sRGB target, 4 premultiplied.
    pixel: usize,
}
impl SpriteKey {
    /// `flags` are a sprite list's: 4 premultiplied, and the blend mode in 0x30.
    pub(super) fn new(format: F, samples: u32, clip: bool, flags: u32, texture_srgb: bool) -> Self {
        let pixel = usize::from(texture_srgb) | usize::from(srgb(format)) << 1 | (flags & 4) as usize;
        Self { format, samples, clip, blend: flags >> 4 & 3, pixel }
    }
}

pub(super) struct Pipelines {
    stops: wgpu::BindGroupLayout,
    layout: wgpu::PipelineLayout,
    vertex: wgpu::ShaderModule,
    screen: wgpu::ShaderModule,
    /// An isolated group's picture.
    group: wgpu::BindGroupLayout,
    /// The sharp picture, the beam image and their sampler.
    glow: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    decay: Option<RenderPipeline>,
    paint: HashMap<(F, u32), Paint>,
    compose: HashMap<F, RenderPipeline>,
    /// A sprite's texture and sampler.
    image: wgpu::BindGroupLayout,
    sprites: wgpu::PipelineLayout,
    sprite_vertex: wgpu::ShaderModule,
    /// By a sprite list's flags: 1 nearest, 2 repeat.
    samplers: [wgpu::Sampler; 4],
    sprite: HashMap<SpriteKey, RenderPipeline>,
}

fn stencil(pass_op: wgpu::StencilOperation) -> wgpu::DepthStencilState {
    let face = wgpu::StencilFaceState { compare: wgpu::CompareFunction::Equal, pass_op, ..Default::default() };
    wgpu::DepthStencilState {
        format: F::Stencil8,
        depth_write_enabled: Some(false),
        depth_compare: Some(wgpu::CompareFunction::Always),
        bias: Default::default(),
        stencil: wgpu::StencilState { front: face, back: face, read_mask: 255, write_mask: 255 },
    }
}

impl Pipelines {
    /// A pipeline that draws one triangle over the whole target.
    fn fullscreen(&self, d: &Device, entry: &'static str, fragment: &[u8], format: F, samples: u32, cache: Option<&PipelineCache>) -> RenderPipeline {
        let layer = entry == "layer";
        let layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(entry),
            bind_group_layouts: &[Some(if layer { &self.group } else { &self.glow })],
            immediate_size: 0,
        });
        d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(entry),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &self.screen,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 16,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![0=>Float32x4],
                })],
            },
            primitive: Default::default(),
            depth_stencil: layer.then(|| stencil(wgpu::StencilOperation::Keep)),
            multisample: wgpu::MultisampleState { count: samples, ..Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &module(d, entry, fragment),
                entry_point: Some("main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: (entry != "decay").then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache,
        })
    }
}

impl Pipelines {
    pub(super) fn new(d: &Device, cache: Option<&PipelineCache>) -> Self {
        let stops = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("SVG paints"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(8),
                },
                count: None,
            }],
        });
        let layout = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("SVG"),
            bind_group_layouts: &[Some(&stops)],
            immediate_size: 0,
        });
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let group = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("SVG group"), entries: &[texture(0)] });
        let glow = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("SVG phosphor"),
            entries: &[
                texture(0),
                texture(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let sampler = d.create_sampler(&wgpu::SamplerDescriptor {
            min_filter: wgpu::FilterMode::Linear,
            mag_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let sampler_binding = wgpu::BindGroupLayoutEntry {
            binding: 1,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let image = d.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some("sprite"), entries: &[texture(0), sampler_binding] });
        let sprites = d.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sprites"),
            bind_group_layouts: &[Some(&image)],
            immediate_size: 0,
        });
        let samplers = std::array::from_fn(|i| {
            let filter = if i & 1 != 0 { wgpu::FilterMode::Nearest } else { wgpu::FilterMode::Linear };
            let address = if i & 2 != 0 { wgpu::AddressMode::Repeat } else { wgpu::AddressMode::ClampToEdge };
            d.create_sampler(&wgpu::SamplerDescriptor {
                address_mode_u: address,
                address_mode_v: address,
                min_filter: filter,
                mag_filter: filter,
                mipmap_filter: if i & 1 != 0 { wgpu::MipmapFilterMode::Nearest } else { wgpu::MipmapFilterMode::Linear },
                ..Default::default()
            })
        });
        let mut p = Self {
            compose: HashMap::new(),
            image,
            sprites,
            sprite_vertex: module(d, "sprite", spv!("sprite.vert")),
            samplers,
            sprite: HashMap::new(),
            stops,
            layout,
            vertex: module(d, "SVG artwork", spv!("vector.vert")),
            screen: module(d, "SVG screen", spv!("screen.vert")),
            group,
            glow,
            sampler,
            decay: None,
            paint: HashMap::new(),
        };
        p.decay = Some(p.fullscreen(d, "decay", spv!("decay"), F::Rgba8Unorm, 1, cache));
        p
    }
    /// The pipeline for sprites of one kind, made when first met.
    pub(super) fn sprite(&mut self, d: &Device, key: SpriteKey, cache: Option<&PipelineCache>) {
        if self.sprite.contains_key(&key) {
            return;
        }
        use wgpu::{BlendComponent as C, BlendFactor as B};
        let over = C { src_factor: B::One, dst_factor: B::OneMinusSrcAlpha, operation: wgpu::BlendOperation::Add };
        let color = match key.blend {
            1 => C { dst_factor: B::One, ..over },
            2 => C { src_factor: B::Dst, ..over },
            3 => C { dst_factor: B::OneMinusSrc, ..over },
            _ => over,
        };
        let alpha = if key.blend == 1 { color } else { over };
        const PIXELS: [&[u8]; 8] = [
            spv!("sprite0"), spv!("sprite1"), spv!("sprite2"), spv!("sprite3"),
            spv!("sprite4"), spv!("sprite5"), spv!("sprite6"), spv!("sprite7"),
        ];
        let made = d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sprites"),
            layout: Some(&self.sprites),
            vertex: wgpu::VertexState {
                module: &self.sprite_vertex,
                entry_point: Some("main"),
                compilation_options: Default::default(),
                // The instances are where a drawing's are, in the second buffer.
                buffers: &[
                    None,
                    Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<Instance>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &wgpu::vertex_attr_array![5=>Float32x4,6=>Float32x2,7=>Float32x4,8=>Float32x4],
                    }),
                ],
            },
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleStrip, ..Default::default() },
            depth_stencil: key.clip.then(|| stencil(wgpu::StencilOperation::Keep)),
            multisample: wgpu::MultisampleState { count: key.samples, ..Default::default() },
            fragment: Some(wgpu::FragmentState {
                module: &module(d, "sprite pixel", PIXELS[key.pixel]),
                entry_point: Some("main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: key.format,
                    blend: Some(wgpu::BlendState { color, alpha }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache,
        });
        self.sprite.insert(key, made);
    }

    pub(super) fn prepare(&mut self, d: &Device, format: F, samples: u32, cache: Option<&PipelineCache>) {
        if !self.compose.contains_key(&format) {
            let display = if srgb(format) { spv!("linear_display") } else { spv!("display") };
            let made = self.fullscreen(d, "display", display, format, 1, cache);
            self.compose.insert(format, made);
        }
        if self.paint.contains_key(&(format, samples)) {
            return;
        }
        let pixel = module(d, "SVG paint", if srgb(format) { spv!("linear_pixel") } else { spv!("pixel") });
        let build = |op: Option<wgpu::StencilOperation>| {
            let mask = op.is_some_and(|v| v != wgpu::StencilOperation::Keep);
            let depth_stencil = op.map(stencil);
            d.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("SVG triangles"),
                layout: Some(&self.layout),
                vertex: wgpu::VertexState {
                    module: &self.vertex,
                    entry_point: Some("main"),
                    compilation_options: Default::default(),
                    buffers: &[
                        Some(wgpu::VertexBufferLayout {
                            array_stride: size_of::<Vertex>() as u64,
                            step_mode: wgpu::VertexStepMode::Vertex,
                            attributes: &wgpu::vertex_attr_array![0=>Float32x2,1=>Uint32,2=>Uint32,3=>Float32x2,4=>Float32],
                        }),
                        Some(wgpu::VertexBufferLayout {
                            array_stride: size_of::<Instance>() as u64,
                            step_mode: wgpu::VertexStepMode::Instance,
                            attributes: &wgpu::vertex_attr_array![5=>Float32x4,6=>Float32x2,7=>Float32x4,8=>Float32x4],
                        }),
                    ],
                },
                primitive: Default::default(),
                depth_stencil,
                multisample: wgpu::MultisampleState { count: samples, ..Default::default() },
                fragment: Some(wgpu::FragmentState {
                    module: &pixel,
                    entry_point: Some("main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: if mask { wgpu::ColorWrites::empty() } else { wgpu::ColorWrites::ALL },
                    })],
                }),
                multiview_mask: None,
                cache,
            })
        };
        let layer = self.fullscreen(d, "layer", spv!("layer"), format, samples, cache);
        self.paint.insert(
            (format, samples),
            Paint {
                layer,
                normal: build(None),
                clipped: build(Some(wgpu::StencilOperation::Keep)),
                push: build(Some(wgpu::StencilOperation::IncrementClamp)),
                pop: build(Some(wgpu::StencilOperation::DecrementClamp)),
            },
        );
    }
}

#[derive(PartialEq, Eq, Clone, Copy)]
struct Key {
    w: u32,
    h: u32,
    format: F,
    /// Four, or one for a batch that asked for no antialiasing.
    samples: u32,
    clip: bool,
    composite: bool,
    history: bool,
    layers: usize,
}
impl Key {
    fn bytes(&self) -> u64 {
        let pixels = self.w as u64 * self.h as u64;
        // Stencil8 may use four bytes per sample on the Vulkan backend.
        let samples = self.samples as u64;
        (u64::from(samples > 1) * 4 * samples + u64::from(self.clip) * 4 * samples + (u64::from(self.composite) + self.layers as u64) * 4)
            * pixels
            + if self.history { 8 * self.w.div_ceil(2) as u64 * self.h.div_ceil(2) as u64 } else { 0 }
    }
    fn create(self, d: &Device) -> Targets {
        let view = |name, format, sample_count, scale| {
            let usage = if sample_count == 1 { U::RENDER_ATTACHMENT | U::TEXTURE_BINDING } else { U::RENDER_ATTACHMENT };
            d.create_texture(&wgpu::TextureDescriptor {
                label: Some(name),
                size: wgpu::Extent3d { width: self.w.div_ceil(scale), height: self.h.div_ceil(scale), depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
            .create_view(&Default::default())
        };
        Targets {
            key: self,
            msaa: (self.samples > 1).then(|| view("SVG antialias", self.format, self.samples, 1)),
            layers: (0..self.layers).map(|_| view("SVG group", self.format, 1, 1)).collect(),
            stencil: self.clip.then(|| view("SVG clipping", F::Stencil8, self.samples, 1)),
            sharp: self.composite.then(|| view("SVG native resolve", F::Rgba8Unorm, 1, 1)),
            history: self.history.then(|| std::array::from_fn(|_| view("SVG phosphor", F::Rgba8Unorm, 1, 2))),
            current: 0,
            initialized: false,
        }
    }
}

pub(super) struct Targets {
    layers: Vec<TextureView>,
    key: Key,
    msaa: Option<TextureView>,
    stencil: Option<TextureView>,
    sharp: Option<TextureView>,
    history: Option<[TextureView; 2]>,
    current: usize,
    initialized: bool,
}

fn clear(style: &Style, format: F) -> wgpu::Color {
    let [r, g, b, a] = style.clear.to_be_bytes().map(|c| c as f64 / 255.);
    let channel = |v: f64| {
        if !srgb(format) {
            v
        } else if v < 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    wgpu::Color { r: channel(r) * a, g: channel(g) * a, b: channel(b) * a, a }
}

impl Engine {
    pub(super) fn render_vectors(&mut self, enc: u64, dst: &Texture, s: &Style, frame: Frame) -> R<()> {
        // Without antialiasing a batch is drawn over the target as it is.
        let composite = s.effects() || (s.load() && !s.aliased());
        let format = if composite { F::Rgba8Unorm } else { dst.format() };
        let samples = if s.aliased() { 1 } else { 4 };
        let key = Key {
            w: dst.width(),
            h: dst.height(),
            format,
            samples,
            clip: frame.clip,
            composite,
            history: s.effects(),
            layers: frame.layers.len(),
        };
        let device = self.device.clone();
        let cache = self.pipeline_cache.clone();
        let p = self.vector_pipelines();
        p.prepare(&device, format, samples, cache.as_ref());
        p.prepare(&device, dst.format(), samples, cache.as_ref());
        for draw in frame.layers.iter().flatten().chain(&frame.draws) {
            if let Some((source, flags)) = draw.sprite {
                let key = SpriteKey::new(format, samples, frame.clip, flags, frame.sources[source as usize].srgb);
                p.sprite(&device, key, cache.as_ref());
            }
        }
        if self.vectors.targets.as_ref().is_none_or(|t| t.key != key) {
            let amount = key.bytes();
            self.hold(amount)?;
            let before = self.reported_so_far();
            let next = key.create(&device);
            // A batch without antialiasing, clipping or glow has no targets of its own.
            if self.made(amount, before) != amount {
                return Err("could not allocate SVG targets".into());
            }
            if let Some(old) = self.vectors.targets.replace(next) {
                self.give(old.key.bytes());
            }
        }
        let dynamic = if frame.dynamic.indices.is_empty() { 0 } else { Geometry::size(&frame.dynamic) };
        let stream = (frame.instances.len() * size_of::<Instance>() + 16) as u64 + dynamic;
        // Every unsubmitted list has its own immutable stream. A cartridge
        // may record many into the same encoder, or discard it entirely.
        self.hold(stream)?;
        self.slot(enc)?.bytes += stream;
        let mut state = std::mem::take(&mut self.vectors);
        let result = self.vector_passes(&mut state, enc, dst, s, &frame);
        self.vectors = state;
        result
    }

    fn vector_passes(&mut self, state: &mut State, enc: u64, dst: &Texture, s: &Style, frame: &Frame) -> R<()> {
        let gpu = state.gpu.as_ref().unwrap();
        let t = state.targets.as_mut().unwrap();
        let target = dst.create_view(&wgpu::TextureViewDescriptor { mip_level_count: Some(1), ..Default::default() });
        let output = t.sharp.as_ref().unwrap_or(&target);
        let paint = &gpu.paint[&(t.key.format, t.key.samples)];
        let images = frame
            .sources
            .iter()
            .map(|source| {
                self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("sprite"),
                    layout: &gpu.image,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&source.view) },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&gpu.samplers[source.sampler]) },
                    ],
                })
            })
            .collect::<Vec<_>>();
        let dynamic =
            (!frame.dynamic.indices.is_empty()).then(|| Geometry::new(&self.device, &frame.dynamic, gpu)).transpose()?;
        let decay = if t.initialized && s.flags & 4 == 0 { s.decay } else { 0. };
        let params = [decay, s.bloom, s.decay, 0.];
        let mut bytes = Vec::with_capacity(16 + frame.instances.len() * size_of::<Instance>());
        bytes.extend_from_slice(bytemuck::bytes_of(&params));
        bytes.extend_from_slice(bytemuck::cast_slice(&frame.instances));
        // Immutable for this encoding. An encoder can wait for submission
        // while a second one records a different pose of the same object.
        let stream = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("SVG instances"),
            contents: &bytes,
            usage: B::VERTEX,
        });
        let groups = t
            .layers
            .iter()
            .map(|view| {
                self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("SVG group"),
                    layout: &gpu.group,
                    entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) }],
                })
            })
            .collect::<Vec<_>>();
        let layers = frame.layers.iter().zip(&t.layers).rev().map(|(draws, v)| (draws, v, Some("SVG group"), true));
        let main = (&frame.draws, output, Some("SVG artwork"), t.sharp.is_some());
        for (draws, output, label, transparent) in layers.chain(std::iter::once(main)) {
            // The game's picture stays under a batch that asked for it.
            let keep = !transparent && s.load();
            if let Some(r) = &mut self.passes {
                r.begin(label);
                if let Some(msaa) = &t.msaa {
                    r.attachment("c0".into(), 0u64, msaa, None, 2, 2, false);
                    r.attachment("r0".into(), 0u64, output, None, 2, 1, true);
                } else {
                    r.attachment("c0".into(), 0u64, output, None, if keep { 1 } else { 2 }, 1, false);
                }
                if let Some(v) = &t.stencil {
                    r.attachment("s".into(), 0u64, v, None, 2, 2, false);
                }
                r.begun(0);
                for _ in draws {
                    r.draw(0);
                }
                r.ended(0);
            }
            {
                let mut pass = self.encoder(enc)?.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label,
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: t.msaa.as_ref().unwrap_or(output),
                        depth_slice: None,
                        resolve_target: t.msaa.is_some().then_some(output),
                        ops: wgpu::Operations {
                            load: if keep {
                                wgpu::LoadOp::Load
                            } else {
                                wgpu::LoadOp::Clear(if transparent { wgpu::Color::TRANSPARENT } else { clear(s, dst.format()) })
                            },
                            store: if t.msaa.is_some() { wgpu::StoreOp::Discard } else { wgpu::StoreOp::Store },
                        },
                    })],
                    depth_stencil_attachment: t.stencil.as_ref().map(|view| wgpu::RenderPassDepthStencilAttachment {
                        view,
                        depth_ops: None,
                        stencil_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0), store: wgpu::StoreOp::Discard }),
                    }),
                    ..Default::default()
                });
                let mut stencil = 0;
                if !frame.instances.is_empty() {
                    pass.set_vertex_buffer(1, stream.slice(16..));
                }
                for draw in draws {
                    if frame.clip {
                        pass.set_stencil_reference(stencil);
                    }
                    if let Some((source, flags)) = draw.sprite {
                        let source = source as usize;
                        let key = SpriteKey::new(t.key.format, t.key.samples, frame.clip, flags, frame.sources[source].srgb);
                        pass.set_pipeline(&gpu.sprite[&key]);
                        pass.set_bind_group(0, &images[source], &[]);
                        pass.draw(0..4, draw.instances.clone());
                        continue;
                    }
                    let pipeline = match draw.op {
                        Op::Layer => {
                            let at = 16 + draw.instances.start as u64 * size_of::<Instance>() as u64;
                            pass.set_pipeline(&paint.layer);
                            pass.set_bind_group(0, &groups[draw.indices.start as usize], &[]);
                            pass.set_vertex_buffer(0, stream.slice(at..at + 16));
                            pass.draw(0..3, 0..1);
                            continue;
                        }
                        Op::End => unreachable!("groups closed during batch decode"),
                        Op::Push => {
                            stencil += 1;
                            &paint.push
                        }
                        Op::Pop => {
                            stencil -= 1;
                            &paint.pop
                        }
                        Op::Paint if frame.clip => &paint.clipped,
                        Op::Paint => &paint.normal,
                    };
                    if draw.indices.is_empty() {
                        continue;
                    }
                    let geo = draw.scene.as_ref().map(|s| &s.mesh).or(dynamic.as_ref()).unwrap();
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(0, &geo.stops, &[]);
                    pass.set_vertex_buffer(0, geo.buffer.slice(geo.vertices..geo.indices));
                    pass.set_index_buffer(geo.buffer.slice(geo.indices..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(draw.indices.clone(), 0, draw.instances.clone());
                }
            }
        }
        if let Some(sharp) = &t.sharp {
            let mut full = |name: &str, pipeline: &RenderPipeline, history: &TextureView, dest: &TextureView, load| {
                let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some(name),
                    layout: &gpu.glow,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(sharp) },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(history) },
                        wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&gpu.sampler) },
                    ],
                });
                if let Some(r) = &mut self.passes {
                    r.begin(Some(name));
                    r.attachment("c0".into(), 0u64, dest, None, if load { 1 } else { 2 }, 1, false);
                    r.begun(0);
                    r.draw(0);
                    r.ended(0);
                }
                let mut pass = self.encoder(enc)?.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some(name),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: dest,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: if load { wgpu::LoadOp::Load } else { wgpu::LoadOp::Clear(clear(s, dst.format())) },
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &group, &[]);
                pass.set_vertex_buffer(0, stream.slice(..16));
                pass.draw(0..3, 0..1);
                Ok::<(), String>(())
            };
            let history = if let Some(h) = &t.history {
                let prev = t.current;
                t.current ^= 1;
                full("SVG persistence", gpu.decay.as_ref().unwrap(), &h[prev], &h[t.current], false)?;
                t.initialized = true;
                &h[t.current]
            } else {
                sharp
            };
            full("SVG composite", &gpu.compose[&dst.format()], history, &target, s.load())?;
        }
        Ok(())
    }
}
