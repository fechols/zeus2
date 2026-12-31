use rapier2d as rapier;
include!("scene.rs");

fn vec(a: V) -> Vector {
    Vector::new(a[0], a[1])
}
fn out(a: Vector) -> V {
    [a.x, a.y, 0., 0.]
}
fn angular(a: V) -> f32 {
    a[0]
}
fn spin(a: f32) -> V {
    [a, 0., 0., 0.]
}
fn rot(a: V) -> Rotation {
    Rotation::new(a[0])
}
fn rotation(a: Rotation) -> V {
    [a.angle(), 0., 0., 0.]
}
fn cuboid(a: V) -> SharedShape {
    SharedShape::cuboid(a[0], a[1])
}
fn heightfield(data: &[f32], scale: Vector, _: usize) -> Result<SharedShape, u32> {
    if data.len() < 2 {
        return Err(status::INVALID);
    }
    Ok(SharedShape::heightfield(data.to_vec(), scale))
}
fn blade(c: &Command) -> [Vector; 2] {
    [vec(c.p), vec(c.v)]
}
fn special_shape(_: &Command) -> Result<SharedShape, u32> {
    Err(status::UNSUPPORTED)
}
fn soft_builder(c: &Command, n: usize, m: usize) -> Result<SoftBodyBuilder, u32> {
    if c.kind != kind::GRID || vec(c.v).min_element() <= 0. {
        return Err(status::INVALID);
    }
    Ok(SoftBodyBuilder::grid(vec(c.p), vec(c.v), n, m))
}
type Vehicle = ();
fn vehicle(_: RigidBodyHandle) -> Result<Vehicle, u32> {
    Err(status::UNSUPPORTED)
}
fn vehicle_command(
    _: &mut Vehicle,
    _: &mut PhysicsWorld,
    _: &Command,
    _: &mut ResultRecord,
) -> Result<(), u32> {
    Err(status::UNSUPPORTED)
}
fn uses(_: &Vehicle, _: RigidBodyHandle) -> bool {
    false
}
fn update_vehicle(_: &mut Vehicle, _: &mut PhysicsWorld, _: f32) {}
