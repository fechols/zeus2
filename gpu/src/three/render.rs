//! Shared device and queue. Only immutable per-encoding data may be
//! captured by a command buffer. A second render can have a new pose.
use super::*;
use crate::vector::render::{module, supported};
use wgpu::{self as w, BufferUsages as B, TextureFormat as F, TextureUsages as U, util::DeviceExt};
use zeus_three::{
    Image, Sampling, Wrap,
    threers::{Camera, OrthographicCamera, PerspectiveCamera},
};
type Mat = [f32; 16];

#[repr(C)]
#[derive(Default, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Light {
    position: [f32; 4],
    direction: [f32; 4],
    color: [f32; 4],
    ground: [f32; 4],
}
#[repr(C)]
#[derive(Default, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Frame {
    camera: Mat,
    sun: Mat,
    eye: [f32; 4],
    view: [f32; 4],
    params: [f32; 4],
    lights: [Light; 16],
}
#[repr(C)]
#[derive(Default, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Instance {
    model: Mat,
    color: [f32; 4],
    emission: [f32; 4],
    surface: [f32; 4],
    options: [u32; 4],
}

fn buffer(d: &w::Device, label: &str, usage: B, contents: &[u8]) -> w::Buffer {
    d.create_buffer_init(&w::util::BufferInitDescriptor {
        label: Some(label),
        usage,
        contents,
    })
}
pub(super) struct Mesh {
    vertices: w::Buffer,
    indices: w::Buffer,
    count: u32,
    pub(super) bounds: Box3,
    pub(super) joint_bounds: Vec<Box3>,
    pub(super) joints: u32,
    pub(super) weighted: bool,
}
impl Mesh {
    pub(super) fn new(d: &w::Device, g: &Geometry) -> Self {
        let mut bounds = Box3::empty();
        let mut joint_bounds = Vec::new();
        for v in &g.vertices {
            let p = vec3(v.position);
            bounds.expand_by_point(p);
            for (j, w) in v.joints.into_iter().zip(v.weights) {
                if w > 0. && j < 128 {
                    if j as usize >= joint_bounds.len() {
                        joint_bounds.resize(j as usize + 1, Box3::empty())
                    }
                    joint_bounds[j as usize].expand_by_point(p);
                }
            }
        }
        Self {
            vertices: buffer(d, "Three vertices", B::VERTEX, bytemuck::cast_slice(&g.vertices)),
            indices: buffer(d, "Three indices", B::INDEX, bytemuck::cast_slice(&g.indices)),
            count: g.indices.len() as u32,
            bounds,
            joint_bounds,
            weighted: g
                .vertices
                .iter()
                .all(|v| (v.weights.iter().sum::<f32>() - 1.).abs() < 0.005),
            joints: g.vertices.iter().flat_map(|v| v.joints).max().unwrap_or(0) + 1,
        }
    }
    fn visible(&self, m: &Matrix4) -> bool {
        // Reject only boxes wholly outside the same clip plane.
        let mut all = 63;
        for x in [self.bounds.min.x, self.bounds.max.x] {
            for y in [self.bounds.min.y, self.bounds.max.y] {
                for z in [self.bounds.min.z, self.bounds.max.z] {
                    let f = |i: usize| {
                        let a = &m.elements;
                        a[i] * x + a[i + 4] * y + a[i + 8] * z + a[i + 12]
                    };
                    let (x, y, z, w) = (f(0), f(1), f(2), f(3));
                    all &= (x < -w) as i32
                        | ((x > w) as i32) << 1
                        | ((y < -w) as i32) << 2
                        | ((y > w) as i32) << 3
                        | ((z < 0.) as i32) << 4
                        | ((z > w) as i32) << 5;
                    if all == 0 {
                        return true;
                    }
                }
            }
        }
        false
    }
}
pub(super) fn sampler(d: &w::Device, s: Sampling) -> w::Sampler {
    let mode = |wrap| match wrap {
        Wrap::Clamp => w::AddressMode::ClampToEdge,
        Wrap::Mirror => w::AddressMode::MirrorRepeat,
        Wrap::Repeat => w::AddressMode::Repeat,
    };
    let filter = |linear| {
        if linear {
            w::FilterMode::Linear
        } else {
            w::FilterMode::Nearest
        }
    };
    d.create_sampler(&w::SamplerDescriptor {
        address_mode_u: mode(s.wrap[0]),
        address_mode_v: mode(s.wrap[1]),
        mag_filter: filter(s.linear_mag),
        min_filter: filter(s.linear_min),
        mipmap_filter: if s.linear_mip == Some(true) {
            w::MipmapFilterMode::Linear
        } else {
            w::MipmapFilterMode::Nearest
        },
        lod_max_clamp: if s.linear_mip.is_none() { 0. } else { 32. },
        ..Default::default()
    })
}
pub(super) fn upload(d: &w::Device, q: &w::Queue, i: &Image) -> w::Texture {
    let tex = d.create_texture_with_data(
        q,
        &w::TextureDescriptor {
            label: Some("Three texture"),
            size: w::Extent3d {
                width: i.width,
                height: i.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: i.width.max(i.height).ilog2() + 1,
            sample_count: 1,
            dimension: w::TextureDimension::D2,
            format: if i.srgb { F::Rgba8UnormSrgb } else { F::Rgba8Unorm },
            usage: U::TEXTURE_BINDING | U::COPY_DST,
            texture_binding_view_dimension: None,
            view_formats: &[],
        },
        w::util::TextureDataOrder::LayerMajor,
        &i.pixels,
    );
    tex
}
pub(super) struct Targets {
    size: [u32; 3],
    depth: w::TextureView,
    shadow: w::TextureView,
}
impl Targets {
    fn bytes([x, y, s]: [u32; 3]) -> u64 {
        4 * (x as u64 * y as u64 + s as u64 * s as u64)
    }
    fn new(d: &w::Device, size: [u32; 3]) -> Self {
        let make = |width, height| {
            d.create_texture(&w::TextureDescriptor {
                label: Some("Three depth"),
                size: w::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: w::TextureDimension::D2,
                format: F::Depth32Float,
                usage: U::RENDER_ATTACHMENT | U::TEXTURE_BINDING,
                texture_binding_view_dimension: None,
                view_formats: &[],
            })
            .create_view(&Default::default())
        };
        Self {
            size,
            depth: make(size[0], size[1]),
            shadow: make(size[2], size[2]),
        }
    }
}
pub(super) struct Gpu {
    frame: w::BindGroupLayout,
    material: w::BindGroupLayout,
    light: w::BindGroupLayout,
    white: w::TextureView,
    sampler: w::Sampler,
    compare: w::Sampler,
    pipelines: HashMap<(F, bool), w::RenderPipeline>,
    shadow: w::RenderPipeline,
}
fn pipeline(
    d: &w::Device,
    cache: Option<&w::PipelineCache>,
    layouts: &[Option<&w::BindGroupLayout>],
    fmt: Option<F>,
    blend: bool,
) -> w::RenderPipeline {
    let layout = d.create_pipeline_layout(&w::PipelineLayoutDescriptor {
        label: Some("Three"),
        bind_group_layouts: layouts,
        immediate_size: 0,
    });
    let shadow = fmt.is_none();
    let vs = module(
        d,
        "Three vertices",
        if shadow {
            include_bytes!("shaders/shadow.vert.spv")
        } else {
            include_bytes!("shaders/mesh.vert.spv")
        },
    );
    let fs = module(
        d,
        "Three material",
        if shadow {
            include_bytes!("shaders/shadow.frag.spv")
        } else {
            include_bytes!("shaders/mesh.frag.spv")
        },
    );
    let targets = fmt.map(|format| {
        Some(w::ColorTargetState {
            format,
            blend: blend.then_some(w::BlendState::ALPHA_BLENDING),
            write_mask: w::ColorWrites::ALL,
        })
    });
    d.create_render_pipeline(&w::RenderPipelineDescriptor{
        label:Some(if shadow{"Three shadow"}else{"Three scene"}),layout:Some(&layout),
        vertex:w::VertexState{module:&vs,entry_point:Some("main"),compilation_options:Default::default(),
            buffers:&[Some(w::VertexBufferLayout{array_stride:size_of::<Vertex>() as u64,step_mode:w::VertexStepMode::Vertex,
                attributes:&w::vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x2,3=>Float32x4,4=>Uint32x4,5=>Float32x4]})]},
        primitive:Default::default(),multisample:Default::default(),
        depth_stencil:Some(w::DepthStencilState{format:F::Depth32Float,depth_write_enabled:Some(!blend),depth_compare:Some(w::CompareFunction::LessEqual),
            stencil:Default::default(),bias:if shadow{w::DepthBiasState{constant:2,slope_scale:2.,clamp:0.}}else{Default::default()}}),
        fragment:Some(w::FragmentState{module:&fs,entry_point:Some("main"),compilation_options:Default::default(),targets:targets.as_slice()}),
        multiview_mask:None,cache
    })
}
impl Gpu {
    fn new(d: &w::Device, q: &w::Queue, cache: Option<&w::PipelineCache>) -> Self {
        use w::{BindingType as T, ShaderStages as S};
        let layout = |entries: &[w::BindGroupLayoutEntry]| {
            d.create_bind_group_layout(&w::BindGroupLayoutDescriptor {
                label: Some("Three"),
                entries,
            })
        };
        let buf = |binding| w::BindGroupLayoutEntry {
            binding,
            visibility: S::VERTEX_FRAGMENT,
            ty: T::Buffer {
                ty: if binding == 0 {
                    w::BufferBindingType::Uniform
                } else {
                    w::BufferBindingType::Storage { read_only: true }
                },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let tex = |binding, depth| w::BindGroupLayoutEntry {
            binding,
            visibility: S::FRAGMENT,
            ty: T::Texture {
                sample_type: if depth {
                    w::TextureSampleType::Depth
                } else {
                    w::TextureSampleType::Float { filterable: true }
                },
                view_dimension: w::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let samp = |binding, ty| w::BindGroupLayoutEntry {
            binding,
            visibility: S::FRAGMENT,
            ty: T::Sampler(ty),
            count: None,
        };
        let frame = layout(&[buf(0), buf(1), buf(2)]);
        let material = layout(&[
            samp(0, w::SamplerBindingType::Filtering),
            tex(1, false),
            tex(2, false),
            tex(3, false),
            tex(4, false),
            tex(5, false),
            tex(6, false),
            samp(7, w::SamplerBindingType::Filtering),
            samp(8, w::SamplerBindingType::Filtering),
            samp(9, w::SamplerBindingType::Filtering),
            samp(10, w::SamplerBindingType::Filtering),
            samp(11, w::SamplerBindingType::Filtering),
        ]);
        let light = layout(&[
            tex(0, true),
            samp(1, w::SamplerBindingType::Comparison),
            tex(2, false),
            samp(3, w::SamplerBindingType::Filtering),
        ]);
        let shadow = pipeline(d, cache, &[Some(&frame), Some(&material)], None, false);
        let white = upload(
            d,
            q,
            &Image {
                sampling: Default::default(),
                width: 1,
                height: 1,
                pixels: vec![255; 4],
                srgb: false,
            },
        )
        .create_view(&Default::default());
        let sampler = sampler(d, Sampling::default());
        let compare = d.create_sampler(&w::SamplerDescriptor {
            compare: Some(w::CompareFunction::LessEqual),
            mag_filter: w::FilterMode::Linear,
            min_filter: w::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            frame,
            material,
            light,
            shadow,
            white,
            sampler,
            compare,
            pipelines: HashMap::new(),
        }
    }
}
fn rgb(hex: u32) -> [f32; 3] {
    let [_, r, g, b] = hex.to_be_bytes();
    [r, g, b].map(|v| {
        let v = v as f32 / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    })
}
fn four([x, y, z]: [f32; 3], w: f32) -> [f32; 4] {
    [x, y, z, w]
}
fn group(d: &w::Device, layout: &w::BindGroupLayout, bindings: &[w::BindingResource<'_>]) -> w::BindGroup {
    let entries = bindings
        .iter()
        .enumerate()
        .map(|(i, r)| w::BindGroupEntry {
            binding: i as u32,
            resource: r.clone(),
        })
        .collect::<Vec<_>>();
    d.create_bind_group(&w::BindGroupDescriptor {
        label: Some("Three"),
        layout,
        entries: &entries,
    })
}

// Same 65 words as three-adapters.js. WASM graphs and V8 snapshots feed
// the same validated draw list, lighting, skinning and shadow passes.
#[derive(Default, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct Snapshot {
    p: Props,
    world: Mat,
    color: [f32; 3],
    secondary: [f32; 3],
    kind: u32,
    offset: u32,
    count: u32,
    sampling: [u32; 6],
}
struct Input {
    records: Vec<Snapshot>,
    bones: Vec<Mat>,
}
fn decode_sampler(bits: u32) -> Sampling {
    let wrap = |v| match v {
        0 => Wrap::Repeat,
        2 => Wrap::Mirror,
        _ => Wrap::Clamp,
    };
    Sampling {
        wrap: [wrap(bits & 3), wrap((bits >> 2) & 3)],
        linear_mag: bits & 16 != 0,
        linear_min: bits & 32 != 0,
        linear_mip: match (bits >> 6) & 3 {
            0 => None,
            1 => Some(false),
            _ => Some(true),
        },
    }
}
struct Draw {
    asset: Arc<Asset>,
    mesh: usize,
    maps: [w::TextureView; 6],
    instance: Instance,
    samplers: [w::Sampler; 6],
    depth: f32,
    visible: bool,
}
struct List {
    frame: Frame,
    draws: Vec<Draw>,
    bones: Vec<Mat>,
    shadow: u32,
    background: u32,
    env: w::TextureView,
}
impl List {
    fn light(&mut self, item: &Snapshot, pos: Vector3, shadows: bool) -> R<()> {
        let (kind, p) = (item.kind, &item.p);
        let i = self.frame.params[0] as usize;
        ensure(i < 16, "at most 16 Three.js lights")?;
        let target = vec3(p.target);
        let dir = (pos - target).normalize();
        let [power, range, decay, angle, bias, extent, resolution, _] = p.params;
        self.frame.lights[i] = Light {
            position: four(pos.to_array(), kind as f32),
            direction: four(dir.to_array(), range),
            color: four(item.color.map(|v| v * power), decay),
            ground: four(item.secondary.map(|v| v * power), angle.cos()),
        };
        self.frame.params[0] += 1.;
        if shadows && p.flags & CAST != 0 && kind == DIRECTIONAL {
            ensure(self.frame.params[1] == 0., "only one directional shadow map")?;
            ensure(
                (1.0..=4096.).contains(&resolution) && extent > 0. && dir.length() > 0.,
                "invalid shadow camera",
            )?;
            self.shadow = resolution as u32;
            self.frame.params[1] = i as f32 + 1.;
            self.frame.params[2] = bias;
            let mut camera = OrthographicCamera::new(-extent, extent, extent, -extent, 0.01, 500.);
            camera.position = pos;
            camera.look_at(target);
            self.frame.sun = camera.projection_matrix().multiply(&camera.view_matrix()).elements;
        }
        Ok(())
    }
    fn mesh(
        &mut self,
        item: &Snapshot,
        state: &State,
        bones: &[Mat],
        external: &HashMap<u32, (w::TextureView, bool)>,
        gpu: &Gpu,
    ) -> R<()> {
        let p = &item.p;
        let n = state.get(p.id)?;
        let (a, index) = n.geometry()?;
        let mesh = &a.meshes[index];
        let camera = Matrix4 {
            elements: self.frame.camera,
        };
        let m = Matrix4 { elements: item.world };
        let mut palette = 0;
        if item.count > 0 {
            ensure(
                mesh.weighted
                    && item.count <= 128
                    && item.count >= mesh.joints
                    && self.bones.len() + item.count as usize <= 262144,
                "invalid skin palette",
            )?;
            let start = item.offset as usize;
            let matrices = bones
                .get(start..start + item.count as usize)
                .ok_or("invalid skin range")?;
            palette = self.bones.len() as u32 + 1;
            self.bones.extend_from_slice(matrices);
        }
        let visible = palette != 0 || mesh.visible(&camera.multiply(&m));
        if !visible && p.flags & CAST == 0 {
            return Ok(());
        }
        // Keep opposite winding instances in the same batch. This bit
        // belongs to the renderer and is never accepted from the guest.
        const MIRRORED: u32 = 256;
        let flags = p.flags | if m.determinant() < 0. { MIRRORED } else { 0 };
        let mut mask = 0u32;
        let mut flip = 0u32;
        let mut samplers = std::array::from_fn(|_| gpu.sampler.clone());
        let maps = std::array::from_fn(|j| {
            // WebGPU attachments have a top-left origin. Follow r188's
            // TextureNode for each map, including cutouts in the depth pass.
            let v = if let Some((view, render_target)) = external.get(&p.maps[j]) {
                let mode = item.sampling[j];
                if mode != 0 {
                    samplers[j] = state.samplers[&decode_sampler(mode)].clone();
                } else if let Some((_, sampler)) = n
                    .asset
                    .as_ref()
                    .and_then(|owner| owner.textures.iter().find(|t| t.0 == p.maps[j]))
                {
                    samplers[j] = sampler.clone();
                }
                if *render_target || mode & 512 != 0 {
                    flip |= 1 << j;
                }
                Some(view)
            } else {
                None
            };
            if v.is_some() {
                mask |= 1 << j
            }
            v.unwrap_or(&gpu.white).clone()
        });
        let instance = Instance {
            model: m.elements,
            color: four(item.color, p.params[0]),
            emission: four(item.secondary, p.params[5]),
            surface: [p.params[2], p.params[1], p.params[3], p.params[4]],
            options: [flags, palette, mask, flip],
        };
        // Sort using the projected geometry centre. The root of a
        // skinned mesh can be far from the vertices in the current pose.
        let depth = if flags & TRANSPARENT == 0 {
            0.
        } else {
            let center = if palette == 0 {
                mesh.bounds.center()
            } else {
                let mut bounds = Box3::empty();
                for (b, elements) in mesh.joint_bounds.iter().zip(&self.bones[palette as usize - 1..]) {
                    if !b.is_empty() {
                        bounds = bounds.union(&b.apply_matrix4(&Matrix4 { elements: *elements }))
                    }
                }
                bounds.center()
            };
            center.apply_matrix4(&camera.multiply(&m)).z
        };
        self.draws.push(Draw {
            asset: a.clone(),
            mesh: index,
            maps,
            instance,
            samplers,
            depth,
            visible,
        });
        Ok(())
    }
}

impl Engine {
    pub(super) fn three_prepare(&mut self, f: F) -> R<()> {
        ensure(supported(f), "Three.js needs RGBA8 or BGRA8")?;
        let d = &self.device;
        let cache = self.pipeline_cache.as_ref();
        let gpu = self.three.gpu.get_or_insert_with(|| Gpu::new(d, &self.queue, cache));
        for blend in [false, true] {
            gpu.pipelines.entry((f, blend)).or_insert_with(|| {
                pipeline(
                    d,
                    cache,
                    &[Some(&gpu.frame), Some(&gpu.material), Some(&gpu.light)],
                    Some(f),
                    blend,
                )
            });
        }
        Ok(())
    }
    fn scene_input(&mut self, scene: u32, camera: u32) -> R<Input> {
        let s = self.three.get(scene)?;
        ensure(s.kind == SCENE, "expected scene")?;
        let (root, settings) = (s.object, s.data);
        self.three.refresh(root);
        let c = self.three.get(camera)?;
        let (id, kind, p) = (c.object, c.kind, c.data);
        self.three.refresh(id);
        let cam = self.three.arena.nodes[id].matrix_world;

        let [a, b, c, d, e, f, _, _] = p.params;
        let projection = match kind {
            PERSPECTIVE if a > 0. && a < 180. && b > 0. && c > 0. && d > c => {
                PerspectiveCamera::new(a, b, c, d).projection_matrix()
            }
            ORTHOGRAPHIC if a != b && c != d && f > e => OrthographicCamera::new(a, b, c, d, e, f).projection_matrix(),
            _ => return Err("invalid Three.js camera".into()),
        };
        let mut nodes = Vec::new();
        self.three
            .arena
            .traverse_visible(root, &mut |i, _| nodes.push(self.three.handles[&i]));
        let mut records = vec![
            Snapshot {
                p: settings,
                world: projection.elements,
                ..Default::default()
            },
            Snapshot {
                kind,
                world: cam.elements,
                ..Default::default()
            },
        ];
        let mut bones = Vec::new();
        for id in nodes {
            let n = self.three.get(id)?;
            if !matches!(n.kind, MESH | SKINNED | AMBIENT..=HEMISPHERE) {
                continue;
            }
            let p = n.data;
            let mut item = Snapshot {
                p,
                kind: n.kind,
                world: self.three.arena.nodes[n.object].matrix_world.elements,
                color: rgb(p.color),
                secondary: rgb(p.secondary),
                ..Default::default()
            };
            if n.kind == SKINNED {
                let skin = self.three.skin(n)?;
                item.kind = MESH;
                item.world = Matrix4::identity().elements;
                item.offset = bones.len() as u32;
                item.count = skin.len() as u32;
                ensure(bones.len() + skin.len() < 262144, "too many joints")?;
                bones.extend(skin);
            }
            // Keep glTF linear factors exact unless the guest changed them.
            if let Some(a) = &n.asset {
                if let Some(mat) = a.model.materials.get(a.model.nodes[n.part].material as usize) {
                    let c = mat.color[..3].try_into().unwrap();
                    if p.color == hex(c) {
                        item.color = c
                    }
                    if p.secondary == hex(mat.emissive) {
                        item.secondary = mat.emissive
                    }
                }
            }
            records.push(item);
        }
        Ok(Input { records, bones })
    }
    fn list(&mut self, input: Input, target: u32, srgb: bool) -> R<List> {
        let settings = input.records[0].p;
        let projection = Matrix4 {
            elements: input.records[0].world,
        };
        let kind = input.records[1].kind;
        ensure(matches!(kind, PERSPECTIVE | ORTHOGRAPHIC), "invalid camera")?;
        let cam = Matrix4 {
            elements: input.records[1].world,
        };
        let eye = Vector3::ZERO.apply_matrix4(&cam);
        let mut external = HashMap::new();
        for item in &input.records {
            ensure(
                item.p.flags <= 255
                    && finite(&item.world)
                    && finite(&item.p.target)
                    && finite(&item.p.params)
                    && finite(&item.color)
                    && finite(&item.secondary),
                "invalid frame record",
            )?;
            for bits in item.sampling {
                if bits != 0 {
                    let sampling = decode_sampler(bits);
                    self.three
                        .samplers
                        .entry(sampling)
                        .or_insert_with(|| sampler(&self.device, sampling));
                }
            }
            for h in item.p.maps {
                if h != 0 && !external.contains_key(&h) {
                    let t = self.texture(h)?;
                    ensure(
                        h != target
                            && t.dimension() == w::TextureDimension::D2
                            && t.depth_or_array_layers() == 1
                            && t.sample_count() == 1
                            && t.usage().contains(U::TEXTURE_BINDING)
                            && t.format().sample_type(None, Some(self.device.features()))
                                == Some(w::TextureSampleType::Float { filterable: true }),
                        "expected filterable 2D texture distinct from the target",
                    )?;
                    external.insert(
                        h,
                        (
                            t.create_view(&Default::default()),
                            t.usage().contains(U::RENDER_ATTACHMENT),
                        ),
                    );
                }
            }
        }
        let gpu = self.three.gpu.as_ref().unwrap();
        let env = external.get(&settings.maps[0]).map(|(view, _)| view);
        let mut list = List {
            frame: Frame {
                camera: projection.multiply(&cam.invert()).elements,
                eye: four(eye.to_array(), u8::from(srgb) as f32),
                view: four(
                    vec3(cam.elements[8..11].try_into().unwrap()).normalize().to_array(),
                    u8::from(kind == ORTHOGRAPHIC) as f32,
                ),
                params: [0., 0., 0., if env.is_some() { settings.params[0] } else { 0. }],
                ..Default::default()
            },
            background: settings.color,
            draws: vec![],
            bones: vec![Matrix4::identity().elements],
            shadow: 1,
            env: env.unwrap_or(&gpu.white).clone(),
        };
        for item in &input.records[2..] {
            match item.kind {
                MESH => list.mesh(item, &self.three, &input.bones, &external, gpu)?,
                AMBIENT..=HEMISPHERE => list.light(
                    item,
                    vec3(item.world[12..15].try_into().unwrap()),
                    settings.flags & SHADOWS != 0,
                )?,
                _ => return Err("invalid frame item".into()),
            }
        }
        list.draws.sort_by(|a, b| {
            let transparent = |d: &Draw| d.instance.options[0] & TRANSPARENT != 0;
            transparent(a).cmp(&transparent(b)).then_with(|| {
                if transparent(a) {
                    b.depth.total_cmp(&a.depth)
                } else {
                    std::cmp::Ordering::Equal
                }
            })
        });
        Ok(list)
    }
    pub(super) fn three_encode(&mut self, scene: u32, camera: u32, encoder: u32, target: u32, keep: u32) -> R<u64> {
        let input = self.scene_input(scene, camera)?;
        self.encode_input(input, encoder, target, keep)
    }
    pub(super) fn three_snapshot(
        &mut self,
        g: &Guest,
        ptr: u32,
        count: u32,
        skin: u32,
        joints: u32,
        encoder: u32,
        target: u32,
        keep: u32,
    ) -> R<u64> {
        ensure(
            (2..=MAX_NODES + 2).contains(&(count as usize)) && joints < 262144,
            "excessive 3D frame",
        )?;
        let n = count as usize * size_of::<Snapshot>();
        let m = joints as usize * size_of::<Mat>();
        let _scratch = self.three.reserve((n + m) * 3)?;
        let records = g
            .bytes(ptr, n)?
            .as_chunks::<{ size_of::<Snapshot>() }>()
            .0
            .iter()
            .map(|chunk| bytemuck::pod_read_unaligned(chunk))
            .collect();
        let bones: Vec<Mat> = g
            .bytes(skin, m)?
            .as_chunks::<{ size_of::<Mat>() }>()
            .0
            .iter()
            .map(|chunk| bytemuck::pod_read_unaligned(chunk))
            .collect();
        ensure(bones.iter().all(|m| finite(m)), "invalid skin matrix")?;
        self.encode_input(Input { records, bones }, encoder, target, keep)
    }
    fn encode_input(&mut self, input: Input, encoder: u32, target: u32, keep: u32) -> R<u64> {
        let enc = encoder as u64;
        self.encoder(enc)?;
        let dst = self.texture(target)?;
        ensure(
            dst.usage().contains(U::RENDER_ATTACHMENT)
                && dst.dimension() == w::TextureDimension::D2
                && dst.depth_or_array_layers() == 1
                && dst.sample_count() == 1,
            "invalid Three.js render target",
        )?;
        let fmt = dst.format();
        self.three_prepare(fmt)?;
        let list = self.list(input, target, fmt != fmt.remove_srgb_suffix())?;
        let size = [dst.width(), dst.height(), list.shadow];
        if self.three.targets.as_ref().is_none_or(|t| t.size != size) {
            let bytes = Targets::bytes(size);
            self.hold(bytes)?;
            let before = self.reported_so_far();
            let targets = Targets::new(&self.device, size);
            if self.made(bytes, before) == 0 {
                return Err("Three.js depth allocation failed".into());
            }
            if let Some(old) = self.three.targets.replace(targets) {
                self.give(Targets::bytes(old.size))
            }
        }
        let bytes = (size_of::<Frame>()
            + size_of::<Mat>() * list.bones.len()
            + size_of::<Instance>() * list.draws.len().max(1)) as u64;
        self.hold(bytes)?;
        self.slot(enc)?.bytes += bytes;
        let targets = self.three.targets.as_ref().unwrap();
        let gpu = self.three.gpu.as_ref().unwrap();
        let d = &self.device;
        let mut instances = list.draws.iter().map(|draw| draw.instance).collect::<Vec<_>>();
        if instances.is_empty() {
            instances.push(Instance::default())
        }
        let frame = group(
            d,
            &gpu.frame,
            &[
                buffer(d, "camera", B::UNIFORM, bytemuck::bytes_of(&list.frame)).as_entire_binding(),
                buffer(d, "objects", B::STORAGE, bytemuck::cast_slice(&instances)).as_entire_binding(),
                buffer(d, "skeletons", B::STORAGE, bytemuck::cast_slice(&list.bones)).as_entire_binding(),
            ],
        );
        use w::BindingResource::{Sampler, TextureView as View};
        let light = group(
            d,
            &gpu.light,
            &[
                View(&targets.shadow),
                Sampler(&gpu.compare),
                View(&list.env),
                Sampler(&gpu.sampler),
            ],
        );
        // Equal adjacent geometry and texture bindings are one instanced draw.
        let mut batches = Vec::new();
        let mut start = 0;
        while start < list.draws.len() {
            let a = &list.draws[start];
            let mut end = start + 1;
            while let Some(b) = list.draws.get(end) {
                if !Arc::ptr_eq(&a.asset, &b.asset)
                    || a.mesh != b.mesh
                    || a.visible != b.visible
                    || (a.instance.options[0] ^ b.instance.options[0]) & (CAST | TRANSPARENT) != 0
                    || a.maps != b.maps
                    || a.samplers != b.samplers
                {
                    break;
                }
                end += 1
            }
            let [base, normal, rough, metal, emission, ao] = &a.maps;
            let maps = group(
                d,
                &gpu.material,
                &[
                    Sampler(&a.samplers[0]),
                    View(base),
                    View(normal),
                    View(rough),
                    View(metal),
                    View(emission),
                    View(ao),
                    Sampler(&a.samplers[1]),
                    Sampler(&a.samplers[2]),
                    Sampler(&a.samplers[3]),
                    Sampler(&a.samplers[4]),
                    Sampler(&a.samplers[5]),
                ],
            );
            batches.push((start as u32..end as u32, maps));
            start = end;
        }
        let view = dst.create_view(&w::TextureViewDescriptor {
            mip_level_count: Some(1),
            ..Default::default()
        });
        let [_, r, g, b] = list.background.to_be_bytes();
        let [r, g, b] = if fmt != fmt.remove_srgb_suffix() {
            rgb(list.background)
        } else {
            [r, g, b].map(|v| v as f32 / 255.)
        };
        let clear = w::Color {
            r: r.into(),
            g: g.into(),
            b: b.into(),
            a: 1.,
        };
        let attachments = [Some(w::RenderPassColorAttachment {
            view: &view,
            depth_slice: None,
            resolve_target: None,
            ops: w::Operations {
                load: if keep == 0 {
                    w::LoadOp::Clear(clear)
                } else {
                    w::LoadOp::Load
                },
                store: w::StoreOp::Store,
            },
        })];
        let depth = targets.depth.clone();
        let shadow = targets.shadow.clone();
        let shadow_pipeline = gpu.shadow.clone();
        let pipelines = [
            gpu.pipelines[&(fmt, false)].clone(),
            gpu.pipelines[&(fmt, true)].clone(),
        ];
        for sun in [true, false] {
            if sun && list.frame.params[1] == 0. {
                continue;
            }
            let mut pass = self.encoder(enc)?.begin_render_pass(&w::RenderPassDescriptor {
                label: Some(if sun { "Three shadow" } else { "Three scene" }),
                color_attachments: if sun { &[] } else { &attachments },
                depth_stencil_attachment: Some(w::RenderPassDepthStencilAttachment {
                    view: if sun { &shadow } else { &depth },
                    depth_ops: Some(w::Operations {
                        load: w::LoadOp::Clear(1.),
                        store: if sun { w::StoreOp::Store } else { w::StoreOp::Discard },
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            pass.set_bind_group(0, &frame, &[]);
            if !sun {
                pass.set_bind_group(2, &light, &[])
            }
            for (range, material) in &batches {
                let a = &list.draws[range.start as usize];
                let flags = a.instance.options[0];
                if if sun { flags & CAST == 0 } else { !a.visible } {
                    continue;
                }
                let mesh = &a.asset.meshes[a.mesh];
                pass.set_pipeline(if sun {
                    &shadow_pipeline
                } else {
                    &pipelines[usize::from(flags & TRANSPARENT != 0)]
                });
                pass.set_bind_group(1, material, &[]);
                pass.set_vertex_buffer(0, mesh.vertices.slice(..));
                pass.set_index_buffer(mesh.indices.slice(..), w::IndexFormat::Uint32);
                pass.draw_indexed(0..mesh.count, 0, range.clone());
            }
        }
        Ok(1)
    }
}
