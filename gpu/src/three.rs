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
    retired: Vec<u32>,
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
    textures: Vec<(u32, wgpu::Sampler)>,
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
    part: usize,
    rig: Arc<[u32]>,
    replacement: Option<(Arc<Asset>, usize)>,
    _memory: Reservation,
}
impl Node {
    fn geometry(&self) -> R<(&Arc<Asset>, usize)> {
        if let Some((asset, index)) = &self.replacement {
            return Ok((asset, *index));
        }
        let asset = self.asset.as_ref().ok_or("mesh has no geometry")?;
        let index = asset.model.nodes[self.part].geometry as usize;
        ensure(index < asset.meshes.len(), "invalid mesh")?;
        Ok((asset, index))
    }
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
// The six WGPUTexture fields in the public structure are pointer-sized.
// Device handles themselves always fit in a u32.
impl Props {
    fn read(g: &Guest, addr: u64, count: usize, wide: bool) -> R<Vec<u8>> {
        if !wide {
            return g.bytes(addr, count * size_of::<Self>());
        }
        let bytes = g.bytes(addr, count * 160)?;
        let mut out = Vec::with_capacity(count * size_of::<Self>());
        for record in bytes.chunks_exact(160) {
            out.extend_from_slice(&record[..16]);
            for map in record[16..64].chunks_exact(8) {
                ensure(map[4..] == [0; 4], "invalid wide texture handle")?;
                out.extend_from_slice(&map[..4]);
            }
            out.extend_from_slice(&record[64..]);
        }
        Ok(out)
    }
    fn write(g: &Guest, addr: u64, values: &[Self], wide: bool) -> R<()> {
        if !wide {
            return g.put(addr, bytemuck::cast_slice(values));
        }
        let mut out = Vec::with_capacity(values.len() * 160);
        for p in values {
            let bytes = bytemuck::bytes_of(p);
            out.extend_from_slice(&bytes[..16]);
            for map in p.maps {
                out.extend_from_slice(&u64::from(map).to_le_bytes());
            }
            out.extend_from_slice(&bytes[40..]);
        }
        g.put(addr, &out)
    }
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
const SKINNED: u32 = 12;
const OBJECT: u32 = 13;
fn hex(color: [f32; 3]) -> u32 {
    let [r, g, b] = color.map(|c| {
        let s = if c <= 0.0031308 {
            12.92 * c
        } else {
            1.055 * c.powf(1. / 2.4) - 0.055
        };
        (255. * s).round() as u8
    });
    u32::from_be_bytes([0, r, g, b])
}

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
            self.objects.len() < MAX_NODES && (SCENE..=OBJECT).contains(&kind),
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
                part: 0,
                rig: Arc::default(),
                replacement: None,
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
        if let Some((asset, _)) = n.replacement {
            freed += self.retire(asset);
        }
        if let Some(asset) = n.asset {
            freed += self.retire(asset);
        }
        freed
    }
    fn retire(&mut self, asset: Arc<Asset>) -> u64 {
        if let Some(asset) = Arc::into_inner(asset) {
            self.retired.extend(asset.textures.iter().map(|(id, _)| *id));
            asset.bytes
        } else {
            0
        }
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
    fn instantiate(&mut self, asset: &Arc<Asset>) -> R<u32> {
        let model = &asset.model;
        ensure(
            self.objects.len() + model.nodes.len() <= MAX_NODES,
            "too many live Three.js nodes",
        )?;
        let mut ids = Vec::with_capacity(model.nodes.len());
        let result = (|| {
            for (i, part) in model.nodes.iter().enumerate() {
                let id = self.insert(part.kind, (i == 0).then(|| asset.clone()))?;
                ids.push(id);
                let n = self.objects.get_mut(&id).unwrap();
                n.asset = Some(asset.clone());
                n.part = i;
                let mut p = n.data;
                let (pos, q, scale) = Matrix4 {
                    elements: part.transform,
                }
                .decompose();
                p.flags |= QUAT;
                p.position = pos.to_array();
                p.quaternion = [q.x, q.y, q.z, q.w];
                p.scale = scale.to_array();
                if part.geometry != NONE {
                    let mat = &model.materials[part.material as usize];
                    p.color = hex(mat.color[..3].try_into().unwrap());
                    p.secondary = hex(mat.emissive);
                    p.flags |= u32::from(mat.basic) * BASIC
                        | u32::from(mat.transparent) * TRANSPARENT
                        | u32::from(mat.double_sided) * DOUBLE;
                    p.params[..6].copy_from_slice(&[
                        mat.color[3],
                        mat.metalness,
                        mat.roughness,
                        mat.cutoff,
                        mat.normal_scale,
                        mat.ao_intensity,
                    ]);
                    p.maps = mat
                        .maps
                        .map(|index| asset.textures.get(index as usize).map_or(0, |v| v.0));
                }
                self.update(bytemuck::bytes_of(&p))?;
                if i != 0 {
                    self.add(ids[part.parent as usize], id)?;
                    self.objects.get_mut(&id).unwrap().refs = 0;
                }
            }
            Ok(ids[0])
        })();
        if result.is_err() {
            for id in ids.into_iter().rev() {
                self.objects.get_mut(&id).unwrap().refs = 0;
                self.destroy_unowned(id);
            }
        } else {
            let rig: Arc<[u32]> = ids.into();
            for &id in rig.iter() {
                self.objects.get_mut(&id).unwrap().rig = rig.clone();
            }
        }
        result
    }

    fn animate(&mut self, root: u32, op: u32, clip: u32, other: u32, value: f64) -> R<()> {
        let n = self.get(root)?;
        let rig = n.rig.clone();
        let mut pose = self
            .objects
            .get_mut(&root)
            .unwrap()
            .pose
            .take()
            .ok_or("missing animation mixer")?;
        for (i, id) in rig.iter().enumerate() {
            if let Some(n) = self.objects.get(id) {
                pose.set_local(i, &self.arena.nodes[n.object]);
            }
        }
        let result = pose.animate(op, clip, other, value);
        if result.is_ok() {
            for (i, id) in rig.iter().enumerate() {
                let Some(n) = self.objects.get_mut(id) else { continue };
                let src = pose.local(i);
                let dst = &mut self.arena.nodes[n.object];
                dst.position = src.position;
                dst.scale = src.scale;
                dst.quaternion = src.quaternion;
                let q = src.quaternion;
                let r = Euler::from_quaternion(q, EulerOrder::XYZ);
                n.data.position = src.position.to_array();
                n.data.scale = src.scale.to_array();
                n.data.quaternion = [q.x, q.y, q.z, q.w];
                n.data.rotation = [r.x, r.y, r.z];
                n.data.flags |= QUAT;
            }
        }
        self.objects.get_mut(&root).unwrap().pose = Some(pose);
        result
    }
    fn skin(&self, n: &Node) -> R<Vec<[f32; 16]>> {
        if n.kind != SKINNED {
            return Ok(Vec::new());
        }
        let a = n.asset.as_ref().ok_or("missing skinned geometry")?;
        let skin = a
            .model
            .skins
            .get(a.model.nodes[n.part].skin as usize)
            .ok_or("invalid skeleton")?;
        skin.bones
            .iter()
            .map(|&(bone, inverse)| {
                let id = self.get(n.rig[bone as usize])?.object;
                let world = self.arena.nodes[id].matrix_world;
                Ok(world.multiply(&Matrix4 { elements: inverse }).elements)
            })
            .collect()
    }
    // Joint boxes already include the world transforms of the live bones.
    fn bounds(&mut self, id: u32) -> R<Box3> {
        let root = self.get(id)?.object;
        self.refresh(root);
        let mut objects = Vec::new();
        self.arena.traverse(root, &mut |i, _| objects.push(self.handles[&i]));
        let mut bounds = Box3::empty();
        for id in objects {
            let n = self.get(id)?;
            if !matches!(n.kind, MESH | SKINNED) {
                continue;
            }
            let (asset, index) = n.geometry()?;
            let mesh = &asset.meshes[index];
            if n.kind == SKINNED {
                for (b, m) in mesh.joint_bounds.iter().zip(self.skin(n)?) {
                    if !b.is_empty() {
                        bounds = bounds.union(&b.apply_matrix4(&Matrix4 { elements: m }));
                    }
                }
            } else {
                bounds = bounds.union(&mesh.bounds.apply_matrix4(&self.arena.nodes[n.object].matrix_world));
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
        let mut textures = Vec::with_capacity(model.images.len());
        let mut geometry_bytes = bytes;
        for i in &model.images {
            let sampler = self
                .three
                .samplers
                .entry(i.sampling)
                .or_insert_with(|| render::sampler(&self.device, i.sampling))
                .clone();
            let tex = render::upload(&self.device, &self.queue, i);
            let size = i.pixels.len() as u64;
            let handle = self.insert_held(super::Object::Texture(tex), size);
            geometry_bytes -= size;
            textures.push((handle as u32, sampler));
        }
        if self.made(geometry_bytes, before) == 0 {
            for (id, _) in textures {
                let _ = self.release(id.into());
            }
            return Err("Three.js GPU upload failed".into());
        }
        // Mesh and image bytes now live solely on the device.
        model.geometry = Vec::new();
        model.images = Vec::new();
        let asset = Arc::new(Asset {
            model,
            meshes,
            textures,
            bytes: geometry_bytes,
            _memory: memory,
            pose_bytes,
        });
        let result = if imported {
            self.three.instantiate(&asset)
        } else {
            self.three.insert(MESH, Some(asset.clone()))
        };
        if result.is_err() {
            for (id, _) in &asset.textures {
                let _ = self.release((*id).into());
            }
            self.give(geometry_bytes);
        }
        result.map(u64::from)
    }
    pub fn three_image(&mut self, image: zeus_three::Image) -> R<u64> {
        let bytes = image.pixels.len() as u64;
        self.hold(bytes)?;
        let before = self.reported_so_far();
        let texture = render::upload(&self.device, &self.queue, &image);
        ensure(self.made(bytes, before) != 0, "texture upload failed")?;
        Ok(self.insert_held(super::Object::Texture(texture), bytes))
    }
    fn refund_three(&mut self, freed: u64) {
        self.give(freed);
        for id in std::mem::take(&mut self.three.retired) {
            let _ = self.release(id.into());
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
    pub(super) fn three_call(&mut self, g: &Guest, args: &[u64], wide: bool) -> R<u64> {
        let word = |i: usize| -> R<u32> {
            args.get(i)
                .and_then(|v| u32::try_from(*v).ok())
                .ok_or("invalid Three.js argument".into())
        };
        let op = word(0)?;
        let ptr = |i: usize| -> R<u64> {
            if wide {
                args.get(i).copied().ok_or("missing Three.js pointer".into())
            } else {
                word(i).map(u64::from)
            }
        };
        let h = if matches!(op, 3 | 9 | 20 | 23) { 0 } else { word(1)? };
        match op {
            1 => {
                ensure(h != MESH && h != SKINNED, "mesh requires geometry")?;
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
                        && ptr(1)? != 0
                        && (indices == 0 || ptr(3)? != 0),
                    "invalid or excessive geometry",
                )?;
                let _memory = self.three.reserve(count * 160 + indices * 8)?;
                let mut geo = BufferGeometry::new();
                for (name, ptr, size) in [
                    ("position", ptr(1)?, 3),
                    ("normal", ptr(5)?, 3),
                    ("uv", ptr(6)?, 2),
                    ("color", ptr(7)?, 4),
                    ("skinIndex", if args.len() > 8 { ptr(8)? } else { 0 }, 4),
                    ("skinWeight", if args.len() > 9 { ptr(9)? } else { 0 }, 4),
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
                        g.bytes(ptr(3)?, indices * 4)?
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .map(|v| u32::from_le_bytes(*v))
                            .collect(),
                    );
                }
                let geometry = Geometry::from_buffer(&geo)?;
                ensure(
                    geometry.vertices.iter().all(|v| v.joints.iter().all(|j| *j < 128)),
                    "invalid joint index",
                )?;
                self.three_upload(Model::single(geometry), false)
            }
            4 => {
                let n = self.three.get(h)?;
                let (kind, asset, mut data) = (n.kind, n.asset.clone(), n.data);
                let (part, rig, replacement) = (n.part, n.rig.clone(), n.replacement.clone());
                let id = self.three.insert(kind, None)?;
                let dst = self.three.objects.get_mut(&id).unwrap();
                dst.asset = asset;
                dst.part = part;
                dst.rig = rig;
                dst.replacement = replacement;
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
                self.refund_three(freed);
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
                    self.refund_three(freed);
                }
                Ok(1)
            }
            9 => {
                let count = word(2)? as usize;
                ensure(count <= MAX_NODES, "excessive Three.js batch")?;
                self.three.update(&Props::read(g, ptr(1)?, count, wide)?)?;
                Ok(1)
            }
            10 => {
                Props::write(g, ptr(2)?, &[self.three.get(h)?.data], wide)?;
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
                g.put(ptr(2)?, bytemuck::bytes_of(&m.elements))?;
                Ok(1)
            }
            13 => {
                self.three.animate(
                    h,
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
                    g.put(ptr(3)?, &out)?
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
                let name = g.bytes(ptr(2)?, word(3)? as usize)?;
                let model = &n.asset.as_ref().ok_or("missing model")?.model;
                let Some(i) = model.nodes.iter().position(|n| n.name.as_bytes() == name) else {
                    return Ok(0);
                };
                let object = self.three.get(*n.rig.get(i).ok_or("not a model")?)?.object;
                self.three.refresh(object);
                let world = self.three.arena.nodes[object].matrix_world;
                g.put(ptr(4)?, bytemuck::bytes_of(&world.elements))?;
                Ok(1)
            }
            18 => {
                let bounds = self.three.bounds(h)?;
                g.put(
                    ptr(2)?,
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
                let (from, to) = if (PERSPECTIVE..=HEMISPHERE).contains(&kind) {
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
                g.put(ptr(5)?, bytemuck::bytes_of(&values))?;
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
                let handles = g.bytes(ptr(1)?, 4 * count)?;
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
                g.put(ptr(3)?, bytemuck::cast_slice(&matrices))?;
                Ok(1)
            }
            21 => {
                let n = self.three.get(h)?;
                if word(2)? == 0 {
                    return Ok(n.kind.into());
                }
                let Some(a) = &n.asset else { return Ok(0) };
                let part = &a.model.nodes[n.part];
                match word(2)? {
                    1 | 4 => {
                        let name = if word(2)? == 1 {
                            &part.name
                        } else {
                            let Some(s) = a.model.material_names.get(part.material as usize) else {
                                return Ok(0);
                            };
                            s
                        };
                        let capacity = word(4)? as usize;
                        if capacity > 0 {
                            let mut bytes = name.as_bytes()[..name.len().min(capacity - 1)].to_vec();
                            bytes.push(0);
                            g.put(ptr(3)?, &bytes)?;
                        }
                        Ok(name.len() as u64 + 1)
                    }
                    2 => Ok(part.material.into()),
                    3 => {
                        let Some(s) = a.model.skins.get(part.skin as usize) else {
                            return Ok(0);
                        };
                        let Some((bone, _)) = s.bones.get(word(3)? as usize) else {
                            return Ok(0);
                        };
                        let id = n.rig[*bone as usize];
                        Ok(if self.three.objects.contains_key(&id) {
                            id.into()
                        } else {
                            0
                        })
                    }
                    _ => Err("invalid model metadata".into()),
                }
            }
            22 => self.three_snapshot(g, h, word(2)?, word(3)?, word(4)?, word(5)?, word(6)?, word(7)?),
            23 => {
                let count = word(2)? as usize;
                ensure(count <= MAX_NODES, "excessive Three.js batch")?;
                let ids = g.bytes(ptr(1)?, 4 * count)?;
                let mut out = Vec::with_capacity(count);
                for id in ids.as_chunks::<4>().0 {
                    out.push(self.three.get(u32::from_le_bytes(*id))?.data);
                }
                Props::write(g, ptr(3)?, &out, wide)?;
                Ok(1)
            }
            24 => {
                let source = word(2)?;
                let dst = self.three.get(h)?;
                ensure(matches!(dst.kind, MESH | SKINNED), "expected a mesh")?;
                let (asset, index) = self.three.get(source)?.geometry()?;
                if dst.kind == SKINNED {
                    let mesh = &asset.meshes[index];
                    ensure(
                        mesh.weighted && mesh.joints as usize <= self.three.skin(dst)?.len(),
                        "incompatible skin geometry",
                    )?;
                }
                let value = (asset.clone(), index);
                let node = self.three.objects.get_mut(&h).unwrap();
                if let Some((old, _)) = node.replacement.replace(value) {
                    let freed = self.three.retire(old);
                    self.refund_three(freed);
                }
                Ok(1)
            }
            _ => Err("unknown Three.js operation".into()),
        }
    }
}
