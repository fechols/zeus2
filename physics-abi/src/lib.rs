//! Fixed-width records for Zeus physics. Array components are XYZW, metres,
//! seconds and radians. Integer ids are local to a world and never recycled.
#![no_std]

pub const MAX_COMMANDS: usize = 4096;
pub const MAX_FLOATS: usize = 1 << 20;
pub const MAX_STEPS: u32 = 240;
pub const MAX_EVENTS: usize = 8192;
pub const MAX_WORLDS: usize = 32;
pub const MAX_TICKETS: usize = 256;

// Append only. The generator consumes the very same names and numbers.
macro_rules! table {
    ($name:ident { $($key:ident = $n:expr),* $(,)? }) => {
        pub mod $name {
            $(pub const $key: u32 = $n;)*
            pub const ALL: &[(&str,u32)] = &[$((stringify!($key), $n)),*];
        }
    }
}
table!(call {
    NEW=1, FREE=2, SUBMIT=3, POLL=4, RESULTS=5, RELEASE=6,
    READ=7, EVENTS=8, CAPTURE=9, RESTORE=10, LINES=11, PARTICLES=12,
    HOOK=13,
});
table!(status {
    OK=0, PENDING=1, INVALID=2, STALE=3, FULL=4, MEMORY=5, BUSY=6,
    FAILED=7, CLOSED=8, NOT_FOUND=9, HOOK_FAILED=10, UNSUPPORTED=11,
});
table!(op {
    GRAVITY=1, RUN=2, PAUSE=3, TIMESTEP=4, BODY=5, COLLIDER=6,
    REMOVE=7, POSE=8, VELOCITY=9, IMPULSE=10, FORCE=11, KINEMATIC=12,
    SLEEP=13, GET=14, JOINT=15, MOTOR=16, IK=17, DETECT=18, RAY=19,
    PROJECT=20, SHAPE_CAST=21, INTERSECT=22, CONTACT=23, SOFT=24,
    PIN=25, TEAR=26, PARTICLE=27, CHARACTER=28, MOVE=29, PID=30,
    CORRECT=31, VEHICLE=32, WHEEL=33, DRIVE=34, DEBUG=35, TUNE=36,
    SOFT_TARGET=37, SOFT_IMPULSE=38, ATTACH=39, TORQUE=40, RESET=41,
    WHEEL_STATE=42, LIMITS=43, SET_FLAGS=44, SHAPE=45, CUT=46,
    MATERIAL=47, AABB=48, VOLUME=49, GROUPS=50,
});
table!(kind {
    DYNAMIC=0, FIXED=1, POSITION=2, VELOCITY=3,
    BALL=1, BOX=2, CAPSULE=3, CYLINDER=4, CONE=5, HULL=6, MESH=7,
    HEIGHTFIELD=8, VOXELS=9, COMPOUND=10, LINE=11, HALFSPACE=12,
    HINGE=1, SLIDER=2, WELD=3, SPRING=4, ROPE=5, SPHERICAL=6,
    SOFT_ROPE=1, GRID=2, CLOTH=3, VOLUME=4,
    START=1, STOP=2, FORCE=3, TEAR=4, FILTER=5, SENSOR=6, MODIFY=7,
});
table!(flag {
    CCD=1, NO_SLEEP=2, LOCK_ROTATION=4, SENSOR=8, EVENTS=16, FORCES=32,
    HOOKS=64, MULTIBODY=128, LIMITS=256, FEM=512, STREAM=1024,
    AT_POINT=2048, EXCLUDE_SENSORS=4096, PD=8192, SLEEPING=16384,
});

// All wire types consist of plain bit patterns. Bytemuck rejects implicit
// padding, and the SDK asserts the same sizes in both Wasm data models.
macro_rules! record {
    ($ty:ident { $($field:ident : $t:ty),* $(,)? }) => {
        #[repr(C)]
        #[derive(Clone,Copy,Debug,Default,PartialEq,bytemuck::Pod,bytemuck::Zeroable)]
        pub struct $ty { $(pub $field: $t,)* }
        impl $ty {
            pub const FIELDS: &[(&str,&str)] = &[$((stringify!($field),stringify!($t))),*];
        }
    }
}
record!(Command {
    op: u32,
    id: u32,
    a: u32,
    b: u32,
    kind: u32,
    flags: u32,
    offset: u32,
    len: u32,
    p: [f32; 4],
    q: [f32; 4],
    v: [f32; 4],
    w: [f32; 4],
    params: [f32; 8],
});
record!(ResultRecord {
    status: u32,
    id: u32,
    a: u32,
    b: u32,
    p: [f32; 4],
    q: [f32; 4],
    v: [f32; 4],
    w: [f32; 4],
});
record!(BodyState {
    id: u32,
    flags: u32,
    previous: [f32; 4],
    rotation0: [f32; 4],
    p: [f32; 4],
    q: [f32; 4],
    v: [f32; 4],
    w: [f32; 4],
});
record!(Frame {
    tick: u64,
    time_us: u64,
    dropped_us: u64,
    step_us: u64,
    count: u32,
    particles: u32,
    lines: u32,
    hz: u32,
    queue: u32,
    lost_events: u32,
    error: u32,
    active: u32,
});
record!(Event {
    tick: u64,
    kind: u32,
    a: u32,
    b: u32,
    flags: u32,
    value: [f32; 4],
});
record!(Line {
    from: [f32; 4],
    to: [f32; 4],
    color: [f32; 4]
});
record!(Particle {
    id: u32,
    index: u32,
    p: [f32; 4]
});
record!(Contact {
    kind: u32,
    a: u32,
    b: u32,
    accept: u32,
    normal: [f32; 4],
    point: [f32; 4],
    tangent: [f32; 4],
    friction: f32,
    restitution: f32,
    body_a: u32,
    body_b: u32,
});
