//! Retained Three.js graph. The native arena owns parent links. The caller
//! holds references and may drop a child as soon as it has been attached.
use super::{Engine, Guest, PAGE, R, SharedBudget};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use zeus_three::{
    DEPTH, Geometry, MAX_NODES, Model, NONE, Pose, Vertex, finite,
    threers::{
        core::{BufferAttribute, BufferGeometry, Object3D, ObjectArena, ObjectId},
        math::{Box3, Euler, EulerOrder, Matrix4, Quaternion, Vector3},
    },
};
mod render;
use render::{Gpu, Mesh, Targets};

#[derive(Default)]
pub(super) struct State {
    ram: Option<Arc<Ram>>,
    arena: ObjectArena,
    objects: HashMap<u32, Node>,
    handles: HashMap<ObjectId, u32>,
    next: u32,
    gpu: Option<Gpu>,
    samplers: HashMap<zeus_three::Sampling, wgpu::Sampler>,
    targets: Option<Targets>,
}

// Nodes and shared model data usually occupy fractions of a Wasm page.
// Charge aggregate pages, including on discrete GPUs, until the last owner drops.
struct Ram {
    budget: Arc<dyn SharedBudget>,
    used: Mutex<u64>,
}
struct Reservation(Option<Arc<Ram>>, u64);
impl Drop for Reservation {
    fn drop(&mut self) {
        if let Some(r) = &self.0 {
            let mut used = r.used.lock().unwrap();
            let before = used.div_ceil(PAGE);
            *used -= self.1;
            r.budget.give(before - used.div_ceil(PAGE));
        }
    }
}
impl State {
    pub(super) fn share_budget(&mut self, budget: Arc<dyn SharedBudget>) {
        self.ram = Some(Arc::new(Ram {
            budget,
            used: Mutex::new(0),
        }));
    }
    fn reserve(&self, n: usize) -> R<Reservation> {
        let mut held = Reservation(self.ram.clone(), 0);
        held.grow(n)?;
        Ok(held)
    }
}
impl Reservation {
    fn grow(&mut self, n: usize) -> R<()> {
        let bytes = n as u64;
        if let Some(r) = &self.0 {
            let mut used = r.used.lock().unwrap();
            let pages = (*used + bytes).div_ceil(PAGE) - used.div_ceil(PAGE);
            if !r.budget.take(pages) {
                return Err("Three.js RAM budget exhausted".into());
            }
            *used += bytes;
        }
        self.1 += bytes;
        Ok(())
    }
}

struct Asset {
    model: Model,
    meshes: Vec<Mesh>,
    textures: Vec<(wgpu::TextureView, wgpu::Sampler)>,
    bytes: u64,
    _memory: Reservation,
    pose_bytes: usize,
}
struct Node {
    object: ObjectId,
    kind: u32,
    refs: u32,
    data: Props,
    asset: Option<Arc<Asset>>,
    pose: Option<Pose>,
    _memory: Reservation,
}
/// Same all-32-bit layout as ZeusThreeProperties. Flags, colours, texture
/// handles, TRS, target and type-specific parameters. Snapshot before use.
#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct Props {
    id: u32,
    flags: u32,
    color: u32,
    secondary: u32,
    maps: [u32; 6],
    position: [f32; 3],
    rotation: [f32; 3],
    scale: [f32; 3],
    quaternion: [f32; 4],
    target: [f32; 3],
    params: [f32; 8],
}
const VISIBLE: u32 = 1;
const CAST: u32 = 2;

const BASIC: u32 = 8;
const TRANSPARENT: u32 = 16;
const DOUBLE: u32 = 32;
const QUAT: u32 = 64;
const SHADOWS: u32 = 128;
const SCENE: u32 = 1;

const MESH: u32 = 3;
const PERSPECTIVE: u32 = 4;
const ORTHOGRAPHIC: u32 = 5;
const AMBIENT: u32 = 6;
const DIRECTIONAL: u32 = 7;

const HEMISPHERE: u32 = 10;
fn vec3([x, y, z]: [f32; 3]) -> Vector3 {
    Vector3::new(x, y, z)
}
fn ensure(ok: bool, why: &str) -> R<()> {
    if ok { Ok(()) } else { Err(why.into()) }
}
impl State {
    fn get(&self, h: u32) -> R<&Node> {
        self.objects.get(&h).ok_or_else(|| "stale Three.js handle".into())
    }
    fn insert(&mut self, kind: u32, asset: Option<Arc<Asset>>) -> R<u32> {
        ensure(
            self.objects.len() < MAX_NODES && (SCENE..=HEMISPHERE).contains(&kind),
            "invalid or excessive Three.js nodes",
        )?;
        let memory = self.reserve(4096 + asset.as_ref().map_or(0, |a| a.pose_bytes))?;
        let pose = asset
            .as_ref()
            .filter(|a| a.pose_bytes != 0)
            .map(|a| Pose::new(&a.model))
            .transpose()?;
        // Never recycle an ID within a cartridge. Exhaustion refuses creation.
        self.next = self.next.checked_add(1).ok_or("Three.js handle space exhausted")?;
        let id = self.next;
        let object = self.arena.insert(Object3D::group());
        self.handles.insert(object, id);
        let data = Props {
            id,
            flags: VISIBLE,
            color: 0xffffff,
            scale: [1.; 3],
            quaternion: [0., 0., 0., 1.],
            params: [1., 0., 1., 0., 0., 0., 0., 0.],
            ..Default::default()
        };
        self.objects.insert(
            id,
            Node {
                object,
                kind,
                refs: 1,
                data,
                asset,
                pose,
                _memory: memory,
            },
        );
        Ok(id)
    }
    fn destroy_unowned(&mut self, id: u32) -> u64 {
        let n = &self.objects[&id];
        if n.refs != 0 || self.arena.nodes[n.object].parent.is_some() {
            return 0;
        }
        let n = self.objects.remove(&id).unwrap();
        let children = self.arena.nodes[n.object].children.clone();
        self.handles.remove(&n.object);
        self.arena.delete(n.object);
        let mut freed = 0;
        for c in children {
            freed += self.destroy_unowned(self.handles[&c])
        }
        if let Some(asset) = n.asset.and_then(Arc::into_inner) {
            freed += asset.bytes
        }
        freed
    }
    fn add(&mut self, parent: u32, child: u32) -> R<()> {
        let p = self.get(parent)?.object;
        let c = self.get(child)?.object;
        let mut up = Some(p);
        let mut depth = 0;
        while let Some(a) = up {
            ensure(a != c, "cycle in Three.js scene")?;
            up = self.arena.nodes[a].parent;
            depth += 1;
        }
        let mut stack = vec![(c, depth + 1)];
        while let Some((o, d)) = stack.pop() {
            ensure(d <= DEPTH, "Three.js hierarchy too deep")?;
            stack.extend(self.arena.nodes[o].children.iter().map(|&a| (a, d + 1)));
        }
        self.arena.add_child(p, c);
        Ok(())
    }
    fn update(&mut self, bytes: &[u8]) -> R<()> {
        let data: Vec<Props> = bytes
            .as_chunks::<{ size_of::<Props>() }>()
            .0
            .iter()
            .map(|bytes| bytemuck::pod_read_unaligned(bytes))
            .collect();
        for p in &data {
            self.get(p.id)?;
            ensure(
                p.flags <= 255
                    && finite(&p.position)
                    && finite(&p.rotation)
                    && finite(&p.scale)
                    && finite(&p.quaternion)
                    && finite(&p.target)
                    && finite(&p.params),
                "invalid Three.js property",
            )?;
        }
        for mut p in data {
            let n = self.objects.get_mut(&p.id).unwrap();
            let o = &mut self.arena.nodes[n.object];
            o.visible = p.flags & VISIBLE != 0;
            o.position = vec3(p.position);
            o.scale = vec3(p.scale);
            let [x, y, z, w] = p.quaternion;
            let [a, b, c] = p.rotation;
            o.quaternion = if p.flags & QUAT != 0 {
                // Preserve the exact component edits observed by the guest.
                Quaternion::new(x, y, z, w)
            } else {
                Quaternion::from_euler_xyz(a, b, c)
            };
            if p.flags & QUAT != 0 {
                let r = Euler::from_quaternion(o.quaternion, EulerOrder::XYZ);
                p.rotation = [r.x, r.y, r.z];
            } else {
                let q = o.quaternion;
                p.quaternion = [q.x, q.y, q.z, q.w];
            }
            n.data = p;
        }
        Ok(())
    }
    // A skinned point is a convex combination of transformed positions.
    // The union of the joint boxes bounds it without keeping CPU vertices.
    fn bounds(&mut self, id: u32) -> R<Box3> {
        let root = self.get(id)?.object;
        self.refresh(root);
        let mut objects = Vec::new();
        self.arena.traverse(root, &mut |i, _| objects.push(self.handles[&i]));
        let mut bounds = Box3::empty();
        let mut visits = 0;
        for id in objects {
            let n = self.get(id)?;
            let Some(a) = &n.asset else { continue };
            let world = self.arena.nodes[n.object].matrix_world;
            visits += a.model.nodes.len();
            ensure(visits <= 131072, "too many Three.js nodes in bounds query")?;
            for (index, node) in a.model.nodes.iter().enumerate() {
                if node.geometry == NONE {
                    continue;
                }
                let mesh = &a.meshes[node.geometry as usize];
                if node.skin != NONE {
                    let pose = n.pose.as_ref().ok_or("missing pose")?;
                    let skin = &a.model.skins[node.skin as usize];
                    visits += skin.bones.len();
                    ensure(visits <= 393216, "too many Three.js joints in bounds query")?;
                    for (b, m) in mesh.joint_bounds.iter().zip(pose.palette(skin)) {
                        if !b.is_empty() {
                            bounds = bounds.union(&b.apply_matrix4(&world.multiply(&m)))
                        }
                    }
                } else {
                    let m = n
                        .pose
                        .as_ref()
                        .map_or(world, |p| world.multiply(&p.matrix(index as u32)));
                    bounds = bounds.union(&mesh.bounds.apply_matrix4(&m));
                }
            }
        }
        Ok(bounds)
    }
    fn refresh(&mut self, id: ObjectId) {
        let mut root = id;
        while let Some(p) = self.arena.nodes[root].parent {
            root = p
        }
        self.arena.update_world_matrices(root, Matrix4::identity());
    }
}

impl Engine {
    fn three_upload(&mut self, mut model: Model, imported: bool) -> R<u64> {
        let bytes = model.gpu_bytes();
        let keys: usize = model
            .clips
            .iter()
            .flat_map(|c| &c.tracks)
            .map(|t| 4096 + 8 * (t.times.len() + t.values.len()))
            .sum();
        let pose_bytes = if imported {
            model.nodes.len() * 4096 + keys + 4096
        } else {
            0
        };
        let memory = self.three.reserve(
            4096 + pose_bytes
                + model.materials.capacity() * size_of::<zeus_three::Material>()
                + model
                    .skins
                    .iter()
                    .map(|s| 32 + s.bones.capacity() * size_of::<(u32, [f32; 16])>())
                    .sum::<usize>()
                + model.images.len() * 128
                + model.geometry.len() * 256
                + model
                    .geometry
                    .iter()
                    .filter(|g| g.vertices.iter().any(|v| v.weights != [0.; 4]))
                    .count()
                    * 4096,
        )?;
        self.hold(bytes)?;
        let before = self.reported_so_far();
        let meshes = model.geometry.iter().map(|g| Mesh::new(&self.device, g)).collect();
        let textures = model
            .images
            .iter()
            .map(|i| {
                let sampler = self
                    .three
                    .samplers
                    .entry(i.sampling)
                    .or_insert_with(|| render::sampler(&self.device, i.sampling));
                (render::upload(&self.device, &self.queue, i), sampler.clone())
            })
            .collect();
        if self.made(bytes, before) == 0 {
            return Err("Three.js GPU upload failed".into());
        }
        // Mesh and image bytes now live solely on the device.
        model.geometry = Vec::new();
        model.images = Vec::new();
        let asset = Asset {
            model,
            meshes,
            textures,
            bytes,
            _memory: memory,
            pose_bytes,
        };
        match self.three.insert(MESH, Some(Arc::new(asset))) {
            Ok(id) => Ok(id.into()),
            Err(e) => {
                self.give(bytes);
                Err(e)
            }
        }
    }
    /// Retain scratch pages through upload without locking the GPU during parsing.
    pub fn three_decode_budget(&self) -> impl FnMut(usize) -> bool + use<> {
        let mut held = Reservation(self.three.ram.clone(), 0);
        move |n| held.grow(n).is_ok()
    }
    /// Called after CPU decoding on the asset worker.
    pub fn three_model(&mut self, model: Model) -> R<u64> {
        self.three_upload(model, true)
    }
    pub(super) fn three_call(&mut self, g: &Guest, args: &[u64]) -> R<u64> {
        let word = |i: usize| -> R<u32> {
            args.get(i)
                .and_then(|v| u32::try_from(*v).ok())
                .ok_or("invalid Three.js argument".into())
        };
        let op = word(0)?;
        let h = word(1)?;
        match op {
            1 => {
                ensure(h != MESH, "mesh requires geometry")?;
                Ok(self.three.insert(h, None)?.into())
            }
            2 => {
                let a = [2, 3, 4, 5, 6].map(|i| word(i).map(f32::from_bits));
                let [x, y, z, w, v] = a;
                let args = [x?, y?, z?, w?, v?];
                let segments = |v: f32| (v as usize).clamp(3, 256) + 2;
                let vertices = match h {
                    3 => segments(args[1]) * segments(args[2]),
                    4 => segments(args[3]) * (segments(args[4]) + 6),
                    5 => segments(args[2]) * (segments(args[3]) + 6),
                    6 => segments(args[2]) * segments(args[3]),
                    _ => 24,
                };
                let _scratch = self.three.reserve(vertices * 192)?;
                let geo = Geometry::primitive(h, args)?;
                self.three_upload(Model::single(geo), false)
            }
            3 => {
                let (count, indices) = (word(2)? as usize, word(4)? as usize);
                ensure(
                    (1..=zeus_three::MAX_VERTICES).contains(&count)
                        && indices <= zeus_three::MAX_INDICES
                        && h != 0
                        && (indices == 0 || word(3)? != 0),
                    "invalid or excessive geometry",
                )?;
                let _memory = self.three.reserve(count * 160 + indices * 8)?;
                let mut geo = BufferGeometry::new();
                for (name, ptr, size) in [
                    ("position", h, 3),
                    ("normal", word(5)?, 3),
                    ("uv", word(6)?, 2),
                    ("color", word(7)?, 4),
                ] {
                    if ptr != 0 {
                        let data = g
                            .bytes(ptr, count * size * 4)?
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .map(|v| f32::from_le_bytes(*v))
                            .collect();
                        geo.set_attribute(name, BufferAttribute::new(data, size));
                    }
                }
                if indices != 0 {
                    geo.set_index(
                        g.bytes(word(3)?, indices * 4)?
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .map(|v| u32::from_le_bytes(*v))
                            .collect(),
                    );
                }
                self.three_upload(Model::single(Geometry::from_buffer(&geo)?), false)
            }
            4 => {
                let n = self.three.get(h)?;
                let (kind, asset, mut data) = (n.kind, n.asset.clone(), n.data);
                let id = self.three.insert(kind, asset)?;
                data.id = id;
                self.three.update(bytemuck::bytes_of(&data))?;
                Ok(id.into())
            }
            5 => {
                let n = self.three.objects.get_mut(&h).ok_or("bad Three.js reference")?;
                n.refs = n.refs.checked_add(1).ok_or("too many references")?;
                Ok(h.into())
            }
            6 => {
                let n = self.three.objects.get_mut(&h).ok_or("bad Three.js release")?;
                n.refs = n.refs.checked_sub(1).ok_or("no Three.js reference")?;
                let freed = self.three.destroy_unowned(h);
                self.give(freed);
                Ok(1)
            }
            7 => {
                self.three.add(h, word(2)?)?;
                Ok(1)
            }
            8 => {
                let child = word(2)?;
                let c = self.three.get(child)?.object;
                if self.three.arena.nodes[c].parent == Some(self.three.get(h)?.object) {
                    self.three.arena.remove_child(c);
                    let freed = self.three.destroy_unowned(child);
                    self.give(freed);
                }
                Ok(1)
            }
            9 => {
                let count = word(2)? as usize;
                ensure(count <= MAX_NODES, "excessive Three.js batch")?;
                self.three.update(&g.bytes(h, count * size_of::<Props>())?)?;
                Ok(1)
            }
            10 => {
                g.put(word(2)?, bytemuck::bytes_of(&self.three.get(h)?.data))?;
                Ok(1)
            }
            11 => {
                let n = self.three.get(h)?;
                let o = &self.three.arena.nodes[n.object];
                let id = match word(2)? {
                    NONE => o.parent,
                    i => o.children.get(i as usize).copied(),
                };
                Ok(id.map_or(0, |i| self.three.handles[&i].into()))
            }
            12 => {
                let id = self.three.get(h)?.object;
                self.three.refresh(id);
                let m = self.three.arena.nodes[id].matrix_world;
                g.put(word(2)?, bytemuck::bytes_of(&m.elements))?;
                Ok(1)
            }
            13 => {
                let n = self.three.objects.get_mut(&h).ok_or("missing animation root")?;
                n.pose.as_mut().ok_or("no model")?.animate(
                    word(2)?,
                    word(3)?,
                    word(4)?,
                    f64::from_bits(*args.get(5).ok_or("missing time")?),
                )?;
                Ok(1)
            }
            14 => {
                let model = &self.three.get(h)?.asset.as_ref().ok_or("missing model")?.model;
                let i = word(2)?;
                if i == NONE {
                    return Ok(model.clips.len() as u64);
                }
                let name = &model.clips.get(i as usize).ok_or("bad clip")?.name;
                let capacity = word(4)? as usize;
                if capacity > 0 {
                    let mut out = name.as_bytes()[..name.len().min(capacity - 1)].to_vec();
                    out.push(0);
                    g.put(word(3)?, &out)?
                }
                Ok(name.len() as u64 + 1)
            }
            15 => {
                self.three_prepare(super::conv::format(h)?)?;
                Ok(1)
            }
            16 => self.three_encode(h, word(2)?, word(3)?, word(4)?, word(5)?),
            17 => {
                let n = self.three.get(h)?;
                ensure(word(3)? <= 1024, "model node name too long")?;
                let name = g.bytes(word(2)?, word(3)? as usize)?;
                let model = &n.asset.as_ref().ok_or("missing model")?.model;
                let Some(i) = model.nodes.iter().position(|n| n.name.as_bytes() == name) else {
                    return Ok(0);
                };
                let object = n.object;
                let local = n.pose.as_ref().ok_or("missing pose")?.matrix(i as u32);
                self.three.refresh(object);
                let world = self.three.arena.nodes[object].matrix_world.multiply(&local);
                g.put(word(4)?, bytemuck::bytes_of(&world.elements))?;
                Ok(1)
            }
            18 => {
                let bounds = self.three.bounds(h)?;
                g.put(
                    word(2)?,
                    bytemuck::bytes_of(&[bounds.min.to_array(), bounds.max.to_array()]),
                )?;
                Ok(1)
            }
            19 => {
                let xyz = [word(2)?, word(3)?, word(4)?].map(f32::from_bits);
                ensure(finite(&xyz), "invalid lookAt target")?;
                let node = self.three.get(h)?;
                let (id, kind) = (node.object, node.kind);
                self.three.refresh(id);
                let object = &self.three.arena.nodes[id];
                let eye = Vector3::ZERO.apply_matrix4(&object.matrix_world);
                let target = vec3(xyz);
                // Cameras and lights look down -Z, other objects down +Z.
                let (from, to) = if kind >= PERSPECTIVE {
                    (eye, target)
                } else {
                    (target, eye)
                };
                let mut q = Quaternion::from_rotation_matrix(&Matrix4::target_look_at(from, to, object.up));
                if let Some(parent) = object.parent {
                    let rotation = self.three.arena.nodes[parent].matrix_world.extract_rotation();
                    q = Quaternion::from_rotation_matrix(&rotation).invert().multiply(q);
                }
                let values = [q.x, q.y, q.z, q.w];
                ensure(finite(&values), "invalid lookAt rotation")?;
                g.put(word(5)?, bytemuck::bytes_of(&values))?;
                let p = &mut self.three.objects.get_mut(&h).unwrap().data;
                p.quaternion = values;
                let r = Euler::from_quaternion(q, EulerOrder::XYZ);
                p.rotation = [r.x, r.y, r.z];
                p.flags |= QUAT;
                self.three.arena.nodes[id].quaternion = q;
                Ok(1)
            }
            20 => {
                // One refresh per distinct root for a batch of world matrices.
                let count = word(2)? as usize;
                ensure(count <= MAX_NODES, "excessive world matrix count")?;
                let handles = g.bytes(h, 4 * count)?;
                let mut roots = std::collections::HashSet::new();
                let mut matrices = Vec::with_capacity(count);
                for bytes in handles.as_chunks::<4>().0 {
                    let id = self.three.get(u32::from_le_bytes(*bytes))?.object;
                    let mut root = id;
                    while let Some(p) = self.three.arena.nodes[root].parent {
                        root = p
                    }
                    if roots.insert(root) {
                        self.three.refresh(root)
                    }
                    matrices.push(self.three.arena.nodes[id].matrix_world.elements);
                }
                g.put(word(3)?, bytemuck::cast_slice(&matrices))?;
                Ok(1)
            }
            _ => Err("unknown Three.js operation".into()),
        }
    }
}
