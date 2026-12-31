use rapier3d as rapier;
include!("scene.rs");

fn vec(a: V) -> Vector {
    Vector::new(a[0], a[1], a[2])
}
fn out(a: Vector) -> V {
    [a.x, a.y, a.z, 0.]
}
fn angular(a: V) -> Vector {
    vec(a)
}
fn spin(a: Vector) -> V {
    out(a)
}
fn rot(a: V) -> Rotation {
    let q = Rotation::from_xyzw(a[0], a[1], a[2], a[3]);
    if q.length_squared() < 1e-12 {
        Rotation::IDENTITY
    } else {
        q.normalize()
    }
}
fn rotation(a: Rotation) -> V {
    a.to_array()
}
fn cuboid(a: V) -> SharedShape {
    SharedShape::cuboid(a[0], a[1], a[2])
}
fn heightfield(data: &[f32], scale: Vector, n: usize) -> Result<SharedShape, u32> {
    if n < 2 || data.len() < n * 2 || data.len() % n != 0 {
        return Err(status::INVALID);
    }
    Ok(SharedShape::heightfield(
        rapier::parry::utils::Array2::new(n, data.len() / n, data.to_vec()),
        scale,
    ))
}
fn blade(c: &Command) -> [Vector; 3] {
    [vec(c.p), vec(c.v), vec(c.w)]
}
fn special_shape(c: &Command) -> Result<SharedShape, u32> {
    let s = c.params;
    match c.kind {
        kind::CONE => Ok(SharedShape::cone(positive(s[0])?, positive(s[1])?)),
        kind::CYLINDER => Ok(SharedShape::cylinder(positive(s[0])?, positive(s[1])?)),
        _ => Err(status::UNSUPPORTED),
    }
}
fn soft_builder(c: &Command, n: usize, m: usize) -> Result<SoftBodyBuilder, u32> {
    if c.kind == kind::CLOTH && vec(c.v).cross(vec(c.w)).length_squared() > 1e-12 {
        return Ok(SoftBodyBuilder::cloth(vec(c.p), vec(c.v), vec(c.w), n, m));
    }
    let l = c.params[2] as usize;
    if c.kind != kind::VOLUME || vec(c.v).min_element() <= 0. || l < 2 || l > 32768 / (n * m) {
        return Err(status::INVALID);
    }
    Ok(SoftBodyBuilder::cuboid(vec(c.p), vec(c.v), n, m, l))
}

type Vehicle = rapier::control::DynamicRayCastVehicleController;
fn vehicle(h: RigidBodyHandle) -> Result<Vehicle, u32> {
    Ok(Vehicle::new(h))
}
fn uses(car: &Vehicle, h: RigidBodyHandle) -> bool {
    car.chassis == h
}
fn vehicle_command(
    car: &mut Vehicle,
    _: &mut PhysicsWorld,
    c: &Command,
    r: &mut ResultRecord,
) -> Result<(), u32> {
    let s = c.params;
    if c.op == op::WHEEL {
        if car.wheels().len() >= 64 || vec(c.v).cross(vec(c.w)).length_squared() < 1e-12 {
            return Err(status::INVALID);
        }
        r.a = car.wheels().len() as u32;
        let mut tuning = rapier::control::WheelTuning::default();
        if s[2] > 0. {
            tuning.suspension_stiffness = s[2];
        }
        car.add_wheel(
            vec(c.p),
            axis(c.v),
            axis(c.w),
            positive(s[0])?,
            positive(s[1])?,
            &tuning,
        );
    } else {
        r.v[3] = car.current_vehicle_speed;
        let wheel = car
            .wheels_mut()
            .get_mut(c.a as usize)
            .ok_or(status::INVALID)?;
        if c.op == op::DRIVE {
            wheel.engine_force = s[0];
            wheel.steering = s[1];
            wheel.brake = s[2].max(0.);
        }
        r.p = out(wheel.center());
        r.p[3] = wheel.rotation;
        r.a = wheel.raycast_info().is_in_contact as u32;
    }
    Ok(())
}
fn update_vehicle(v: &mut Vehicle, w: &mut PhysicsWorld, dt: f32) {
    let q = w.broad_phase.as_query_pipeline_mut(
        w.narrow_phase.query_dispatcher(),
        &mut w.bodies,
        &mut w.colliders,
        QueryFilter::default().exclude_rigid_body(v.chassis),
    );
    v.update_vehicle(dt, q);
}
