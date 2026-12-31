//! SVG Vector Graphics Co-Processor. A drawing is triangles made once on
//! the CPU (`zeus_vector`), by the packer or from SVG the game hands over.
//! Each batch is drawn with instances into the game's own encoder: the
//! game owns submission, presentation and the clock.
use super::{Engine, Guest, Object, R, conv, spec};
use std::{collections::HashMap, ops::Range, sync::Arc};
use zeus_vector::{Mesh, Op, Part, Span, Vertex};
use wgpu::{BufferUsages as B, TextureFormat as F, TextureUsages as U, util::DeviceExt};

pub(super) mod render;
use render::{Geometry, Pipelines, Targets};

#[derive(Default)]
pub(super) struct State {
    gpu: Option<Pipelines>,
    targets: Option<Targets>,
}

pub(super) struct Scene {
    parts: Vec<Part>,
    spans: Vec<Span>,
    mesh: Geometry,
    simple: bool,
    packed: bool,
}

impl Engine {
    fn vector_pipelines(&mut self) -> &mut Pipelines {
        self.vectors.gpu.get_or_insert_with(|| Pipelines::new(&self.device, self.pipeline_cache.as_ref()))
    }

    pub(super) fn vector_prepare(&mut self, format: u32, flags: u64) -> R<u64> {
        let fmt = conv::format(format)?;
        if !render::supported(fmt) || flags & !0x108 != 0 {
            return Err("expected RGBA8 or BGRA8".into());
        }
        let samples = if flags & 8 != 0 { 1 } else { 4 };
        let device = self.device.clone();
        let cache = self.pipeline_cache.clone();
        let p = self.vector_pipelines();
        p.prepare(&device, fmt, samples, cache.as_ref());
        p.prepare(&device, F::Rgba8Unorm, samples, cache.as_ref());
        if flags & 0x100 != 0 {
            for srgb in [false, true] {
                p.sprite(&device, render::SpriteKey::new(fmt, samples, false, 0, srgb), cache.as_ref());
            }
        }
        Ok(1)
    }

    fn make_vector(&mut self, mesh: Mesh, packed: bool) -> R<(Arc<Scene>, u64)> {
        let bytes = Geometry::size(&mesh);
        self.hold(bytes)?;
        let before = self.reported_so_far();
        let d = self.device.clone();
        let geo = match Geometry::new(&d, &mesh, self.vector_pipelines()) {
            Ok(g) => g,
            Err(msg) => {
                self.give(bytes);
                return Err(msg);
            }
        };
        if self.made(bytes, before) == 0 {
            return Err("could not allocate SVG geometry".into());
        }
        let simple = mesh.parts.iter().all(|p| p.opacity == 1.) && mesh.spans.iter().all(|s| s.op == Op::Paint);
        Ok((Arc::new(Scene { parts: mesh.parts, spans: mesh.spans, mesh: geo, simple, packed }), bytes))
    }

    /// A drawing the packer compiled (`zeus_vector::Mesh::to_file`).
    pub(super) fn vector_mesh(&mut self, g: &Guest, ptr: u64, len: u64) -> R<u64> {
        if len > zeus_vector::ARTWORK_MAX as u64 {
            return Err("compiled drawing exceeds 64 MiB".into());
        }
        let mesh = Mesh::from_file(&g.bytes(ptr, len as usize)?)?;
        let (scene, bytes) = self.make_vector(mesh, true)?;
        Ok(self.insert_held(Object::Vector(scene), bytes))
    }

    pub(super) fn vector_scene(&mut self, h: u64) -> R<Arc<Scene>> {
        match self.object(h)? {
            Object::Vector(scene) => Ok(scene.clone()),
            _ => Err("expected an SVG scene".into()),
        }
    }

    pub(super) fn vector_parse(&mut self, g: &Guest, old: u64, ptr: u64, len: u64, diag: u64, capacity: u64) -> R<u64> {
        if capacity > 4096 {
            return Err("invalid SVG diagnostic capacity".into());
        }
        if capacity > 0 {
            g.put(diag, &vec![0; capacity as usize])?;
        }
        if old != 0 && self.vector_scene(old)?.packed {
            return Err("cannot replace a packed SVG".into());
        }
        let result = if len > zeus_vector::SOURCE_MAX as u64 {
            Err("SVG exceeds 2 MiB".into())
        } else {
            zeus_vector::compile(&g.bytes(ptr, len as usize)?)
        };
        let mesh = match result {
            Ok(m) => m,
            Err(why) => {
                if capacity > 1 {
                    let n = why.floor_char_boundary((capacity as usize - 1).min(why.len()));
                    g.put(diag, &why.as_bytes()[..n])?;
                }
                return Ok(0);
            }
        };
        let (scene, bytes) = self.make_vector(mesh, false)?;
        if old == 0 {
            return Ok(self.insert_held(Object::Vector(scene), bytes));
        }
        // Commands already recorded retain their old buffers through wgpu.
        let slot = self.slot(old)?;
        slot.object = Some(Object::Vector(scene));
        let previous = std::mem::replace(&mut slot.bytes, bytes);
        self.give(previous);
        Ok(old)
    }

    pub(super) fn vector_part(&mut self, g: &Guest, h: u64, ptr: u64, len: u64) -> R<u64> {
        let name = name(g, ptr, len)?;
        Ok(self.vector_scene(h)?.parts.iter().position(|p| p.name == name).map_or(0, |n| n as u64 + 1))
    }

    pub(super) fn vector_release(&mut self, h: u64) -> R<u64> {
        self.vector_scene(h)?;
        self.release(h)?;
        Ok(1)
    }

    pub(super) fn vector_encode(&mut self, g: &Guest, enc: u64, target: u64, ptr: u64, len: u64) -> R<u64> {
        if !(40..=spec::VECTOR_BATCH as u64).contains(&len) || len % 4 != 0 {
            return Err("bad vector list length".into());
        }
        self.encoder(enc)?;
        let dst = self.texture(target)?;
        if !render::supported(dst.format())
            || dst.sample_count() != 1
            || dst.dimension() != wgpu::TextureDimension::D2
            || dst.depth_or_array_layers() != 1
            || !dst.usage().contains(U::RENDER_ATTACHMENT)
        {
            return Err("vectors need a single-sample RGBA8/BGRA8 2D render attachment".into());
        }
        let bytes = g.bytes(ptr, len as usize)?;
        let mut words = Words(&bytes);
        let style = Style::decode(&mut words)?;
        let frame = Frame::decode(self, &mut words, &style, target)?;
        self.render_vectors(enc, &dst, &style, frame)?;
        Ok(1)
    }
}

fn name(g: &Guest, ptr: u64, len: u64) -> R<String> {
    if !(1..=255).contains(&len) {
        return Err("invalid SVG name length".into());
    }
    String::from_utf8(g.bytes(ptr, len as usize)?).map_err(|_| "invalid UTF-8 SVG name".into())
}

struct Words<'a>(&'a [u8]);
impl<'a> Words<'a> {
    fn take(&mut self, n: usize) -> R<&'a [u8]> {
        let (part, rest) = self.0.split_at_checked(n * 4).ok_or("short vector command")?;
        self.0 = rest;
        Ok(part)
    }
    fn word(&mut self) -> R<u32> {
        Ok(u32::from_le_bytes(self.take(1)?.try_into().unwrap()))
    }
    fn number(&mut self, min: f32, max: f32) -> R<f32> {
        let v = f32::from_bits(self.word()?);
        if !(min..=max).contains(&v) {
            return Err("invalid vector parameter".into());
        }
        Ok(v)
    }
    fn xy(&mut self) -> R<[f32; 2]> {
        Ok([self.number(-1e6, 1e6)?, self.number(-1e6, 1e6)?])
    }
    fn transform(&mut self) -> R<Instance> {
        let [a, b] = self.xy()?;
        let [c, d] = self.xy()?;
        let offset = self.xy()?;
        Ok(Instance { basis: [a, b, c, d], offset, tint: self.word()?.to_be_bytes().map(|v| v as f32 / 255.), settings: [0.; 4] })
    }
}

struct Style {
    clear: u32,
    flags: u32,
    settings: [f32; 4],
    width: f32,
    jitter: f32,
    seed: u32,
    decay: f32,
    bloom: f32,
}
impl Style {
    fn decode(b: &mut Words) -> R<Self> {
        let clear = b.word()?;
        let flags = b.word()?;
        if flags & !0x3f != 0 {
            return Err("unknown vector flags".into());
        }
        let seed = b.word()?;
        let width = b.number(0.01, 64.)?;
        let intensity = b.number(0., 16.)?;
        let decay = b.number(0., 1.)?;
        let bloom = b.number(0., 8.)?;
        let jitter = b.number(0., 16.)?;
        let falloff = b.number(0., 16.)?;
        if b.word()? != 0 {
            return Err("reserved field in vector style".into());
        }
        Ok(Self {
            clear,
            flags,
            seed,
            width,
            decay,
            bloom,
            jitter,
            settings: [intensity, (flags & 1) as f32, (flags >> 4) as f32, falloff],
        })
    }
    fn effects(&self) -> bool {
        self.decay > 0. || self.bloom > 0.
    }
    fn load(&self) -> bool {
        self.flags & 2 != 0
    }
    /// One sample a pixel, drawn straight into the target.
    fn aliased(&self) -> bool {
        self.flags & 8 != 0
    }
    fn instance(&self) -> Instance {
        let random = |n: u32| {
            let x = self.seed.wrapping_add(n).wrapping_mul(0x9e3779b9);
            let x = (x ^ (x >> 16)).wrapping_mul(0x85ebca6b);
            (x as f32 / (u32::MAX as f32) * 2. - 1.) * self.jitter
        };
        Instance { offset: [random(13), random(51)], settings: self.settings, ..Instance::IDENTITY }
    }
}

#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct Instance {
    basis: [f32; 4],
    offset: [f32; 2],
    tint: [f32; 4],
    settings: [f32; 4],
}
impl Instance {
    const IDENTITY: Self = Self { basis: [1., 0., 0., 1.], offset: [0., 0.], tint: [1.; 4], settings: [0.; 4] };
    fn concat(self, other: Self) -> R<Self> {
        let [a, b, c, d] = self.basis;
        let [e, f, g, h] = other.basis;
        let [x, y] = other.offset;
        let basis = [a * e + c * f, b * e + d * f, a * g + c * h, b * g + d * h];
        let offset = [a * x + c * y + self.offset[0], b * x + d * y + self.offset[1]];
        if basis.iter().chain(&offset).any(|v| v.abs() > 1e8 || !v.is_finite()) {
            return Err("vector transform out of range".into());
        }
        Ok(Self { basis, offset, tint: std::array::from_fn(|i| self.tint[i] * other.tint[i]), settings: self.settings })
    }
}

struct Draw {
    scene: Option<Arc<Scene>>,
    indices: Range<u32>,
    instances: Range<u32>,
    op: Op,
    /// Sprites in place of triangles: their texture in the frame, and flags.
    sprite: Option<(u32, u32)>,
}

/// A texture of the game's that sprites of this batch show.
struct Source {
    view: wgpu::TextureView,
    sampler: usize,
    srgb: bool,
}

#[derive(Default)]
struct Frame {
    draws: Vec<Draw>,
    layers: Vec<Vec<Draw>>,
    instances: Vec<Instance>,
    dynamic: Mesh,
    clip: bool,
    work: u64,
    sources: Vec<Source>,
    known: HashMap<(u32, u32), u32>,
}

impl Frame {
    fn push(&mut self, scene: Option<Arc<Scene>>, indices: Range<u32>, inst: Instance, op: Op) -> R<()> {
        if indices.is_empty() && op == Op::Paint {
            return Ok(());
        }
        self.work += indices.len() as u64;
        if self.work > 24_000_000 || self.instances.len() >= 65536 {
            return Err("too much vector work".into());
        }
        self.clip |= op != Op::Paint;
        let i = self.instances.len() as u32;
        if op == Op::Paint
            && let Some(last) = self.draws.last_mut()
            && last.op == op
            && last.sprite.is_none()
        {
            if last.scene.is_none() && scene.is_none() && last.indices.end == indices.start {
                last.indices.end = indices.end;
                return Ok(());
            }
            if let (Some(old), Some(new)) = (&last.scene, &scene)
                && Arc::ptr_eq(old, new)
                && last.indices == indices
            {
                self.instances.push(inst);
                last.instances.end += 1;
                return Ok(());
            }
        }
        self.instances.push(inst);
        self.draws.push(Draw { scene, indices, instances: i..i + 1, op, sprite: None });
        Ok(())
    }

    /// The game's texture as sprites read it, once a batch.
    fn source(&mut self, e: &mut Engine, h: u32, flags: u32, target: u64) -> R<u32> {
        if let Some(i) = self.known.get(&(h, flags & 3)) {
            return Ok(*i);
        }
        let t = e.texture(h)?;
        let format = t.format();
        if u64::from(h) == target
            || t.dimension() != wgpu::TextureDimension::D2
            || t.depth_or_array_layers() != 1
            || t.sample_count() != 1
            || !t.usage().contains(U::TEXTURE_BINDING)
            || format.sample_type(None, Some(e.device.features())) != Some(wgpu::TextureSampleType::Float { filterable: true })
        {
            return Err("sprites need a single-sample 2D colour texture that can be bound and filtered, other than the target".into());
        }
        let i = self.sources.len() as u32;
        self.sources.push(Source {
            view: t.create_view(&Default::default()),
            sampler: (flags & 3) as usize,
            srgb: format != format.remove_srgb_suffix(),
        });
        self.known.insert((h, flags & 3), i);
        Ok(i)
    }

    fn sprites(&mut self, source: u32, flags: u32, list: &[u8], root: &Instance) -> R<()> {
        let (all, _) = list.as_chunks::<44>();
        let start = self.instances.len();
        self.work += all.len() as u64 * 6;
        if self.work > 24_000_000 || start + all.len() > 65536 {
            return Err("too much vector work".into());
        }
        if all.is_empty() {
            return Ok(());
        }
        for s in all {
            let v: [f32; 10] = std::array::from_fn(|i| f32::from_le_bytes(s[i * 4..i * 4 + 4].try_into().unwrap()));
            // Not a number fails this too.
            if !v.iter().all(|x| x.abs() <= 1e6) {
                return Err("invalid sprite".into());
            }
            self.instances.push(Instance {
                basis: [v[0], v[1], v[2], v[3]],
                offset: [v[4] + root.offset[0], v[5] + root.offset[1]],
                tint: [s[43], s[42], s[41], s[40]].map(|c| c as f32 / 255.),
                settings: [v[6], v[7], v[8], v[9]],
            });
        }
        let (start, end) = (start as u32, self.instances.len() as u32);
        let sprite = Some((source, flags & 0x34));
        if let Some(last) = self.draws.last_mut()
            && last.sprite == sprite
        {
            last.instances.end = end;
        } else {
            self.draws.push(Draw { scene: None, indices: 0..0, instances: start..end, op: Op::Paint, sprite });
        }
        Ok(())
    }

    fn decode(e: &mut Engine, b: &mut Words, style: &Style, target: u64) -> R<Self> {
        let mut f = Self::default();
        let root = style.instance();
        let mut overrides = HashMap::new();
        let mut editing = None;
        let mut visits = 0usize;
        while !b.0.is_empty() {
            let cmd = b.word()?;
            if editing.is_some() && !matches!(cmd, spec::VECTOR_OVERRIDE | spec::VECTOR_DRAW) {
                return Err("part overrides must precede their draw".into());
            }
            match cmd {
                spec::VECTOR_OVERRIDE => {
                    let h = b.word()?;
                    let part = b.word()?;
                    if *editing.get_or_insert(h) != h || part == 0 || part as usize > e.vector_scene(h.into())?.parts.len() {
                        return Err("invalid vector part".into());
                    }
                    overrides.insert(part, b.transform()?);
                }
                spec::VECTOR_DRAW => {
                    let h = b.word()?;
                    if editing.take().is_some_and(|v| v != h) {
                        return Err("part and scene mismatch".into());
                    }
                    let scene = e.vector_scene(h.into())?;
                    let inst = root.concat(b.transform()?)?;
                    if scene.simple && overrides.is_empty() {
                        f.push(Some(scene.clone()), 0..scene.mesh.count, inst, Op::Paint)?;
                    } else {
                        visits += scene.parts.len() + scene.spans.len();
                        if visits > 262144 {
                            return Err("too many SVG parts in frame".into());
                        }
                        let mut parts = vec![inst];
                        for (i, part) in scene.parts.iter().enumerate() {
                            let mut child = parts[part.parent as usize];
                            if let Some(change) = overrides.get(&(i as u32 + 1)) {
                                child = child.concat(*change)?;
                            }
                            parts.push(child);
                        }
                        // Split isolated groups out of the main pass. Reverse
                        // traversal renders each child before its parent.
                        let mut stack = Vec::new();
                        for s in &scene.spans {
                            match s.op {
                                Op::Layer => {
                                    let i = f.layers.len();
                                    if i >= 16 {
                                        return Err("too many isolated SVG groups".into());
                                    }
                                    let alpha = scene.parts[s.part as usize - 1].opacity;
                                    f.push(
                                        None,
                                        i as u32..i as u32,
                                        Instance { basis: [alpha, 0., 0., 0.], ..Instance::IDENTITY },
                                        Op::Layer,
                                    )?;
                                    f.layers.push(std::mem::take(&mut f.draws));
                                    stack.push(i);
                                }
                                Op::End => {
                                    let i = stack.pop().ok_or("unbalanced SVG group")?;
                                    std::mem::swap(&mut f.draws, &mut f.layers[i]);
                                }
                                _ => f.push(Some(scene.clone()), s.start..s.end, parts[s.part as usize], s.op)?,
                            }
                        }
                        overrides.clear();
                    }
                }
                spec::VECTOR_LINE | spec::VECTOR_PATH => {
                    let start = f.dynamic.indices.len() as u32;
                    let rgba = b.word()?;
                    let width = b.number(0., 4096.)? * style.width;
                    if cmd == spec::VECTOR_LINE {
                        f.dynamic.line(b.xy()?, b.xy()?, width, rgba)?;
                    } else {
                        let even = b.word()? != 0;
                        let len = b.word()? as usize;
                        if len > 65536 {
                            return Err("path too long".into());
                        }
                        let words = b.take(len)?.as_chunks::<4>().0.iter().map(|w| u32::from_le_bytes(*w)).collect::<Vec<_>>();
                        f.dynamic.path(&words, rgba, width, even)?;
                    }
                    f.push(None, start..f.dynamic.indices.len() as u32, root, Op::Paint)?;
                }
                spec::VECTOR_SPRITES => {
                    let h = b.word()?;
                    let flags = b.word()?;
                    let count = b.word()? as usize;
                    if flags & !0x37 != 0 || count > 65536 {
                        return Err("invalid sprite list".into());
                    }
                    let list = b.take(count * 11)?;
                    let source = f.source(e, h, flags, target)?;
                    f.sprites(source, flags, list, &root)?;
                }
                _ => return Err("unknown vector command".into()),
            }
        }
        if editing.is_some() {
            return Err("missing vector draw".into());
        }
        Ok(f)
    }
}
