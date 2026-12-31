//! The shared Three.js r188 subset. Names here follow Three.js.
//! An Object3D owns a native reference. Children live as long as their parent
//! or any Rust reference, and a detached subtree can be added again.
#![allow(non_snake_case, non_upper_case_globals)]
use crate::{Error, Promise, Result, gpu, sys::*};
use std::{
    cell::{Cell, RefCell},
    ops::Deref,
    ptr::null_mut,
    rc::{Rc, Weak},
};

pub const LoopOnce: u32 = ZEUS_THREE_ONCE;
pub const LoopRepeat: u32 = ZEUS_THREE_REPEAT;
pub const LoopPingPong: u32 = ZEUS_THREE_PING_PONG;
pub const FrontSide: u32 = 0;
pub const DoubleSide: u32 = 2;
pub type Texture = Rc<gpu::Texture>;
pub type Color = u32;

#[derive(Default, Clone)]
pub struct Vector2(Cell<[f32; 2]>);
impl Vector2 {
    pub fn new(x: f32, y: f32) -> Self {
        Self(Cell::new([x, y]))
    }
    pub fn set(&self, x: f32, y: f32) -> &Self {
        self.0.set([x, y]);
        self
    }
    pub fn toArray(&self) -> [f32; 2] {
        self.0.get()
    }
}
#[derive(Default, Clone)]
pub struct Vector3(Cell<[f32; 3]>);
impl Vector3 {
    pub fn new(x: f32, y: f32, z: f32) -> Self {
        Self(Cell::new([x, y, z]))
    }
    pub fn set(&self, x: f32, y: f32, z: f32) -> &Self {
        self.0.set([x, y, z]);
        self
    }
    pub fn setScalar(&self, v: f32) -> &Self {
        self.set(v, v, v)
    }
    pub fn toArray(&self) -> [f32; 3] {
        self.0.get()
    }
    pub fn add(&self, v: &Self) -> &Self {
        let a = self.toArray();
        let b = v.toArray();
        self.set(a[0] + b[0], a[1] + b[1], a[2] + b[2])
    }
    pub fn sub(&self, v: &Self) -> &Self {
        let a = self.toArray();
        let b = v.toArray();
        self.set(a[0] - b[0], a[1] - b[1], a[2] - b[2])
    }
    pub fn multiplyScalar(&self, s: f32) -> &Self {
        self.0.set(self.toArray().map(|v| v * s));
        self
    }
    pub fn dot(&self, v: &Self) -> f32 {
        self.toArray().iter().zip(v.toArray()).map(|(a, b)| a * b).sum()
    }
    pub fn length(&self) -> f32 {
        self.dot(self).sqrt()
    }
    pub fn normalize(&self) -> &Self {
        let n = self.length();
        if n > 0. {
            self.multiplyScalar(1. / n);
        }
        self
    }
    pub fn applyMatrix4(&self, m: &Matrix4) -> &Self {
        let [x, y, z] = self.toArray();
        let e = m.elements;
        let at = |i: usize| e[i] * x + e[i + 4] * y + e[i + 8] * z + e[i + 12];
        self.set(at(0) / at(3), at(1) / at(3), at(2) / at(3))
    }
}
pub type Euler = Vector3;
#[derive(Clone, Copy, PartialEq)]
pub struct Quaternion(pub [f32; 4]);
impl Default for Quaternion {
    fn default() -> Self {
        Self([0., 0., 0., 1.])
    }
}
impl Quaternion {
    pub fn set(&mut self, x: f32, y: f32, z: f32, w: f32) -> &mut Self {
        self.0 = [x, y, z, w];
        self
    }
    pub fn setFromAxisAngle(&mut self, v: &Vector3, angle: f32) -> &mut Self {
        let [x, y, z] = v.toArray();
        let (s, c) = (angle / 2.).sin_cos();
        self.set(x * s, y * s, z * s, c)
    }
}
#[derive(Clone, Copy)]
pub struct Matrix4 {
    pub elements: [f32; 16],
}
impl Default for Matrix4 {
    fn default() -> Self {
        Self {
            elements: [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.],
        }
    }
}
impl Matrix4 {
    pub fn multiply(&mut self, rhs: &Self) -> &mut Self {
        let a = self.elements;
        self.elements = std::array::from_fn(|i| (0..4).map(|j| a[i % 4 + j * 4] * rhs.elements[i / 4 * 4 + j]).sum());
        self
    }
}

// Both views update in the same operation, even for a write of the old
// component value. Only the last representation written drives the host.
#[derive(Clone, Copy)]
struct Rotation {
    angles: [f32; 3],
    q: Quaternion,
    use_quaternion: bool,
}
impl Rotation {
    fn commit(mut self, state: &Cell<Self>, quaternion: bool) {
        self.use_quaternion = quaternion;
        unsafe {
            if quaternion {
                zeusThreeEulerFromQuaternion(self.q.0.as_ptr(), self.angles.as_mut_ptr());
            } else {
                zeusThreeQuaternionFromEuler(self.angles.as_ptr(), self.q.0.as_mut_ptr());
            }
        }
        state.set(self)
    }
}
pub struct RotationComponent<const Q: bool>(Rc<Cell<Rotation>>, usize);
impl<const Q: bool> RotationComponent<Q> {
    pub fn get(&self) -> f32 {
        let r = self.0.get();
        if Q { r.q.0[self.1] } else { r.angles[self.1] }
    }
    pub fn set(&self, value: f32) {
        let mut r = self.0.get();
        if Q {
            r.q.0[self.1] = value
        } else {
            r.angles[self.1] = value
        }
        r.commit(&self.0, Q);
    }
}
pub struct ObjectEuler {
    state: Rc<Cell<Rotation>>,
    pub x: RotationComponent<false>,
    pub y: RotationComponent<false>,
    pub z: RotationComponent<false>,
}
impl ObjectEuler {
    fn new(state: Rc<Cell<Rotation>>) -> Self {
        let axis = |i| RotationComponent(state.clone(), i);
        Self {
            x: axis(0),
            y: axis(1),
            z: axis(2),
            state,
        }
    }
    pub fn set(&self, x: f32, y: f32, z: f32) -> &Self {
        let mut r = self.state.get();
        r.angles = [x, y, z];
        r.commit(&self.state, false);
        self
    }
    pub fn toArray(&self) -> [f32; 3] {
        self.state.get().angles
    }
}
pub struct ObjectQuaternion {
    state: Rc<Cell<Rotation>>,
    pub x: RotationComponent<true>,
    pub y: RotationComponent<true>,
    pub z: RotationComponent<true>,
    pub w: RotationComponent<true>,
}
impl ObjectQuaternion {
    fn new(state: Rc<Cell<Rotation>>) -> Self {
        let axis = |i| RotationComponent(state.clone(), i);
        Self {
            x: axis(0),
            y: axis(1),
            z: axis(2),
            w: axis(3),
            state,
        }
    }
    pub fn get(&self) -> Quaternion {
        self.state.get().q
    }
    pub fn set(&self, q: Quaternion) -> &Self {
        let mut r = self.state.get();
        r.q = q;
        r.commit(&self.state, true);
        self
    }
    pub fn setFromAxisAngle(&self, axis: &Vector3, angle: f32) -> &Self {
        self.set(*Quaternion::default().setFromAxisAngle(axis, angle))
    }
}

pub struct Node {
    id: ZeusThree,
    kind: u32,
    data: Cell<ZeusThreeProperties>,
    children: RefCell<Vec<Object3D>>,
    parent: RefCell<Weak<Node>>,
    maps: RefCell<[Option<Texture>; 6]>,
    material: RefCell<Option<Rc<RefCell<Material>>>>,
    pub skeleton: Skeleton,
    pub name: RefCell<String>,
    pub position: Vector3,
    pub scale: Vector3,
    pub rotation: ObjectEuler,
    pub quaternion: ObjectQuaternion,
    pub matrixWorld: Cell<Matrix4>,
    pub visible: Cell<bool>,
    pub castShadow: Cell<bool>,
    pub receiveShadow: Cell<bool>,
    light_target: Option<Object3D>,
}
impl Drop for Node {
    fn drop(&mut self) {
        unsafe { zeusThreeRelease(self.id) }
    }
}
pub struct Object3D(Rc<Node>);
impl AsRef<Object3D> for Object3D {
    fn as_ref(&self) -> &Self {
        self
    }
}
impl Deref for Object3D {
    type Target = Node;
    fn deref(&self) -> &Node {
        &self.0
    }
}
fn check(ok: bool) -> Result<()> {
    if ok { Ok(()) } else { Err(Error(WEB_REFUSED)) }
}
impl Object3D {
    fn adopt(kind: u32, id: u32) -> Result<Self> {
        let mut p = ZeusThreeProperties::default();
        check(id != 0 && unsafe { zeusThreeGet(id, &mut p) })?;
        let orientation = Rc::new(Cell::new(Rotation {
            angles: p.rotation,
            q: Quaternion(p.quaternion),
            use_quaternion: p.flags & ZEUS_THREE_QUATERNION != 0,
        }));
        Ok(Self(Rc::new(Node {
            id,
            kind,
            data: Cell::new(p),
            parent: RefCell::default(),
            children: RefCell::default(),
            maps: RefCell::default(),
            material: RefCell::default(),
            skeleton: Skeleton::default(),
            name: RefCell::default(),
            position: Vector3(Cell::new(p.position)),
            scale: Vector3(Cell::new(p.scale)),
            rotation: ObjectEuler::new(orientation.clone()),
            quaternion: ObjectQuaternion::new(orientation),
            matrixWorld: Cell::default(),
            visible: Cell::new(p.flags & ZEUS_THREE_VISIBLE != 0),
            castShadow: Cell::new(p.flags & ZEUS_THREE_CAST != 0),
            receiveShadow: Cell::new(p.flags & ZEUS_THREE_RECEIVE != 0),
            light_target: None,
        })))
    }
    fn create(kind: u32) -> Result<Self> {
        Self::adopt(kind, unsafe { zeusThreeCreate(kind) })
    }
    pub fn new() -> Result<Self> {
        Self::create(ZEUS_THREE_GROUP)
    }
    /// Share the same object without duplicating its scene graph.
    pub fn shared(&self) -> Self {
        Self(self.0.clone())
    }
    pub fn id(&self) -> u32 {
        self.id
    }
    pub fn parent(&self) -> Option<Self> {
        self.parent.borrow().upgrade().map(Self)
    }
    pub fn children(&self) -> Vec<Self> {
        self.children.borrow().iter().map(Self::shared).collect()
    }
    pub fn add(&self, child: &impl AsRef<Self>) -> &Self {
        let child = child.as_ref();
        if unsafe { zeusThreeAdd(self.id, child.id) } {
            if let Some(previous) = child.parent() {
                previous.children.borrow_mut().retain(|c| c.id != child.id)
            }
            child.parent.replace(Rc::downgrade(&self.0));
            self.children.borrow_mut().push(child.shared());
        }
        self
    }
    pub fn remove(&self, child: &impl AsRef<Self>) -> &Self {
        let child = child.as_ref();
        if child.parent().is_some_and(|p| p.id == self.id) && unsafe { zeusThreeRemove(self.id, child.id) } {
            child.parent.replace(Weak::new());
            self.children.borrow_mut().retain(|c| c.id != child.id);
        }
        self
    }
    fn visit(&self, f: &mut impl FnMut(&Self)) {
        f(self);
        for c in self.children() {
            c.visit(f)
        }
    }
    pub fn traverse(&self, mut f: impl FnMut(&Self)) {
        self.visit(&mut f)
    }
    pub fn getObjectByName(&self, name: &str) -> Option<Self> {
        if *self.name.borrow() == name {
            return Some(self.shared());
        }
        self.children.borrow().iter().find_map(|c| c.getObjectByName(name))
    }
    pub fn clone(&self, recursive: bool) -> Result<Self> {
        self.sync()?;
        let mut copy = Self::adopt(self.kind, unsafe { zeusThreeClone(self.id) })?;
        copy.rotation.state.set(self.rotation.state.get());
        if let Some(target) = &self.light_target {
            Rc::get_mut(&mut copy.0).unwrap().light_target = Some(target.clone(true)?);
        }
        copy.name.replace(self.name.borrow().clone());
        copy.maps.replace(self.maps.borrow().clone());
        copy.material.replace(self.material.borrow().clone());
        copy.skeleton.bones.replace(self.skeleton.bones.borrow().clone());
        if recursive {
            for c in self.children.borrow().iter() {
                copy.add(&c.clone(true)?);
            }
        }
        Ok(copy)
    }
    fn change(&self, f: impl FnOnce(&mut ZeusThreeProperties)) {
        let mut p = self.data.get();
        f(&mut p);
        self.data.set(p)
    }
    pub fn setColor(&self, v: Color) {
        self.change(|p| p.color = v)
    }
    pub fn setIntensity(&self, v: f32) {
        self.change(|p| p.params[0] = v)
    }
    pub fn setShadow(&self, extent: f32, resolution: u32, bias: f32) {
        self.change(|p| {
            p.params[4] = bias;
            p.params[5] = extent;
            p.params[6] = resolution as f32
        })
    }
    pub fn lookAt(&self, x: f32, y: f32, z: f32) {
        let mut ancestors = Vec::new();
        let mut next = Some(self.shared());
        while let Some(n) = next {
            ancestors.push(n.properties());
            next = n.parent();
        }
        let mut q = Quaternion::default();
        if unsafe {
            zeusThreeUpdate(ancestors.as_ptr(), ancestors.len()) && zeusThreeLookAt(self.id, x, y, z, q.0.as_mut_ptr())
        } {
            self.quaternion.set(q);
        }
    }
    fn properties(&self) -> ZeusThreeProperties {
        let mut p = self.data.get();
        let r = self.rotation.state.get();
        p.flags &= !ZEUS_THREE_QUATERNION;
        if r.use_quaternion {
            p.flags |= ZEUS_THREE_QUATERNION;
        }
        p.position = self.position.toArray();
        p.scale = self.scale.toArray();
        p.rotation = r.angles;
        p.quaternion = r.q.0;
        p.flags &= !(ZEUS_THREE_CAST | ZEUS_THREE_RECEIVE | ZEUS_THREE_VISIBLE);
        if self.visible.get() {
            p.flags |= ZEUS_THREE_VISIBLE
        }
        if self.castShadow.get() {
            p.flags |= ZEUS_THREE_CAST
        }
        if self.receiveShadow.get() {
            p.flags |= ZEUS_THREE_RECEIVE
        }
        for (i, t) in self.maps.borrow().iter().enumerate() {
            p.maps[i] = t.as_ref().map_or(null_mut(), |v| v.raw());
        }
        if let Some(material) = self.material() {
            let m = material.borrow();
            p.color = m.color;
            p.secondary = m.emissive;
            p.flags &= !(ZEUS_THREE_TRANSPARENT | ZEUS_THREE_DOUBLE_SIDE);
            if m.transparent {
                p.flags |= ZEUS_THREE_TRANSPARENT
            }
            if m.side == DoubleSide {
                p.flags |= ZEUS_THREE_DOUBLE_SIDE
            }
            p.params[..6].copy_from_slice(&[
                m.opacity,
                m.metalness,
                m.roughness,
                m.alphaTest,
                m.normalScale,
                m.aoMapIntensity,
            ]);
            p.maps = [
                &m.map,
                &m.normalMap,
                &m.roughnessMap,
                &m.metalnessMap,
                &m.emissiveMap,
                &m.aoMap,
            ]
            .map(|t| t.as_ref().map_or(null_mut(), |v| v.raw()));
        }
        self.data.set(p);
        p
    }
    pub fn setGeometry(&self, geometry: &BufferGeometry) -> Result<()> {
        let source = geometry.instantiate()?;
        check(unsafe { zeusThreeSetGeometry(self.id, source.id) })
    }
    pub fn isMesh(&self) -> bool {
        matches!(self.kind, ZEUS_THREE_MESH | ZEUS_THREE_SKINNED_MESH)
    }
    pub fn isSkinnedMesh(&self) -> bool {
        self.kind == ZEUS_THREE_SKINNED_MESH
    }
    pub fn isBone(&self) -> bool {
        self.kind == ZEUS_THREE_BONE
    }
    pub fn material(&self) -> Option<Rc<RefCell<Material>>> {
        self.material.borrow().clone()
    }
    pub fn setMaterial(&self, material: &impl Shading) {
        let (m, basic) = material.surface();
        self.change(|p| {
            p.flags &= !ZEUS_THREE_BASIC;
            if basic {
                p.flags |= ZEUS_THREE_BASIC
            }
        });
        self.material.replace(Some(Rc::new(RefCell::new(m.clone()))));
    }
    fn animate(&self, op: u32, clip: u32, other: u32, value: f64) {
        let mut props = Vec::new();
        self.collect(&mut props);
        let ids: Vec<_> = props.iter().map(|p| p.id).collect();
        if unsafe {
            zeusThreeUpdate(props.as_ptr(), props.len())
                && zeusThreeAnimate(self.id, op, clip, other, value)
                && zeusThreeRead(ids.as_ptr(), ids.len(), props.as_mut_ptr())
        } {
            let mut values = props.into_iter();
            self.traverse(|obj| {
                let p = values.next().unwrap();
                obj.position.0.set(p.position);
                obj.scale.0.set(p.scale);
                obj.quaternion.set(Quaternion(p.quaternion));
            });
        }
    }
    fn collect(&self, out: &mut Vec<ZeusThreeProperties>) {
        out.push(self.properties());
        for c in self.children.borrow().iter() {
            c.collect(out)
        }
    }
    fn sync(&self) -> Result<()> {
        check(unsafe { zeusThreeUpdate(&self.properties(), 1) })
    }
    pub fn updateMatrixWorld(&self) -> Result<()> {
        let mut props = Vec::new();
        self.collect(&mut props);
        check(unsafe { zeusThreeUpdate(props.as_ptr(), props.len()) })?;
        let ids: Vec<_> = props.iter().map(|p| p.id).collect();
        let mut matrices = vec![0.; 16 * ids.len()];
        check(unsafe { zeusThreeWorldMatrices(ids.as_ptr(), ids.len(), matrices.as_mut_ptr()) })?;
        let mut matrices = matrices.as_chunks::<16>().0.iter();
        self.traverse(|o| {
            o.matrixWorld.set(Matrix4 {
                elements: *matrices.next().unwrap(),
            })
        });
        Ok(())
    }
    pub fn getWorldPosition<'a>(&self, out: &'a Vector3) -> Result<&'a Vector3> {
        let mut root = self.shared();
        while let Some(parent) = root.parent() {
            root = parent
        }
        root.updateMatrixWorld()?;
        Ok(out.setScalar(0.).applyMatrix4(&self.matrixWorld.get()))
    }
}
pub struct Box3 {
    pub min: Vector3,
    pub max: Vector3,
}
impl Default for Box3 {
    fn default() -> Self {
        Self {
            min: Vector3(Cell::new([f32::INFINITY; 3])),
            max: Vector3(Cell::new([f32::NEG_INFINITY; 3])),
        }
    }
}
impl Box3 {
    pub fn setFromObject(&self, node: &Object3D) -> Result<&Self> {
        let mut root = node.shared();
        while let Some(parent) = root.parent() {
            root = parent
        }
        let mut data = Vec::new();
        root.collect(&mut data);
        let mut out = [0.; 6];
        check(unsafe { zeusThreeUpdate(data.as_ptr(), data.len()) && zeusThreeBounds(node.id, out.as_mut_ptr()) })?;
        self.min.set(out[0], out[1], out[2]);
        self.max.set(out[3], out[4], out[5]);
        Ok(self)
    }
    pub fn isEmpty(&self) -> bool {
        self.min.toArray().iter().zip(self.max.toArray()).any(|(a, b)| *a > b)
    }
    pub fn getCenter<'a>(&self, out: &'a Vector3) -> &'a Vector3 {
        out.setScalar(0.);
        if !self.isEmpty() {
            out.add(&self.min).add(&self.max).multiplyScalar(0.5);
        }
        out
    }
    pub fn getSize<'a>(&self, out: &'a Vector3) -> &'a Vector3 {
        out.setScalar(0.);
        if !self.isEmpty() {
            out.add(&self.max).sub(&self.min);
        }
        out
    }
}
pub type Group = Object3D;
macro_rules! object {
    ($($name:ident),*)=>{$(
        pub struct $name(Object3D);
        impl AsRef<Object3D> for $name{fn as_ref(&self)->&Object3D{&self.0}}
        impl Deref for $name{type Target=Object3D;fn deref(&self)->&Object3D{&self.0}}
    )*}
}
object!(
    Scene,
    PerspectiveCamera,
    OrthographicCamera,
    AmbientLight,
    HemisphereLight,
    PointLight,
    Mesh
);
pub struct TargetedLight {
    light: Object3D,
    pub target: Object3D,
}
impl TargetedLight {
    fn new(mut light: Object3D) -> Result<Self> {
        let target = Object3D::new()?;
        Rc::get_mut(&mut light.0).unwrap().light_target = Some(target.shared());
        Ok(Self { light, target })
    }
}
impl Deref for TargetedLight {
    type Target = Object3D;
    fn deref(&self) -> &Object3D {
        &self.light
    }
}
macro_rules! targeted_light {
    ($name:ident) => {
        pub struct $name(TargetedLight);
        impl Deref for $name {
            type Target = TargetedLight;
            fn deref(&self) -> &TargetedLight {
                &self.0
            }
        }
        impl AsRef<Object3D> for $name {
            fn as_ref(&self) -> &Object3D {
                self
            }
        }
    };
}
targeted_light!(DirectionalLight);
targeted_light!(SpotLight);
impl Scene {
    pub fn new() -> Result<Self> {
        let s = Self(Object3D::create(ZEUS_THREE_SCENE)?);
        s.setBackground(0);
        Ok(s)
    }
    pub fn setBackground(&self, color: Color) {
        self.setColor(color)
    }
    pub fn setEnvironment(&self, texture: Option<Texture>) {
        self.maps.borrow_mut()[0] = texture
    }
    pub fn setEnvironmentIntensity(&self, v: f32) {
        self.setIntensity(v)
    }
}
impl PerspectiveCamera {
    pub fn new(fov: f32, aspect: f32, near: f32, far: f32) -> Result<Self> {
        let c = Self(Object3D::create(ZEUS_THREE_PERSPECTIVE)?);
        c.change(|p| p.params[..4].copy_from_slice(&[fov, aspect, near, far]));
        Ok(c)
    }
    pub fn setAspect(&self, aspect: f32) {
        self.change(|p| p.params[1] = aspect)
    }
    pub fn updateProjectionMatrix(&self) -> Result<()> {
        self.sync()
    }
}
impl OrthographicCamera {
    pub fn new(left: f32, right: f32, top: f32, bottom: f32, near: f32, far: f32) -> Result<Self> {
        let c = Self(Object3D::create(ZEUS_THREE_ORTHOGRAPHIC)?);
        c.change(|p| p.params[..6].copy_from_slice(&[left, right, top, bottom, near, far]));
        Ok(c)
    }
    pub fn updateProjectionMatrix(&self) -> Result<()> {
        self.sync()
    }
}
fn light(kind: u32, color: Color, intensity: f32) -> Result<Object3D> {
    let l = Object3D::create(kind)?;
    l.setColor(color);
    l.setIntensity(intensity);
    l.setShadow(5., 512, 0.);
    if matches!(kind, ZEUS_THREE_DIRECTIONAL | ZEUS_THREE_SPOT | ZEUS_THREE_HEMISPHERE) {
        l.position.set(0., 1., 0.);
    }
    Ok(l)
}
impl AmbientLight {
    pub fn new(color: Color, intensity: f32) -> Result<Self> {
        light(ZEUS_THREE_AMBIENT, color, intensity).map(Self)
    }
}
impl DirectionalLight {
    pub fn new(color: Color, intensity: f32) -> Result<Self> {
        TargetedLight::new(light(ZEUS_THREE_DIRECTIONAL, color, intensity)?).map(Self)
    }
}
impl HemisphereLight {
    pub fn new(sky: Color, ground: Color, intensity: f32) -> Result<Self> {
        let l = light(ZEUS_THREE_HEMISPHERE, sky, intensity)?;
        l.change(|p| p.secondary = ground);
        Ok(Self(l))
    }
}
impl PointLight {
    pub fn new(color: Color, intensity: f32, distance: f32, decay: f32) -> Result<Self> {
        let l = light(ZEUS_THREE_POINT, color, intensity)?;
        l.change(|p| {
            p.params[1] = distance;
            p.params[2] = decay;
        });
        Ok(Self(l))
    }
}
impl SpotLight {
    pub fn new(color: Color, intensity: f32, distance: f32, angle: f32) -> Result<Self> {
        let l = light(ZEUS_THREE_SPOT, color, intensity)?;
        l.change(|p| {
            p.params[1] = distance;
            p.params[2] = 2.;
            p.params[3] = angle;
        });
        TargetedLight::new(l).map(Self)
    }
}

pub struct BufferAttribute {
    pub array: Vec<f32>,
    pub itemSize: usize,
}
pub type Float32BufferAttribute = BufferAttribute;
#[derive(Default)]
pub struct BufferGeometry {
    attributes: std::collections::HashMap<String, BufferAttribute>,
    indices: Vec<u32>,
    handle: RefCell<Option<Object3D>>,
}
impl BufferGeometry {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn setAttribute(&mut self, name: &str, attribute: BufferAttribute) -> &mut Self {
        self.attributes.insert(name.into(), attribute);
        self.handle.take();
        self
    }
    pub fn setIndex(&mut self, index: Vec<u32>) -> &mut Self {
        self.indices = index;
        self.handle.take();
        self
    }
    fn primitive(kind: u32, args: [f32; 5]) -> Result<Self> {
        let [a, b, c, d, e] = args;
        let geometry = Object3D::adopt(ZEUS_THREE_MESH, unsafe { zeusThreePrimitive(kind, a, b, c, d, e) })?;
        Ok(Self {
            handle: RefCell::new(Some(geometry)),
            ..Default::default()
        })
    }
    fn instantiate(&self) -> Result<Object3D> {
        if self.handle.borrow().is_none() {
            let n = self.attributes.get("position").ok_or(Error(WEB_INVALID))?.array.len() / 3;
            let get = |name: &str, k: usize| match self.attributes.get(name) {
                None => Ok(std::ptr::null()),
                Some(a) if a.itemSize == k && a.array.len() == n * k => Ok(a.array.as_ptr()),
                _ => Err(Error(WEB_INVALID)),
            };
            let id = unsafe {
                zeusThreeGeometry(
                    get("position", 3)?,
                    n,
                    self.indices.as_ptr(),
                    self.indices.len(),
                    get("normal", 3)?,
                    get("uv", 2)?,
                    get("color", 4)?,
                )
            };
            self.handle.replace(Some(Object3D::adopt(ZEUS_THREE_MESH, id)?));
        }
        self.handle.borrow().as_ref().unwrap().clone(false)
    }
}
macro_rules! geometry{
    ($name:ident, $kind:ident, ($($arg:ident),+), $args:expr)=>{
        pub struct $name(BufferGeometry);
        impl $name{pub fn new($($arg:f32),+)->Result<Self>{BufferGeometry::primitive($kind,$args).map(Self)}}
        impl Deref for $name{type Target=BufferGeometry;fn deref(&self)->&BufferGeometry{&self.0}}
    }
}
geometry!(
    BoxGeometry,
    ZEUS_THREE_BOX,
    (width, height, depth),
    [width, height, depth, 0., 0.]
);
geometry!(
    PlaneGeometry,
    ZEUS_THREE_PLANE,
    (width, height),
    [width, height, 0., 0., 0.]
);
geometry!(
    SphereGeometry,
    ZEUS_THREE_SPHERE,
    (radius, columns, rows),
    [radius, columns, rows, 0., 0.]
);
geometry!(
    CylinderGeometry,
    ZEUS_THREE_CYLINDER,
    (top, bottom, height, segments, rows),
    [top, bottom, height, segments, rows]
);
geometry!(
    ConeGeometry,
    ZEUS_THREE_CONE,
    (radius, height, segments, rows),
    [radius, height, segments, rows, 0.]
);
geometry!(
    TorusGeometry,
    ZEUS_THREE_TORUS,
    (radius, tube, radialSegments, tubularSegments),
    [radius, tube, radialSegments, tubularSegments, 0.]
);
#[derive(Clone)]
pub struct Material {
    pub name: String,
    pub normalScale: f32,
    pub aoMapIntensity: f32,
    pub color: Color,
    pub emissive: Color,
    pub metalness: f32,
    pub roughness: f32,
    pub opacity: f32,
    pub alphaTest: f32,
    pub transparent: bool,
    pub side: u32,
    pub map: Option<Texture>,
    pub normalMap: Option<Texture>,
    pub roughnessMap: Option<Texture>,
    pub metalnessMap: Option<Texture>,
    pub emissiveMap: Option<Texture>,
    pub aoMap: Option<Texture>,
}
impl Default for Material {
    fn default() -> Self {
        Self {
            name: String::new(),
            normalScale: 1.,
            aoMapIntensity: 1.,
            color: 0xffffff,
            emissive: 0,
            metalness: 0.,
            roughness: 1.,
            opacity: 1.,
            alphaTest: 0.,
            transparent: false,
            side: FrontSide,
            map: None,
            normalMap: None,
            roughnessMap: None,
            metalnessMap: None,
            emissiveMap: None,
            aoMap: None,
        }
    }
}
pub struct MeshBasicMaterial(pub Material);
pub struct MeshStandardMaterial(pub Material);
impl MeshBasicMaterial {
    pub fn new(params: Material) -> Self {
        Self(params)
    }
}
impl MeshStandardMaterial {
    pub fn new(params: Material) -> Self {
        Self(params)
    }
}
pub trait Shading {
    fn surface(&self) -> (&Material, bool);
}
impl Shading for MeshBasicMaterial {
    fn surface(&self) -> (&Material, bool) {
        (&self.0, true)
    }
}
impl Shading for MeshStandardMaterial {
    fn surface(&self) -> (&Material, bool) {
        (&self.0, false)
    }
}
impl Mesh {
    pub fn new(geometry: &BufferGeometry, material: &impl Shading) -> Result<Self> {
        let mesh = Self(geometry.instantiate()?);
        mesh.setMaterial(material);
        Ok(mesh)
    }
}

pub type Bone = Object3D;
#[derive(Default)]
pub struct Skeleton {
    bones: RefCell<Vec<Weak<Node>>>,
}
impl Skeleton {
    pub fn bones(&self) -> Vec<Bone> {
        self.bones
            .borrow()
            .iter()
            .filter_map(Weak::upgrade)
            .map(Object3D)
            .collect()
    }
    pub fn getBoneByName(&self, key: &str) -> Option<Bone> {
        self.bones().into_iter().find(|bone| *bone.name.borrow() == key)
    }
}
pub type SkinnedMesh = Object3D;

#[derive(Default)]
struct Import {
    bones: std::collections::HashMap<u32, Weak<Node>>,
    materials: std::collections::HashMap<u32, Rc<RefCell<Material>>>,
}
impl Import {
    fn name(id: u32, material: bool) -> Result<String> {
        let mut bytes = vec![0u8; 1025];
        let n = unsafe {
            if material {
                zeusThreeMaterialName(id, bytes.as_mut_ptr().cast(), bytes.len())
            } else {
                zeusThreeName(id, bytes.as_mut_ptr().cast(), bytes.len())
            }
        };
        bytes.truncate(n.saturating_sub(1));
        String::from_utf8(bytes).map_err(|_| Error(WEB_INVALID))
    }
    fn material(&mut self, id: u32, p: ZeusThreeProperties) -> Result<Rc<RefCell<Material>>> {
        let key = unsafe { zeusThreeMaterialIndex(id) };
        if let Some(m) = self.materials.get(&key) {
            return Ok(m.clone());
        }
        let mut maps = p.maps.into_iter().map(|t| unsafe {
            if t.is_null() {
                return Ok(None);
            }
            wgpuTextureAddRef(t);
            gpu::Texture::adopt(t).map(|t| Some(Rc::new(t)))
        });
        let m = Rc::new(RefCell::new(Material {
            name: Self::name(id, true)?,
            color: p.color,
            emissive: p.secondary,
            opacity: p.params[0],
            metalness: p.params[1],
            roughness: p.params[2],
            alphaTest: p.params[3],
            normalScale: p.params[4],
            aoMapIntensity: p.params[5],
            side: if p.flags & ZEUS_THREE_DOUBLE_SIDE != 0 {
                DoubleSide
            } else {
                FrontSide
            },
            transparent: p.flags & ZEUS_THREE_TRANSPARENT != 0,
            map: maps.next().unwrap()?,
            normalMap: maps.next().unwrap()?,
            roughnessMap: maps.next().unwrap()?,
            metalnessMap: maps.next().unwrap()?,
            emissiveMap: maps.next().unwrap()?,
            aoMap: maps.next().unwrap()?,
        }));
        self.materials.insert(key, m.clone());
        Ok(m)
    }
    fn node(&mut self, id: u32) -> Result<Object3D> {
        check(id != 0)?;
        let obj = Object3D::adopt(unsafe { zeusThreeKind(id) }, id)?;
        obj.name.replace(Self::name(id, false)?);
        if obj.isBone() {
            self.bones.insert(id, Rc::downgrade(&obj.0));
        }
        if obj.isMesh() {
            obj.material.replace(Some(self.material(id, obj.data.get())?));
        }
        for i in 0.. {
            let child = unsafe { zeusThreeChild(id, i) };
            if child == 0 {
                break;
            }
            let next = self.node(unsafe { zeusThreeRetain(child) })?;
            next.parent.replace(Rc::downgrade(&obj.0));
            obj.children.borrow_mut().push(next);
        }
        Ok(obj)
    }
    fn scene(&mut self, id: u32) -> Result<Group> {
        let root = self.node(id)?;
        root.traverse(|node| {
            if node.isSkinnedMesh() {
                for i in 0.. {
                    let id = unsafe { zeusThreeBone(node.id, i) };
                    if id == 0 {
                        break;
                    }
                    node.skeleton.bones.borrow_mut().push(self.bones[&id].clone());
                }
            }
        });
        root.updateMatrixWorld()?;
        Ok(root)
    }
}
pub struct AnimationClip {
    pub name: String,
    index: u32,
}
pub struct GLTF {
    pub scene: Group,
    pub animations: Vec<AnimationClip>,
}
pub struct GLTFLoader;
impl GLTFLoader {
    pub fn loadAsync(&self, url: &str) -> Promise<GLTF> {
        crate::path(url, |path| {
            Promise::wrap(unsafe { zeusThreeLoadAsync(path) }, |p| {
                let id = unsafe { webPromiseTakeThreeModel(p) };
                let scene = Import::default().scene(id)?;
                let mut animations = Vec::new();
                for index in 0..unsafe { zeusThreeClipCount(id) } {
                    let n = unsafe { zeusThreeClipName(id, index, null_mut(), 0) };
                    check(n > 0)?;
                    let mut buf = vec![0; n];
                    unsafe { zeusThreeClipName(id, index, buf.as_mut_ptr().cast(), n) };
                    buf.pop();
                    animations.push(AnimationClip {
                        name: String::from_utf8(buf).map_err(|_| Error(WEB_INVALID))?,
                        index,
                    });
                }
                Ok(GLTF { scene, animations })
            })
        })
    }
}
pub struct AnimationAction {
    root: Object3D,
    index: u32,
}
impl AnimationAction {
    fn command(&self, op: u32, value: f64, other: u32) -> &Self {
        self.root.animate(op, self.index, other, value);
        self
    }
    pub fn play(&self) -> &Self {
        self.command(ZEUS_THREE_PLAY, 0., 0)
    }
    pub fn stop(&self) -> &Self {
        self.command(ZEUS_THREE_STOP, 0., 0)
    }
    pub fn reset(&self) -> &Self {
        self.command(ZEUS_THREE_RESET, 0., 0)
    }
    pub fn setPaused(&self, paused: bool) -> &Self {
        self.command(ZEUS_THREE_PAUSE, u8::from(paused) as f64, 0)
    }
    pub fn setEffectiveTimeScale(&self, s: f64) -> &Self {
        self.command(ZEUS_THREE_TIME_SCALE, s, 0)
    }
    pub fn setEffectiveWeight(&self, w: f64) -> &Self {
        self.command(ZEUS_THREE_WEIGHT, w, 0)
    }
    pub fn setLoop(&self, mode: u32, repetitions: f64) -> &Self {
        self.command(ZEUS_THREE_LOOP, repetitions, mode)
    }
    pub fn crossFadeFrom(&self, previous: &Self, duration: f64) -> &Self {
        if self.root.id == previous.root.id {
            self.command(ZEUS_THREE_CROSS_FADE, duration, previous.index);
        }
        self
    }
    pub fn crossFadeTo(&self, next: &Self, duration: f64) -> &Self {
        next.crossFadeFrom(self, duration);
        self
    }
}
pub struct AnimationMixer {
    root: Object3D,
    actions: RefCell<std::collections::HashMap<u32, Rc<AnimationAction>>>,
}
impl AnimationMixer {
    pub fn new(root: &Object3D) -> Self {
        Self {
            root: root.shared(),
            actions: RefCell::default(),
        }
    }
    pub fn clipAction(&self, clip: &AnimationClip) -> Rc<AnimationAction> {
        self.actions
            .borrow_mut()
            .entry(clip.index)
            .or_insert_with(|| {
                Rc::new(AnimationAction {
                    root: self.root.shared(),
                    index: clip.index,
                })
            })
            .clone()
    }
    pub fn update(&self, dt: f64) -> &Self {
        self.root.animate(ZEUS_THREE_UPDATE, 0, 0, dt);
        self
    }
    pub fn setTime(&self, t: f64) -> &Self {
        self.root.animate(ZEUS_THREE_SET_TIME, 0, 0, t);
        self
    }
    pub fn stopAllAction(&self) -> &Self {
        self.root.animate(ZEUS_THREE_STOP_ALL, 0, 0, 0.);
        self
    }
}

pub struct TextureLoader<'a>(pub &'a WebGPURenderer);
impl TextureLoader<'_> {
    pub fn loadAsync(&self, url: &str) -> Promise<Texture> {
        crate::path(url, |path| {
            Promise::wrap(unsafe { zeusThreeTextureAsync(self.0.raw(), path) }, |p| {
                gpu::Texture::adopt(unsafe { webPromiseTakeThreeTexture(p) }).map(Rc::new)
            })
        })
    }
}
pub struct RenderTarget {
    pub texture: Texture,
}
struct Device(ZeusThreeRenderer);
impl Drop for Device {
    fn drop(&mut self) {
        unsafe { zeusThreeDispose(self.0) }
    }
}
#[derive(Default)]
pub struct ShadowMap {
    pub enabled: Cell<bool>,
}
pub struct WebGPURenderer {
    handle: RefCell<Option<Device>>,
    target: RefCell<Option<Rc<RenderTarget>>>,
    pub shadowMap: ShadowMap,
    pub autoClear: Cell<bool>,
    batch: RefCell<Vec<ZeusThreeProperties>>,
}
type Callback = Rc<RefCell<dyn FnMut(f64)>>;
thread_local! {static LOOP:RefCell<(u32,Option<Callback>)>=const{RefCell::new((0,None))};}
unsafe extern "C" fn frame(ms: f64) {
    let next = LOOP.with_borrow_mut(|state| {
        state.0 = 0;
        state.1.clone()
    });
    if let Some(cb) = next {
        cb.borrow_mut()(ms)
    }
    LOOP.with_borrow_mut(|(id, cb)| {
        if *id == 0 && cb.is_some() {
            *id = unsafe { requestAnimationFrame(Some(frame)) }
        }
    });
}
impl Default for WebGPURenderer {
    fn default() -> Self {
        Self {
            handle: RefCell::default(),
            target: RefCell::default(),
            shadowMap: ShadowMap::default(),
            autoClear: Cell::new(true),
            batch: RefCell::default(),
        }
    }
}
impl WebGPURenderer {
    pub fn new() -> Self {
        Self::default()
    }
    pub async fn init(&self) -> Result<()> {
        if self.handle.borrow().is_none() {
            let device = Promise::wrap(unsafe { zeusThreeInit() }, |p| {
                let raw = unsafe { webPromiseTakeThreeRenderer(p) };
                check(!raw.is_null())?;
                Ok(Device(raw))
            })
            .await?;
            self.handle.replace(Some(device));
        }
        Ok(())
    }
    pub fn raw(&self) -> ZeusThreeRenderer {
        self.handle.borrow().as_ref().map_or(null_mut(), |d| d.0)
    }
    pub fn createRenderTarget(&self, width: u32, height: u32) -> Result<Rc<RenderTarget>> {
        let t = unsafe { zeusThreeRenderTarget(self.raw(), width, height) };
        Ok(Rc::new(RenderTarget {
            texture: Rc::new(gpu::Texture::adopt(t)?),
        }))
    }
    pub fn setRenderTarget(&self, t: Option<Rc<RenderTarget>>) {
        self.target.replace(t);
    }
    pub fn getRenderTarget(&self) -> Option<Rc<RenderTarget>> {
        self.target.borrow().clone()
    }
    fn sync(&self, scene: &Scene, camera: &Object3D) -> Result<()> {
        let mut batch = self.batch.borrow_mut();
        batch.clear();
        let mut lights = Vec::new();
        let mut targets = Vec::new();
        scene.traverse(|node| {
            let p = node.properties();
            if let Some(target) = &node.light_target {
                lights.push(p);
                targets.push(target.shared());
            }
            batch.push(p);
        });
        if self.shadowMap.enabled.get() {
            batch[0].flags |= ZEUS_THREE_SHADOWS;
        }
        for node in std::iter::once(camera).chain(targets.iter()) {
            let mut c = Some(node.shared());
            while let Some(o) = c {
                if batch.iter().any(|p| p.id == o.id) {
                    break;
                }
                batch.push(o.properties());
                c = o.parent();
            }
        }
        check(unsafe { zeusThreeUpdate(batch.as_ptr(), batch.len()) })?;
        let ids: Vec<_> = targets.iter().map(|o| o.id).collect();
        check(unsafe { zeusThreeUpdateTargets(lights.as_mut_ptr(), ids.as_ptr(), ids.len()) })
    }
    pub fn render(&self, scene: &Scene, camera: &Object3D) -> Result<()> {
        self.sync(scene, camera)?;
        let t = self.target.borrow().as_ref().map_or(null_mut(), |t| t.texture.raw());
        check(unsafe { zeusThreeRender(self.raw(), scene.id, camera.id, t, !self.autoClear.get()) })
    }
    pub fn encode(
        &self,
        scene: &Scene,
        camera: &Object3D,
        encoder: &gpu::CommandEncoder,
        target: &gpu::Texture,
        load: bool,
    ) -> Result<()> {
        self.sync(scene, camera)?;
        check(unsafe { zeusThreeEncode(scene.id, camera.id, encoder.raw(), target.raw(), load) })
    }
    pub fn setAnimationLoop(&self, callback: impl FnMut(f64) + 'static) {
        self.stopAnimationLoop();
        LOOP.with_borrow_mut(|state| {
            *state = (
                unsafe { requestAnimationFrame(Some(frame)) },
                Some(Rc::new(RefCell::new(callback))),
            )
        });
    }
    pub fn stopAnimationLoop(&self) {
        let (id, _) = LOOP.with_borrow_mut(std::mem::take);
        if id != 0 {
            crate::cancel_frame(id)
        }
    }
    pub fn dispose(&self) {
        self.stopAnimationLoop();
        self.target.take();
        self.handle.take();
    }
}
