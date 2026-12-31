// Compiled twice, with dimension-specific types and math supplied by d2 / d3.
use super::*;
use abi::Contact;
use rapier::control::{KinematicCharacterController, PidController};
use rapier::dynamics::AxesMask;
use rapier::parry::query::ShapeCastOptions;
use rapier::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

type V = [f32; 4];

fn pose(p: V, q: V) -> Pose {
    Pose::from_parts(vec(p), rot(q))
}

fn axis(d: V) -> Vector {
    vec(d).try_normalize().unwrap_or(Vector::X)
}

fn positive(x: f32) -> Result<f32, u32> {
    if x > 0.0 { Ok(x) } else { Err(status::INVALID) }
}

fn shape(c: &Command, data: &[f32]) -> Result<SharedShape, u32> {
    let s = c.params;
    let size = [s[0], s[1], s[2], 0.0];
    let invalid = status::INVALID;
    let vertices = |floats: &[f32]| -> Result<Vec<Vector>, u32> {
        if floats.is_empty() || floats.len() % DIM != 0 {
            return Err(invalid);
        }
        Ok(floats
            .chunks_exact(DIM)
            .map(|v| vec([v[0], v[1], *v.get(2).unwrap_or(&0.), 0.]))
            .collect())
    };
    let extents = || {
        if s[..DIM].iter().all(|&x| x > 0.) {
            Ok(vec(size))
        } else {
            Err(invalid)
        }
    };
    Ok(match c.kind {
        kind::BALL => SharedShape::ball(positive(s[0])?),
        kind::BOX => {
            extents()?;
            cuboid(size)
        }
        kind::CAPSULE => SharedShape::capsule_y(positive(s[0])?, positive(s[1])?),
        kind::HALFSPACE => SharedShape::halfspace(axis(c.v)),
        kind::HULL => SharedShape::convex_hull(&vertices(data)?).ok_or(invalid)?,
        kind::LINE if data.len() >= 2 * DIM => SharedShape::polyline(vertices(data)?, None),
        kind::VOXELS => {
            let size = extents()?;
            let points = vertices(data)?;
            if points
                .iter()
                .any(|p| (*p / size).abs().max_element() > 1.0e6)
            {
                return Err(invalid);
            }
            SharedShape::voxels_from_points(size, &points)
        }
        kind::MESH => {
            let n = c.b as usize;
            if n < 3 || n * DIM >= data.len() || (data.len() - n * DIM) % 3 != 0 {
                return Err(invalid);
            }
            let (v, ix) = data.split_at(n * DIM);
            if ix
                .iter()
                .any(|&x| x < 0. || x.fract() != 0. || x as usize >= n)
            {
                return Err(invalid);
            }
            let indices = ix
                .chunks_exact(3)
                .map(|t| [t[0] as u32, t[1] as u32, t[2] as u32])
                .collect();
            SharedShape::trimesh(vertices(v)?, indices).map_err(|_| invalid)?
        }
        kind::HEIGHTFIELD => heightfield(data, extents()?, c.b as usize)?,
        // Each child is a primitive with its own pose. No nested compound trees.
        kind::COMPOUND if !data.is_empty() && data.len() % 12 == 0 && data.len() <= 12 * 256 => {
            let parts = data
                .chunks_exact(12)
                .map(|part| {
                    let mut child = Command {
                        kind: part[0] as u32,
                        ..Default::default()
                    };
                    if !(1..=5).contains(&child.kind) {
                        return Err(invalid);
                    }
                    child.params[..3].copy_from_slice(&part[9..12]);
                    Ok((
                        pose(
                            part[1..5].try_into().unwrap(),
                            part[5..9].try_into().unwrap(),
                        ),
                        shape(&child, &[])?,
                    ))
                })
                .collect::<Result<Vec<_>, u32>>()?;
            SharedShape::compound(parts)
        }
        _ => special_shape(c)?,
    })
}

#[derive(Clone)]
enum Object {
    Body(RigidBodyHandle),
    Collider(ColliderHandle),
    Shape(SharedShape),
    Joint(ImpulseJointHandle),
    Multi(MultibodyJointHandle),
    Soft(SoftBodyHandle, bool),
    Character(KinematicCharacterController),
    Pid(PidController),
    Vehicle(Box<Vehicle>),
}

#[derive(Clone, Default)]
struct Objects {
    last: u32,
    map: BTreeMap<u32, Object>,
    // Keep special objects out of the per-step rigid body traversal.
    vehicles: BTreeSet<u32>,
    streams: BTreeSet<u32>,
    // Snapshot serialization can expand shared shapes once per collider.
    geometry: BTreeMap<u32, usize>,
    geometry_used: usize,
    debug: bool,
}

impl Objects {
    fn body(&self, key: u32) -> Result<RigidBodyHandle, u32> {
        match self.map.get(&key) {
            Some(Object::Body(h)) => Ok(*h),
            _ => Err(status::STALE),
        }
    }
    fn collider(&self, key: u32) -> Result<ColliderHandle, u32> {
        match self.map.get(&key) {
            Some(Object::Collider(h)) => Ok(*h),
            _ => Err(status::STALE),
        }
    }
    fn soft(&self, key: u32) -> Result<SoftBodyHandle, u32> {
        match self.map.get(&key) {
            Some(Object::Soft(h, _)) => Ok(*h),
            _ => Err(status::STALE),
        }
    }
    fn shape(&self, key: u32) -> Result<SharedShape, u32> {
        match self.map.get(&key) {
            Some(Object::Shape(h)) => Ok(h.clone()),
            _ => Err(status::STALE),
        }
    }
}

#[derive(Default)]
pub(super) struct Scene {
    w: PhysicsWorld,
    ids: Objects,
    teleports: BTreeSet<u32>,
}

struct Image {
    bytes: Vec<u8>,
    ids: Objects,
}
// Estimate a high-water mark for solver objects, broad-phase structures,
// published frames, geometry, particles and the bounded event stream.
impl Objects {
    fn bytes(&self, extra: usize, geometry: usize, debug: bool) -> usize {
        (512 << 10) + (self.map.len() + extra) * 4096
            + (self.geometry_used + geometry) * 32
            + if debug { 3 * 65536 * size_of::<Line>() } else { 0 }
    }
}
impl Saved for Image {
    fn world_bytes(&self) -> usize { self.ids.bytes(0,0,self.ids.debug) }
    fn load(&self) -> Result<Box<dyn Simulation>, u32> {
        let w = postcard::from_bytes(&self.bytes).map_err(|_| status::FAILED)?;
        Ok(Box::new(Scene {
            w,
            ids: self.ids.clone(),
            ..Default::default()
        }))
    }
    fn bytes(&self) -> usize {
        self.bytes.len() + self.ids.map.len() * size_of::<Object>() + self.ids.geometry_used * 4
    }
}

fn body_record(id: u32, body: &RigidBody) -> ResultRecord {
    ResultRecord {
        id,
        p: out(body.translation()),
        q: rotation(*body.rotation()),
        v: out(body.linvel()),
        w: spin(body.angvel()),
        a: body.is_sleeping() as u32,
        b: body.body_type() as u32,
        ..Default::default()
    }
}

impl Scene {
    fn create(&mut self, c: &Command, data: &[f32], budget: &mut Charge) -> Result<u32, u32> {
        let id = if c.id == 0 {
            self.ids.last.checked_add(1).ok_or(status::FULL)?
        } else {
            c.id
        };
        if id <= self.ids.last {
            return Err(status::STALE);
        }
        if self.ids.map.len() >= 131072 {
            return Err(status::FULL);
        }
        let w = &mut self.w;
        let s = c.params;
        let invalid = status::INVALID;
        let charge = match c.op {
            op::SHAPE | op::COLLIDER if c.kind != 0 => data.len(),
            op::COLLIDER => self.ids.geometry.get(&c.b).copied().unwrap_or(0),
            op::SOFT => {
                let rows = if c.kind == kind::SOFT_ROPE {
                    1
                } else {
                    c.b as usize
                };
                let layers = if c.kind == kind::VOLUME {
                    s[2] as usize
                } else {
                    1
                };
                (c.a as usize)
                    .saturating_mul(rows)
                    .saturating_mul(layers)
                    .saturating_mul(32)
            }
            _ => 0,
        };
        if charge > abi::MAX_FLOATS - self.ids.geometry_used {
            return Err(status::FULL);
        }
        budget.grow(self.ids.bytes(1, charge, self.ids.debug))?;
        let obj = match c.op {
            op::BODY => {
                let mut b = match c.kind {
                    kind::FIXED => RigidBodyBuilder::fixed(),
                    kind::DYNAMIC => RigidBodyBuilder::dynamic(),
                    kind::POSITION => RigidBodyBuilder::kinematic_position_based(),
                    kind::VELOCITY => RigidBodyBuilder::kinematic_velocity_based(),
                    _ => return Err(invalid),
                }
                .pose(pose(c.p, c.q))
                .linvel(vec(c.v))
                .angvel(angular(c.w))
                .linear_damping(s[0].max(0.))
                .angular_damping(s[1].max(0.))
                .ccd_enabled(c.flags & flag::CCD != 0)
                .can_sleep(c.flags & flag::NO_SLEEP == 0)
                .sleeping(c.flags & flag::SLEEPING != 0)
                .gravity_scale(if c.a != 0 { s[3] } else { 1.0 })
                .user_data(id as u128);
                if c.flags & flag::LOCK_ROTATION != 0 {
                    b = b.lock_rotations();
                }
                if s[2] > 0. {
                    b = b.additional_mass(s[2]);
                }
                Object::Body(w.insert_body(b))
            }
            op::SHAPE => Object::Shape(shape(c, data)?),
            op::COLLIDER => {
                let parent = if c.a == 0 {
                    None
                } else {
                    Some(self.ids.body(c.a)?)
                };
                let sh = if c.kind == 0 {
                    self.ids.shape(c.b)?
                } else {
                    shape(c, data)?
                };
                let mut b = ColliderBuilder::new(sh)
                    .position(pose(c.p, c.q))
                    .sensor(c.flags & flag::SENSOR != 0)
                    .friction(s[3].max(0.))
                    .restitution(s[4].max(0.))
                    .contact_force_event_threshold(s[6].max(0.))
                    .user_data(id as u128);
                if s[5] > 0. {
                    b = b.density(s[5]);
                }
                let mut events = ActiveEvents::empty();
                if c.flags & flag::EVENTS != 0 {
                    events |= ActiveEvents::COLLISION_EVENTS;
                }
                if c.flags & flag::FORCES != 0 {
                    events |= ActiveEvents::CONTACT_FORCE_EVENTS;
                }
                if c.flags & flag::HOOKS != 0 {
                    b = b.active_hooks(ActiveHooks::all());
                }
                Object::Collider(w.insert_collider(b.active_events(events), parent))
            }
            op::JOINT => {
                let a = self.ids.body(c.a)?;
                let b = self.ids.body(c.b)?;
                if a == b {
                    return Err(invalid);
                }
                let mut j = match c.kind {
                    kind::HINGE => GenericJoint::new(JointAxesMask::LOCKED_REVOLUTE_AXES),
                    kind::SLIDER => GenericJoint::new(JointAxesMask::LOCKED_PRISMATIC_AXES),
                    kind::WELD => GenericJoint::new(JointAxesMask::LOCKED_FIXED_AXES),
                    kind::SPHERICAL => GenericJoint::new(JointAxesMask::LIN_AXES),
                    kind::SPRING => {
                        SpringJoint::new(s[0].max(0.), positive(s[1])?, s[2].max(0.)).into()
                    }
                    kind::ROPE => RopeJoint::new(positive(s[0])?).into(),
                    _ => return Err(invalid),
                };
                j.set_local_anchor1(vec(c.p)).set_local_anchor2(vec(c.q));
                if c.kind == kind::SLIDER || c.kind == kind::HINGE {
                    j.set_local_axis1(axis(c.v)).set_local_axis2(axis(c.v));
                    if c.flags & flag::LIMITS != 0 {
                        if s[0] > s[1] {
                            return Err(invalid);
                        }
                        j.set_limits(
                            if c.kind == kind::SLIDER {
                                JointAxis::LinX
                            } else {
                                JointAxis::AngX
                            },
                            [s[0], s[1]],
                        );
                    }
                }
                if c.flags & flag::MULTIBODY != 0 {
                    if matches!(c.kind, kind::SPRING | kind::ROPE) {
                        return Err(invalid);
                    }
                    Object::Multi(w.insert_multibody_joint(a, b, j).ok_or(invalid)?)
                } else {
                    Object::Joint(w.insert_impulse_joint(a, b, j))
                }
            }
            op::SOFT => {
                let n = c.a as usize;
                let m = c.b as usize;
                if !(2..=16384).contains(&n) || m > 16384 || n * m > 32768 {
                    return Err(invalid);
                }
                let mut b = if c.kind == kind::SOFT_ROPE {
                    if vec(c.p) == vec(c.v) {
                        return Err(invalid);
                    }
                    SoftBodyBuilder::rope(vec(c.p), vec(c.v), n)
                } else {
                    if m < 2 {
                        return Err(invalid);
                    }
                    soft_builder(c, n, m)?
                };
                if c.flags & flag::FEM != 0 {
                    b = b.solver(SoftBodySolver::Fem);
                }
                if s[0] > 0. {
                    b = b.tear_strain(s[0]);
                }
                if s[1] > 0. {
                    b = b.tear_force(s[1]);
                }
                Object::Soft(
                    w.insert_soft_body(b.user_data(id as u128)),
                    c.flags & flag::STREAM != 0,
                )
            }
            op::CHARACTER => {
                let mut k = KinematicCharacterController::default();
                if vec(c.v).length_squared() > 0. {
                    k.up = axis(c.v);
                }
                if s[0] > 0. {
                    k.offset = rapier::control::CharacterLength::Absolute(s[0]);
                }
                Object::Character(k)
            }
            op::PID => Object::Pid(PidController::new(
                s[0],
                if c.flags & flag::PD != 0 { 0. } else { s[1] },
                s[2],
                AxesMask::all(),
            )),
            op::VEHICLE => Object::Vehicle(Box::new(vehicle(self.ids.body(c.a)?)?)),
            _ => return Err(invalid),
        };
        self.ids.last = id;
        if charge > 0 {
            self.ids.geometry.insert(id, charge);
            self.ids.geometry_used += charge;
        }
        match obj {
            Object::Soft(_, true) => {
                self.ids.streams.insert(id);
            }
            Object::Vehicle(_) => {
                self.ids.vehicles.insert(id);
            }
            _ => (),
        }
        self.ids.map.insert(id, obj);
        Ok(id)
    }

    fn remove(&mut self, id: u32) -> Result<(), u32> {
        let w = &mut self.w;
        match self.ids.map.remove(&id).ok_or(status::STALE)? {
            Object::Body(h) => {
                w.remove_body(h).ok_or(status::STALE)?;
                self.ids.map.retain(|_, o| match o {
                    Object::Collider(h) => w.colliders.contains(*h),
                    Object::Joint(h) => w.impulse_joints.get(*h).is_some(),
                    Object::Multi(h) => w.multibody_joints.get(*h).is_some(),
                    Object::Vehicle(v) => !uses(v, h),
                    _ => true,
                });
                self.ids
                    .vehicles
                    .retain(|key| self.ids.map.contains_key(key));
                self.ids
                    .geometry
                    .retain(|key, _| self.ids.map.contains_key(key));
                self.ids.geometry_used = self.ids.geometry.values().sum();
            }
            Object::Collider(h) => {
                w.remove_collider(h).ok_or(status::STALE)?;
            }
            Object::Joint(h) => {
                w.remove_impulse_joint(h).ok_or(status::STALE)?;
            }
            Object::Multi(h) => w.remove_multibody_joint(h),
            Object::Soft(h, _) => {
                w.remove_soft_body(h).ok_or(status::STALE)?;
            }
            _ => (),
        }
        self.ids.streams.remove(&id);
        self.ids.vehicles.remove(&id);
        self.ids.geometry_used -= self.ids.geometry.remove(&id).unwrap_or(0);
        Ok(())
    }
}
impl Simulation for Scene {
    fn save(&self) -> Result<Box<dyn Saved>, u32> {
        Ok(Box::new(Image {
            bytes: postcard::to_stdvec(&self.w).map_err(|_| status::FAILED)?,
            ids: self.ids.clone(),
        }))
    }

    fn command(
        &mut self,
        c: &Command,
        data: &[f32],
        events: &Recorder,
        dt: f32,
        budget: &mut Charge,
    ) -> Result<ResultRecord, u32> {
        let mut r = ResultRecord {
            id: c.id,
            ..Default::default()
        };
        let w = &mut self.w;
        let s = c.params;
        let invalid = status::INVALID;
        let stale = status::STALE;
        let p = vec(c.p);
        let v = vec(c.v);
        let mut filter = QueryFilter::default();
        if c.flags & flag::EXCLUDE_SENSORS != 0 {
            filter = filter.exclude_sensors();
        }
        match c.op {
            op::BODY
            | op::SHAPE
            | op::COLLIDER
            | op::JOINT
            | op::SOFT
            | op::CHARACTER
            | op::PID
            | op::VEHICLE => {
                r.id = self.create(c, data, budget)?;
            }
            op::GRAVITY => w.gravity = p,
            op::TUNE => {
                if !(1..=32).contains(&c.a) || c.b > 16 {
                    return Err(invalid);
                }
                w.integration_parameters.num_solver_iterations = c.a as usize;
                w.integration_parameters.max_ccd_substeps = c.b as usize;
                if s[0] > 0. {
                    w.integration_parameters.length_unit = s[0];
                }
            }
            op::REMOVE => self.remove(c.id)?,
            op::DEBUG => {budget.grow(self.ids.bytes(0,0,c.a != 0))?; self.ids.debug = c.a != 0;},
            op::GROUPS => {
                let h = self.ids.collider(c.id)?;
                let collider = w.colliders.get_mut(h).ok_or(stale)?;
                collider.set_collision_groups(InteractionGroups::new(
                    Group::from_bits_retain(c.a),
                    Group::from_bits_retain(c.b),
                    InteractionTestMode::And,
                ));
            }
            op::MATERIAL => {
                let h = self.ids.collider(c.id)?;
                let b = w.colliders.get_mut(h).ok_or(stale)?;
                b.set_friction(s[0].max(0.));
                b.set_restitution(s[1].max(0.));
                b.set_sensor(c.flags & flag::SENSOR != 0);
            }
            op::GET
            | op::POSE
            | op::VELOCITY
            | op::IMPULSE
            | op::FORCE
            | op::KINEMATIC
            | op::SLEEP
            | op::TORQUE
            | op::RESET
            | op::SET_FLAGS => {
                let h = self.ids.body(c.id)?;
                let b = w.bodies.get_mut(h).ok_or(stale)?;
                match c.op {
                    op::GET => r = body_record(c.id, b),
                    op::POSE => {
                        match c.a {
                            1 => b.set_translation(p, c.b == 0),
                            2 => b.set_rotation(rot(c.q), c.b == 0),
                            _ => b.set_position(pose(c.p, c.q), c.b == 0),
                        }
                        self.teleports.insert(c.id);
                    }
                    op::KINEMATIC => b.set_next_kinematic_position(pose(c.p, c.q)),
                    op::VELOCITY => {
                        if c.a != 2 {
                            b.set_linvel(v, c.b == 0);
                        }
                        if c.a != 1 {
                            b.set_angvel(angular(c.w), c.b == 0);
                        }
                    }
                    op::IMPULSE if c.flags & flag::AT_POINT != 0 => {
                        b.apply_impulse_at_point(v, p, c.b == 0)
                    }
                    op::IMPULSE => b.apply_impulse(v, c.b == 0),
                    op::FORCE if c.flags & flag::AT_POINT != 0 => {
                        b.add_force_at_point(v, p, c.b == 0)
                    }
                    op::FORCE => b.add_force(v, c.b == 0),
                    op::RESET => {
                        b.reset_forces(true);
                        b.reset_torques(true);
                    }
                    op::TORQUE if c.a != 0 => b.apply_torque_impulse(angular(c.w), true),
                    op::TORQUE => b.add_torque(angular(c.w), true),
                    op::SET_FLAGS => {
                        b.enable_ccd(c.flags & flag::CCD != 0);
                        b.lock_rotations(c.flags & flag::LOCK_ROTATION != 0, true);
                        b.set_gravity_scale(s[0], true);
                    }
                    _ => {
                        if c.a != 0 {
                            b.sleep();
                        } else {
                            b.wake_up(c.b == 0);
                        }
                    }
                }
            }
            op::MOTOR | op::LIMITS => {
                let j = match self.ids.map.get(&c.id) {
                    Some(Object::Joint(h)) => {
                        &mut w.impulse_joints.get_mut(*h, true).ok_or(stale)?.data
                    }
                    Some(Object::Multi(h)) => {
                        let (m, i) = w.multibody_joints.get_mut(*h).ok_or(stale)?;
                        &mut m.link_mut(i).ok_or(stale)?.joint.data
                    }
                    _ => return Err(stale),
                };
                let axis = if c.a == 0 {
                    JointAxis::AngX
                } else {
                    JointAxis::LinX
                };
                if c.op == op::MOTOR {
                    j.set_motor(axis, s[0], s[1], s[2].max(0.), s[3].max(0.));
                    if s[4] > 0. {
                        j.set_motor_max_force(axis, s[4]);
                    }
                } else {
                    if s[0] > s[1] {
                        return Err(invalid);
                    }
                    j.set_limits(axis, [s[0], s[1]]);
                }
            }
            op::IK => {
                let Some(Object::Multi(h)) = self.ids.map.get(&c.id) else {
                    return Err(stale);
                };
                let (m, i) = w.multibody_joints.get_mut(*h).ok_or(stale)?;
                m.forward_kinematics(&w.bodies, true);
                let mut d = rapier::na::DVector::zeros(m.ndofs());
                m.inverse_kinematics(
                    &w.bodies,
                    i,
                    &Default::default(),
                    &pose(c.p, c.q),
                    |_| true,
                    &mut d,
                );
                m.apply_displacements(d.as_slice());
                m.forward_kinematics(&w.bodies, true);
                m.update_rigid_bodies(&mut w.bodies, true);
            }
            op::RAY | op::PROJECT | op::SHAPE_CAST | op::INTERSECT | op::AABB => {
                if c.a != 0 {
                    filter = filter.exclude_rigid_body(self.ids.body(c.a)?);
                }
                let miss = status::NOT_FOUND;
                let hit = match c.op {
                    op::RAY => {
                        if v.length_squared() < 1e-14 {
                            return Err(invalid);
                        }
                        let (h, hit) = w
                            .cast_ray_and_get_normal(&Ray::new(p, v), positive(s[0])?, true, filter)
                            .ok_or(miss)?;
                        r.p = out(p + v * hit.time_of_impact);
                        r.p[3] = hit.time_of_impact;
                        r.v = out(hit.normal);
                        h
                    }
                    op::PROJECT => {
                        let (h, hit) = w
                            .project_point(p, positive(s[0])?, true, filter)
                            .ok_or(miss)?;
                        r.p = out(hit.point);
                        r.b = hit.is_inside as u32;
                        h
                    }
                    op::AABB => {
                        if v.cmplt(p).any() {
                            return Err(invalid);
                        }
                        w.intersect_aabb_conservative(Aabb::new(p, v), filter)
                            .next()
                            .ok_or(miss)?
                            .0
                    }
                    _ => {
                        let sh = self.ids.shape(c.b)?;
                        let position = pose(c.p, c.q);
                        if c.op == op::INTERSECT {
                            let hit = w
                                .intersect_shape(position, sh.as_ref(), filter)
                                .next()
                                .ok_or(miss)?
                                .0;
                            hit
                        } else {
                            let (h, hit) = w
                                .cast_shape(
                                    &position,
                                    v,
                                    sh.as_ref(),
                                    ShapeCastOptions::with_max_time_of_impact(positive(s[0])?),
                                    filter,
                                )
                                .ok_or(miss)?;
                            r.p = out(hit.witness1);
                            r.p[3] = hit.time_of_impact;
                            r.v = out(hit.normal1);
                            h
                        }
                    }
                };
                let collider = &w.colliders[hit];
                r.id = collider.user_data as u32;
                r.a = collider
                    .parent()
                    .map_or(0, |h| w.bodies[h].user_data as u32);
            }
            op::CONTACT => {
                let a = self.ids.collider(c.a)?;
                let b = self.ids.collider(c.b)?;
                if let Some(pair) = w.contact_pair(a, b) {
                    r.a = pair.has_any_active_contact() as u32;
                    r.v = out(pair.total_impulse());
                } else {
                    r.a = w.intersection_pair(a, b).unwrap_or(false) as u32;
                }
            }
            op::PIN
            | op::TEAR
            | op::PARTICLE
            | op::SOFT_TARGET
            | op::SOFT_IMPULSE
            | op::ATTACH
            | op::CUT
            | op::VOLUME => {
                let h = self.ids.soft(c.id)?;
                let b = w.soft_bodies.get_mut(h).ok_or(stale)?;
                let i = c.a as usize;
                match c.op {
                    op::VOLUME => {
                        if s[0] > 0. {
                            b.set_volume_factor(s[0]);
                        }
                        r.p[0] = b.volume();
                    }
                    op::TEAR | op::CUT => {
                        let event = if c.op == op::TEAR {
                            if i >= b.edges().len() {
                                return Err(invalid);
                            }
                            w.tear_soft_body(h, &[c.a], &[])
                        } else {
                            w.cut_soft_body(h, &blade(c))
                        };
                        if event.is_some() {
                            events.push(kind::TEAR, c.id, 0, 0, [0.; 4]);
                            r.a = 1;
                        }
                    }
                    _ if i >= b.particles().len() => return Err(invalid),
                    op::PIN => b.set_particle_pinned(i, c.b != 0),
                    op::ATTACH => b.attach_particle(i, self.ids.body(c.b)?, &w.bodies),
                    op::SOFT_TARGET => b.set_particle_kinematic_target(i, p),
                    op::SOFT_IMPULSE => b.apply_particle_impulse(i, v, true),
                    _ => {
                        r.p = out(b.particles()[i].position());
                        r.v = out(b.particles()[i].velocity());
                        r.a = b.particles().len() as u32;
                    }
                }
            }
            op::MOVE => {
                let Some(Object::Character(k)) = self.ids.map.get(&c.id) else {
                    return Err(stale);
                };
                let sh = self.ids.shape(c.b)?;
                if c.a != 0 {
                    filter = filter.exclude_rigid_body(self.ids.body(c.a)?);
                }
                let movement = k.move_shape(
                    dt,
                    &w.query_pipeline_with_filter(filter),
                    sh.as_ref(),
                    &pose(c.p, c.q),
                    v,
                    |_| {
                        r.b += 1;
                    },
                );
                r.v = out(movement.translation);
                r.a = movement.grounded as u32;
            }
            op::CORRECT => {
                let h = self.ids.body(c.a)?;
                let Some(Object::Pid(k)) = self.ids.map.get_mut(&c.id) else {
                    return Err(stale);
                };
                let delta = k.rigid_body_correction(
                    dt,
                    &w.bodies[h],
                    pose(c.p, c.q),
                    RigidBodyVelocity {
                        linvel: v,
                        angvel: angular(c.w),
                    },
                );
                r.v = out(delta.linvel);
                r.w = spin(delta.angvel);
            }
            op::WHEEL | op::DRIVE | op::WHEEL_STATE => {
                let Some(Object::Vehicle(car)) = self.ids.map.get_mut(&c.id) else {
                    return Err(stale);
                };
                vehicle_command(car, w, c, &mut r)?;
            }
            _ => return Err(status::UNSUPPORTED),
        }
        Ok(r)
    }

    fn step(&mut self, dt: f32, detect: bool, events: &Recorder, hooks: &Hooks) {
        let w = &mut self.w;
        w.integration_parameters.dt = dt;
        if detect {
            w.detect_collisions(hooks, events);
        } else {
            for id in &self.ids.vehicles {
                if let Some(Object::Vehicle(v)) = self.ids.map.get_mut(id) {
                    update_vehicle(v, w, dt);
                }
            }
            w.step_with_events(hooks, events);
        }
    }

    fn publish(&mut self, outgoing: &mut Published, prev: &Published) {
        let w = &self.w;
        for (_, body) in w.rigid_bodies() {
            let id = body.user_data as u32;
            if id == 0 {
                continue;
            }
            let r = body_record(id, body);
            let mut state = BodyState {
                id,
                p: r.p,
                q: r.q,
                v: r.v,
                w: r.w,
                previous: r.p,
                rotation0: r.q,
                flags: if body.is_sleeping() {
                    flag::SLEEPING
                } else {
                    0
                },
            };
            if !body.is_sleeping() && body.is_dynamic() {
                outgoing.info.active += 1;
            }
            if !self.teleports.contains(&id) {
                let index = outgoing.bodies.len();
                if let Some(old) = prev.bodies.get(index).filter(|s| s.id == id) {
                    if prev.info.tick == outgoing.info.tick {
                        state.previous = old.previous;
                        state.rotation0 = old.rotation0;
                    } else {
                        state.previous = old.p;
                        state.rotation0 = old.q;
                    }
                }
            }
            outgoing.bodies.push(state);
        }
        self.teleports.clear();
        for &id in &self.ids.streams {
            if let Some(Object::Soft(h, true)) = self.ids.map.get(&id) {
                if let Some(b) = w.soft_bodies.get(*h) {
                    for (index, point) in b.particles().iter().enumerate() {
                        outgoing.particles.push(Particle {
                            id,
                            index: index as u32,
                            p: out(point.position()),
                        });
                    }
                }
            }
        }
        if self.ids.debug {
            w.debug_render(
                &mut DebugRenderPipeline::default(),
                &mut Lines(&mut outgoing.lines),
            );
        }
    }
}
struct Lines<'a>(&'a mut Vec<Line>);
impl DebugRenderBackend for Lines<'_> {
    fn draw_line(&mut self, _: DebugRenderObject, a: Vector, b: Vector, color: DebugColor) {
        if self.0.len() < 65536 {
            self.0.push(Line {
                from: out(a),
                to: out(b),
                color,
            });
        }
    }
}
fn collider_id(cols: &ColliderSet, h: ColliderHandle) -> u32 {
    cols.get(h).map_or(0, |c| c.user_data as u32)
}
impl EventHandler for Recorder<'_> {
    fn handle_collision_event(
        &self,
        _: &RigidBodySet,
        cols: &ColliderSet,
        e: CollisionEvent,
        _: Option<&ContactPair>,
    ) {
        self.push(
            if e.started() { kind::START } else { kind::STOP },
            collider_id(cols, e.collider1()),
            collider_id(cols, e.collider2()),
            e.sensor() as u32 | ((e.removed() as u32) << 1),
            [0.; 4],
        );
    }
    fn handle_contact_force_event(
        &self,
        _: f32,
        _: &RigidBodySet,
        cols: &ColliderSet,
        pair: &ContactPair,
        f: f32,
    ) {
        let mut v = out(pair.total_impulse());
        v[3] = f;
        self.push(
            kind::FORCE,
            collider_id(cols, pair.collider1),
            collider_id(cols, pair.collider2),
            0,
            v,
        );
    }
    fn handle_soft_body_tear_event(&self, bodies: &SoftBodySet, e: &SoftBodyTearEvent) {
        self.push(
            kind::TEAR,
            bodies.get(e.soft_body).map_or(0, |b| b.user_data as u32),
            0,
            0,
            [0.; 4],
        );
    }
}

fn contact(
    kind: u32,
    cols: &ColliderSet,
    bodies: &RigidBodySet,
    a: ColliderHandle,
    b: ColliderHandle,
) -> Contact {
    let parent = |h| {
        cols.get(h)
            .and_then(|c| c.parent())
            .and_then(|h| bodies.get(h))
            .map_or(0, |b| b.user_data as u32)
    };
    Contact {
        kind,
        accept: 1,
        a: collider_id(cols, a),
        b: collider_id(cols, b),
        body_a: parent(a),
        body_b: parent(b),
        ..Default::default()
    }
}
impl PhysicsHooks for Hooks<'_> {
    fn filter_contact_pair(&self, c: &PairFilterContext) -> Option<SolverFlags> {
        let mut record = contact(
            kind::FILTER,
            c.colliders,
            c.bodies,
            c.collider1,
            c.collider2,
        );
        self.invoke(&mut record);
        match record.accept {
            0 => None,
            2 => Some(SolverFlags::empty()),
            _ => Some(SolverFlags::COMPUTE_RIGID_IMPULSES),
        }
    }
    fn filter_intersection_pair(&self, c: &PairFilterContext) -> bool {
        let mut record = contact(
            kind::SENSOR,
            c.colliders,
            c.bodies,
            c.collider1,
            c.collider2,
        );
        self.invoke(&mut record);
        record.accept != 0
    }
    fn modify_solver_contacts(&self, c: &mut ContactModificationContext) {
        if self.hook.is_none() {
            return;
        }
        let mut record = contact(
            kind::MODIFY,
            c.colliders,
            c.bodies,
            c.collider1,
            c.collider2,
        );
        if let Some(m) = c.rigid_mut() {
            record.normal = out(*m.normal);
            record.friction = *m.friction;
            record.restitution = *m.restitution;
            if let Some(first) = m.solver_contacts.first() {
                record.point = out(first.anchor1);
                record.tangent = out(first.tangent_velocity);
            }
            self.invoke(&mut record);
            if record.accept == 0 {
                m.solver_contacts.clear();
                return;
            }
            *m.friction = record.friction.clamp(0., 1e4);
            *m.restitution = record.restitution.clamp(0., 1e4);
            for point in m.solver_contacts.iter_mut() {
                point.tangent_velocity = vec(record.tangent);
            }
        }
    }
}
