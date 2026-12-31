//! The Three.js device's in-memory model, geometry and animation.
pub use threers;
use threers::{core::BufferGeometry, math::Vector3};
mod pose;
pub use pose::Pose;
mod import;
pub use import::{Source, load, texture};
mod transfer;

pub type Result<T> = std::result::Result<T, String>;
pub const MAX_BYTES: usize = 128 << 20;
pub const MAX_NODES: usize = 8192;
pub const DEPTH: usize = 64;
pub const NONE: u32 = u32::MAX;
pub const MAX_VERTICES: usize = 1_000_000;
pub const MAX_INDICES: usize = 3_000_000;

#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub color: [f32; 4],
    pub joints: [u32; 4],
    pub weights: [f32; 4],
}

#[derive(Default)]
pub struct Geometry {
    pub attributes: u32,
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Wrap {
    Repeat,
    Clamp,
    Mirror,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Sampling {
    pub wrap: [Wrap; 2],
    pub linear_mag: bool,
    pub linear_min: bool,
    // None disables mipmaps, otherwise nearest or linear level selection.
    pub linear_mip: Option<bool>,
}
impl Default for Sampling {
    fn default() -> Self {
        Self {
            wrap: [Wrap::Repeat; 2],
            linear_mag: true,
            linear_min: true,
            linear_mip: Some(true),
        }
    }
}
pub struct Image {
    pub sampling: Sampling,
    pub width: u32,
    pub height: u32,
    pub srgb: bool,
    pub pixels: Vec<u8>,
}
#[derive(Clone, Copy)]
pub struct Material {
    pub color: [f32; 4],
    pub emissive: [f32; 3],
    pub metalness: f32,
    pub roughness: f32,
    pub cutoff: f32,
    pub normal_scale: f32,
    pub ao_intensity: f32,
    pub basic: bool,
    pub transparent: bool,
    pub double_sided: bool,
    /// Base, normal, roughness, metalness, emissive and occlusion.
    pub maps: [u32; 6],
}
impl Default for Material {
    fn default() -> Self {
        Self {
            color: [1.; 4],
            emissive: [0.; 3],
            metalness: 0.,
            roughness: 1.,
            cutoff: 0.,
            normal_scale: 1.,
            ao_intensity: 1.,
            basic: false,
            transparent: false,
            double_sided: false,
            maps: [NONE; 6],
        }
    }
}
pub struct Node {
    pub kind: u32,
    pub name: String,
    pub parent: u32,
    pub transform: [f32; 16],
    pub geometry: u32,
    pub material: u32,
    pub skin: u32,
}
pub struct Skin {
    pub bones: Vec<(u32, [f32; 16])>,
}
pub struct Track {
    pub node: u32,
    pub channel: u8,
    pub interpolation: u8,
    pub times: Vec<f32>,
    pub values: Vec<f32>,
}
pub struct Clip {
    pub name: String,
    pub tracks: Vec<Track>,
}
#[derive(Default)]
pub struct Model {
    pub geometry: Vec<Geometry>,
    pub materials: Vec<Material>,
    pub material_names: Vec<String>,
    pub images: Vec<Image>,
    pub nodes: Vec<Node>,
    pub skins: Vec<Skin>,
    pub clips: Vec<Clip>,
}
fn check(ok: bool, why: &str) -> Result<()> {
    if ok { Ok(()) } else { Err(why.into()) }
}
pub fn finite(xs: &[f32]) -> bool {
    xs.iter().all(|x| x.abs() <= 1e12)
}
impl Geometry {
    pub fn from_buffer(b: &BufferGeometry) -> Result<Self> {
        let get = |name: &str| b.get_attribute(name);
        let n = get("position").ok_or("mesh has no positions")?.count();
        check(n > 0 && n <= MAX_VERTICES, "invalid vertex count")?;
        check(
            b.index.as_ref().is_none_or(|indices| indices.len() <= MAX_INDICES),
            "too many triangle indices",
        )?;
        // Preserve the original attribute layout for the JavaScript geometry.
        // Native vertices always have generated normals, RGBA and indices.
        let mut attributes = u32::from(b.index.is_some()) << 5;
        attributes |= u32::from(get("color").is_some_and(|a| a.item_size == 3)) << 6;
        for (bit, name) in ["normal", "uv", "color", "skinIndex", "skinWeight"].iter().enumerate() {
            attributes |= u32::from(get(name).is_some()) << bit;
        }
        let mut out = Self {
            attributes,
            vertices: Vec::with_capacity(n),
            indices: b.index.clone().unwrap_or_else(|| (0..n as u32).collect()),
        };
        for i in 0..n {
            let mut v = Vertex {
                position: [0.; 3],
                normal: [0.; 3],
                uv: [0.; 2],
                color: [1.; 4],
                joints: [0; 4],
                weights: [0.; 4],
            };
            let read = |name: &str, dst: &mut [f32]| -> Result<()> {
                if let Some(a) = get(name) {
                    check(
                        (a.item_size == dst.len() || (name == "color" && a.item_size == 3)) && a.count() == n,
                        "bad mesh attribute",
                    )?;
                    dst[..a.item_size].copy_from_slice(&a.array[i * a.item_size..(i + 1) * a.item_size]);
                }
                Ok(())
            };
            read("position", &mut v.position)?;
            read("normal", &mut v.normal)?;
            read("uv", &mut v.uv)?;
            read("color", &mut v.color)?;
            read("skinWeight", &mut v.weights)?;
            let mut joints = [0.; 4];
            read("skinIndex", &mut joints)?;
            check(joints.iter().all(|x| *x >= 0. && x.fract() == 0.), "bad joint index")?;
            v.joints = joints.map(|x| x as u32);
            out.vertices.push(v);
        }
        out.check()?;
        if get("normal").is_none() {
            out.normals()
        }
        Ok(out)
    }
    fn normals(&mut self) {
        let mut ns = vec![Vector3::ZERO; self.vertices.len()];
        for tri in self.indices.as_chunks::<3>().0 {
            let [a, b, c] = std::array::from_fn(|i| {
                let [x, y, z] = self.vertices[tri[i] as usize].position;
                Vector3::new(x, y, z)
            });
            let normal = (b - a).cross(c - a);
            for &i in tri {
                ns[i as usize] = ns[i as usize] + normal;
            }
        }
        for (v, n) in self.vertices.iter_mut().zip(ns) {
            v.normal = n.normalize().to_array()
        }
    }
    pub fn check(&self) -> Result<()> {
        check(
            (1..=MAX_VERTICES).contains(&self.vertices.len())
                && (1..=MAX_INDICES).contains(&self.indices.len())
                && self.indices.len().is_multiple_of(3)
                && self.indices.iter().all(|&i| (i as usize) < self.vertices.len()),
            "bad triangle indices",
        )?;
        check(
            self.vertices.iter().all(|v| {
                finite(&v.position)
                    && finite(&v.normal)
                    && finite(&v.uv)
                    && finite(&v.color)
                    && v.weights.iter().all(|x| (0.0..=1.).contains(x))
            }),
            "invalid vertex",
        )
    }
    pub fn primitive(kind: u32, args: [f32; 5]) -> Result<Self> {
        use std::f32::consts::TAU;
        use threers::geometries::*;
        let [a, b, c, d, e] = args;
        check(args.iter().all(|x| (0.0..=1e6).contains(x)), "invalid primitive")?;
        let segments = |v: f32, min: usize| (v as usize).clamp(min, 256);
        let geo = match kind {
            1 => BoxGeometry::new(a, b, c),
            2 => PlaneGeometry::new(a, b),
            3 => SphereGeometry::new(a, segments(b, 3), segments(c, 2)),
            4 => CylinderGeometry::new(a, b, c, segments(d, 3), segments(e, 1), false, 0., TAU),
            5 => ConeGeometry::new(a, b, segments(c, 3), segments(d, 1), false, 0., TAU),
            6 => TorusGeometry::new(a, b, segments(c, 3), segments(d, 3), TAU),
            _ => return Err("unknown primitive".into()),
        };
        Self::from_buffer(&geo)
    }
}

impl Model {
    pub fn single(g: Geometry) -> Self {
        Self {
            geometry: vec![g],
            materials: vec![Material::default()],
            nodes: vec![Node {
                kind: 3,
                name: String::new(),
                parent: NONE,
                transform: threers::math::Matrix4::identity().elements,
                geometry: 0,
                material: 0,
                skin: NONE,
            }],
            ..Default::default()
        }
    }
    pub fn check(&self) -> Result<()> {
        let valid = |i: u32, n: usize| (i as usize) < n;
        check(
            (1..=MAX_NODES).contains(&self.nodes.len())
                && (1..=MAX_NODES).contains(&self.geometry.len())
                && self.materials.len() <= MAX_NODES
                && self.images.len() <= 1024
                && self.clips.len() <= 256
                && self.skins.len() <= 1024,
            "invalid model counts",
        )?;
        for image in &self.images {
            let (w, h) = (image.width, image.height);
            check(
                (1..=7680).contains(&w)
                    && (1..=7680).contains(&h)
                    && image.pixels.len()
                        == (0..=w.max(h).ilog2())
                            .map(|l| ((w >> l).max(1) * (h >> l).max(1) * 4) as usize)
                            .sum::<usize>(),
                "bad model texture",
            )?;
        }
        for m in &self.materials {
            check(
                finite(&m.color)
                    && finite(&m.emissive)
                    && finite(&[m.normal_scale])
                    && (0.0..=1.).contains(&m.ao_intensity)
                    && [m.roughness, m.metalness, m.cutoff]
                        .iter()
                        .all(|x| (0.0..=1.).contains(x))
                    && m.maps.iter().all(|&i| i == NONE || valid(i, self.images.len())),
                "bad material",
            )?;
        }
        for s in &self.skins {
            check(
                (1..=128).contains(&s.bones.len())
                    && s.bones.iter().all(|(i, m)| valid(*i, self.nodes.len()) && finite(m)),
                "invalid skeleton (maximum 128 joints)",
            )?;
        }
        let mut joint_counts = Vec::new();
        let mut weighted = Vec::new();
        for g in &self.geometry {
            g.check()?;
            weighted.push(
                g.vertices
                    .iter()
                    .all(|v| (v.weights.iter().sum::<f32>() - 1.).abs() < 0.005),
            );
            joint_counts.push(
                g.vertices
                    .iter()
                    .map(|v| *v.joints.iter().max().unwrap())
                    .max()
                    .unwrap(),
            );
        }
        let mut depth = Vec::new();
        let mut palettes = 0;
        for (i, n) in self.nodes.iter().enumerate() {
            check(
                n.name.len() <= 1024
                    && !n.name.contains('\0')
                    && finite(&n.transform)
                    && (n.parent == NONE || valid(n.parent, i)),
                "invalid model hierarchy",
            )?;
            check(
                [0, 4, 8]
                    .iter()
                    .all(|&k| n.transform[k..k + 3].iter().any(|v| v.abs() > 1e-20)),
                "degenerate node transform",
            )?;
            let d = if n.parent == NONE {
                1usize
            } else {
                depth[n.parent as usize] + 1
            };
            depth.push(d);
            check(d <= DEPTH, "model hierarchy too deep")?;
            if n.geometry != NONE {
                check(
                    valid(n.geometry, self.geometry.len()) && valid(n.material, self.materials.len()),
                    "missing geometry or material",
                )?;
                if n.skin != NONE {
                    let s = self.skins.get(n.skin as usize).ok_or("bad skeleton")?;
                    check(
                        weighted[n.geometry as usize] && valid(joint_counts[n.geometry as usize], s.bones.len()),
                        "invalid vertex weights or joint",
                    )?;
                    palettes += s.bones.len();
                }
            } else {
                check(n.skin == NONE, "missing skinned geometry")?
            }
        }
        check(palettes <= 65536, "too many skin matrices")?;
        let mut total = 0;
        for clip in &self.clips {
            total += clip.tracks.len();
            check(
                total <= 32768 && clip.name.len() <= 1024 && !clip.name.contains('\0') && !clip.tracks.is_empty(),
                "bad animation clip",
            )?;
            for t in &clip.tracks {
                let size = if t.channel == 1 { 4 } else { 3 };
                check(
                    valid(t.node, self.nodes.len())
                        && t.channel <= 2
                        && t.interpolation <= 2
                        && !t.times.is_empty()
                        && finite(&t.times)
                        && t.times[0] >= 0.
                        && t.times.windows(2).all(|w| w[0] < w[1])
                        && finite(&t.values)
                        && t.values.len() == t.times.len() * size * if t.interpolation == 2 { 3 } else { 1 },
                    "invalid animation track",
                )?;
            }
        }
        Ok(())
    }
    pub fn gpu_bytes(&self) -> u64 {
        self.geometry
            .iter()
            .map(|g| (g.vertices.len() * size_of::<Vertex>() + g.indices.len() * 4) as u64)
            .sum::<u64>()
            + self.images.iter().map(|i| i.pixels.len() as u64).sum::<u64>()
    }
}
