# Native Rapier physics

A **world** is a simulation scene. It owns its gravity, clock, bodies, colliders,
joints, controllers, particles and contact history. Objects can interact only
within the same world. A game could use one 3D world for the level and a
separate 2D world for its pinball minigame. World handles belong to one JS
isolate or WASM address space. WASM pthreads share them. Each Turbo rank
and JS Worker has its own handles.

Zeus runs Rapier 2D and 3D 0.36.1 in native Rust with single-precision math.
The first world starts a physics thread for the cartridge. It serves all ready
worlds in round-robin order, yielding between ticks of multi-step batches.
A costly tick can delay other worlds. Gameplay, rendering and input can keep
running while the solver works. No Rapier binary goes in the cartridge.

The SDK exposes the same [50 operations](#command-reference) to all four
languages. The JS modules also provide descriptors and object handles.
These are Zeus APIs. They use asynchronous submission, so porting synchronous
Rapier examples requires awaiting the appropriate operations.

The SDK includes equivalent falling-ball samples in [C](physics/fall.c),
[C++](physics/fall.cpp) and [Rust](physics/fall.rs). Replace the starter's
source with the corresponding file. Each program logs the ball's position
after 60 ticks in each dimension. In a source checkout, run
`python tools/check-physics.py --widths 32` to build, pack and check
all three with one and two Turbo ranks. Use `--widths 64` with the
[wasm64 toolchain](README.md#native-wasm64).

## JavaScript in V8

```js
import R from "zeus:rapier2d";

const world = new R.World({x: 0, y: -10});
const body = world.createRigidBody(R.RigidBodyDesc.dynamic().setTranslation(0, 4));
world.createCollider(R.ColliderDesc.ball(0.5), body);
world.createCollider(R.ColliderDesc.cuboid(6, 0.2).setTranslation(0, -2));
await world.run(120);

function display() {
    const {x, y} = body.translation();
    // Draw the last completed pose here. No solver wait in this function.
    requestAnimationFrame(display);
}
requestAnimationFrame(display);
```

Use `zeus:rapier3d` for XYZ vectors and XYZW quaternions. Both modules
export `World`, `RigidBodyDesc`, `RigidBody`, `ColliderDesc`, `Collider`,
`Ray`, `EventQueue`, `ActiveEvents`, `op`, `kind`, `flag` and `status`.
The [TypeScript declarations](js/zeus.d.ts) cover the methods and constants.
[Twin Gravity](examples/js-physics/game/main.js) runs both worlds at
120 Hz. Pack its `game` folder directly. Press Space or tap to reset.

```sh
zeus-cart pack sdk/examples/js-physics/game -o gravity.zcart
zeus2 gravity.zcart
```

Object edits accumulate until `await world.flush()`, `step()`, `run()`,
`pause()` or a query submits them. Await each operation before editing that
world again. Other worlds can work concurrently. Pose getters reflect the
last completed sample, refreshed by the event loop in automatic mode.
Use `world.read()` for an immediate copy, `world.debugRender()` after
`world.setDebug(true)`, `world.particles()` for streamed particles, and
`world.events()` to drain events. Check `world.error` if automatic refresh
stops. `world.free()` invalidates all associated objects. The object API
closes a world after a batch failure because partial edits can invalidate
its cached handles.

The lower-level `Zeus.physics.World` accepts the same zero-defaulted records
as the WASM bindings. Its promises return individual command results.
Use it for explicit batching, partial failures or direct access to the ABI.
Each constructor allocates a new world. Keep the handle and its IDs together.

```js
const {op, kind} = Zeus.physics;
const w = new Zeus.physics.World(3);
try {
    const results = await w.submit([
        {op: op.GRAVITY, p: [0, -10, 0]},
        {op: op.BODY, id: 1, p: [0, 4, 0]},
        {op: op.COLLIDER, a: 1, kind: kind.BALL, params: [0.5]}
    ], 60);
    for (const r of results) if (r.status) throw Error("Command failed " + r.status);
    console.log(w.read().bodies[0].position[1]);
} finally {
    w.close();
}
```

## Stepping and completion

New worlds start paused with a 1/60 second timestep. Jobs on one world run
in submission order. Commands execute before the first requested tick.

- **Automatic stepping** starts with `RUN` at an integer rate from 1 to
  1,000 Hz. The first tick is due one interval later. After up to two
  catch-up ticks the worker discards excess whole intervals of elapsed time.
  Check `frame.dropped_us` or `read().dropped`. The solver receives fixed
  timesteps. The cartridge pause clock suspends the worker.
- **Manual stepping** advances exactly 0 to 240 ticks per job. Wait for
  `PAUSE` before requesting positive steps on an automatic world. Otherwise
  the ticket completes with `BUSY`. In JS use `await world.step(queue, n)`
  for the object API or `await w.step(n)` for the command API. A zero-step
  batch is a queue fence and can coincide with a due automatic tick.

Submission copies commands and geometry immediately. A ticket means the
job was accepted. Poll or await it, then inspect one result per command.
A failed command leaves successful edits intact. Releasing a pending ticket
discards its result and the queued work can still run. Dropping a world
closes pending tickets and invalidates its object IDs.

### C on wasm32 and wasm64

Include [rapier2d.h](include/rapier/rapier2d.h) and
[rapier3d.h](include/rapier/rapier3d.h) together. Names begin with `r2` and
`r3` respectively. `sdk/build.sh` links the shims. Use `r2ZeusSubmit`
for batches, `r2ZeusRun(w, hz)` for automatic stepping, `r2ZeusRun(w, 0)`
to pause and `r2ZeusTicks(w, n)` for manual stepping. See the
[complete C cartridge](physics/fall.c).

```c
#include <rapier/rapier2d.h>

ZpTicket launch(R2World *w) {
    ZpCommand edits[] = {
        { .op = ZP_OP_GRAVITY, .p = {0, -10} },
        { .op = ZP_OP_BODY, .id = 1, .p = {0, 4} },
        { .op = ZP_OP_COLLIDER, .a = 1, .kind = ZP_KIND_BALL, .params = {0.5f} },
        { .op = ZP_OP_RUN, .a = 120 }
    };
    return r2ZeusSubmit(w, edits, 4, NULL, 0, 0);
}
```

Call `r2NewWorld()` first. A zero world or ticket indicates failure. Read
`zeusPhysicsStatus()` immediately. Poll with `r2ZeusPoll(t)` until it
leaves `ZP_STATUS_PENDING`. On success, copy results with
`r2ZeusResults(t, results, capacity)`. Always release with `r2ZeusRelease(t)`.
Alternatively, `r2ZeusPromise(t)` transfers ownership to a `WebPromise`.
Take the completed ticket once with `r2ZeusTakeTicket(p)` and release it
after use. The promise releases an untaken ticket. `r2ZeusWait` blocks the
calling guest thread and suits startup and simulation threads.

`r2ZeusRead(w, &frame, bodies, capacity)` copies the latest publication.
The return value counts copied bodies. `frame.count` gives the total,
`frame.active` counts awake dynamic bodies and `frame.queue` counts waiting
jobs. `step_us` measures the last solver call. `r2ZeusInterpolate` takes
a fraction in [0,1] between previous and current poses. Teleports reset
the previous pose. Call `r2FreeWorld(w)` when done.

For a blocking f32 subset select `RAPIER_DIM2` or `RAPIER_DIM3` before
including `<rapier.h>` (default 3D). It provides body descriptors, balls,
boxes, transforms, velocities, forces, sleep and `r2Step(w, NULL, NULL)`.
Use the batched API for the full command set.

### C++23

[rapier.hpp](include/rapier.hpp) provides move-only worlds and tickets.
A `zeus::Future` resolves to a `zeus::Result`. Keep the returned ticket
alive while reading its results. Its destructor releases the native ticket.

```cpp
zeus::Task advance(zeus::rapier3d::World &world) {
    zeus::physics::Command cmd{};
    cmd.op = ZP_OP_BODY;
    cmd.p[1] = 4;
    auto ticket = co_await world.submit({&cmd, 1}, {}, 60);
    zeus::physics::ResultRecord result{};
    if (!ticket || ticket->results({&result, 1}) != 1 || result.status)
        consoleLog("Physics batch failed");
}
```

See the [C++ cartridge](physics/fall.cpp) for parallel submission,
`read`, `snapshot` and `restore`. `run`, `pause`, `flush`, `step`,
`setHook`, `lines`, `particles` and `events` use the same records.

### Rust

Use `zeus::rapier2d`, `zeus::rapier3d` or the const-generic
`zeus::physics::World<D>`. `submit` returns a result immediately.
Awaiting the owned ticket returns a completed ticket through the event
loop. `ticket.poll()` and `ticket.wait()` are also available. Worlds
and tickets release their handles on drop.

```rust
use zeus::rapier2d::{World, Command, ResultRecord, op};

async fn advance(world: &World) {
    let mut cmd = Command { op: op::BODY, ..Default::default() };
    cmd.p[1] = 4.;
    let ticket = world.submit(&[cmd], &[], 60).unwrap().await.unwrap();
    let mut out = [ResultRecord::default()];
    assert_eq!(ticket.results(&mut out).unwrap(), 1);
    assert_eq!(out[0].status, 0);
}
```

See the [Rust cartridge](physics/fall.rs) and
[SDK module](rust/src/physics.rs) for the full signatures.

## Snapshots

A capture is ordered with other work. Wait for `r2ZeusCapture(w)`,
`co_await world.snapshot()`, `world.capture()?.await` or
`await world.snapshot()` in JS. Each restore creates a new paused world.
The capture can be reused until released. JS snapshots have `free()`.
Await the JS object API's `saved.restore()`. Raw JS and WASM restore
operations queue the load first, so await a fence or a step before reading.

The snapshot includes Rapier solver state, object IDs, controllers,
deformables, tick and timestep. It excludes live hooks, event queues,
display history, queued jobs and automatic deadlines. Register hooks again
after restore. Snapshots stay in the running cartridge and provide no
persistent save format or multiplayer synchronization.

## Maintaining the bindings

The source of truth is `physics-abi/src/lib.rs`. In the repository root,
run `cargo test --locked --profile checks -p zeus-physics-abi --test sdk`
to check the C profiles, record layouts, Rust constants and JS tables.
Set `ZEUS_PHYSICS_GENERATE=1` for that command to regenerate them.
Run `python tools/rust-sdk.py --generate` once for each `ZEUS_TARGET`,
update `sdk/js/zeus.d.ts`, then run `python tools/js-api.py` to refresh
the SDK inventory.

## Command reference

The [C records](include/rapier/records.h) and Rust records have
identical layouts on wasm32 and wasm64. Start each
command zeroed. C constants have prefixes `ZP_OP_`, `ZP_KIND_`,
`ZP_FLAG_` and `ZP_STATUS_`. Rust uses modules `op`, `kind`, `flag` and
`status`. One command occupies 128 bytes. All object types share one
per-world ID space. On creation, use zero for the next ID or supply a
strictly increasing positive ID. The result returns it. Creation IDs let
later commands in a single batch refer to earlier objects. IDs are never
recycled. Handles from another world cannot substitute for these local IDs.

Vectors use XY or XYZ, metres, seconds and radians. Pose fields are
`p` for translation and `q` for rotation (angle in element 0 for 2D,
XYZW quaternion in 3D, all zero selects identity). `v` and `w` usually mean
linear and angular velocity. In 2D, angular quantities use element 0.
Below, `s` denotes `params` and indices start at zero. Query rows describe
fields in the corresponding result. Check `status` before reading them.

| Operation | Fields and effect |
| --- | --- |
| GRAVITY, RUN, PAUSE, TIMESTEP | Gravity in `p`. RUN takes Hz in `a` and a zero-step job. TIMESTEP takes seconds in `s[0]` between 0.000001 and 1 while paused. |
| TUNE | `a` solver iterations (1–32), `b` maximum CCD substeps (0–16), optional positive `s[0]` length unit. |
| BODY | Kind DYNAMIC, FIXED, POSITION or VELOCITY. Pose and velocities as above. `s[0..2]` linear damping, angular damping, extra mass. Set `a=1` for custom gravity scale in `s[3]`. Flags CCD, NO_SLEEP, SLEEPING, LOCK_ROTATION. |
| GET | Body `id`. Returns pose and velocities, sleeping in `a`, body type in `b`. |
| POSE, VELOCITY | Replace both components. Set `a=1` for translation or linear velocity only, `a=2` for rotation or angular velocity only. `b=1` preserves sleep. |
| KINEMATIC, SLEEP, SET_FLAGS | Set the next kinematic pose. SLEEP with nonzero `a` sleeps, otherwise wakes. SET_FLAGS replaces CCD, rotation lock and gravity scale (`s[0]`). |
| IMPULSE, FORCE, TORQUE, RESET | World vector `v`, optional AT_POINT and world point `p`. Set `b=1` to preserve sleep for linear forces and impulses. TORQUE uses `w` with nonzero `a` for impulse. Persistent forces and torques last until RESET. |
| REMOVE | Remove `id`. Removing a body invalidates attached collider, joint and vehicle IDs. |
| SHAPE | Make a reusable shape using the geometry table below. |
| COLLIDER | Parent body `a` or zero for world space. Supply geometry inline or set kind zero and `b` to a SHAPE ID. Pose is relative to the parent. `s[3..6]` friction, restitution, density (zero uses the default), force threshold. Flags SENSOR, EVENTS, FORCES, HOOKS. |
| MATERIAL, GROUPS | On a collider `id`, MATERIAL replaces friction, restitution and SENSOR using `s[0..1]` and flags. GROUPS takes 32-bit membership and filter masks in `a,b`, tested both ways. |
| DETECT, CONTACT | Refresh collisions without advancing time. CONTACT takes two collider IDs in `a,b` and returns active contact or sensor intersection in `a`, total contact impulse in `v`. |
| RAY, PROJECT | Origin or point `p`, ray direction `v`, positive maximum time or distance `s[0]`. Result position `p`, ray time `p[3]`, normal `v`, or inside flag `b` for projection. |
| SHAPE_CAST, INTERSECT, AABB | Shape ID `b` and pose. Cast uses displacement `v` and maximum time `s[0]`, returning witness, time and normal like a ray. AABB uses world minimum `p` and maximum `v` for a conservative candidate. |
| DEBUG | Nonzero `a` enables the debug line stream. Read using `r2ZeusLines` / `world.lines`. |

Spatial queries use the last collision update. Submit DETECT after changing
geometry if a query must see it before the next tick. They report one
collider ID, its parent in `a`, or NOT_FOUND. To exclude a body supply its
ID in input `a`. EXCLUDE_SENSORS skips sensors.

### Geometry

`offset` and `len` count floats within the job's shared data array. A
vertex takes two floats in 2D or three in 3D. Lengths and radii are
positive.

| Kind | Parameters |
| --- | --- |
| BALL, BOX | Radius in `s[0]` or half extents in the first two or three entries. |
| CAPSULE | Half height along Y and radius in `s[0..1]`. |
| CYLINDER, CONE | 3D only. Half height and radius in `s[0..1]`. |
| HALFSPACE | Normal in `v`. |
| HULL, LINE | Vertices for a convex hull or open polyline. |
| MESH | `b` vertices followed by triples of zero-based indices represented as integral floats. |
| HEIGHTFIELD | Heights in the data array, scale in the first two or three parameters. In 3D set `b` to the row count and supply column-major data. |
| VOXELS | Cell size in the first two or three parameters and points to voxelize in the data array. |
| COMPOUND | Up to 256 consecutive 12-float child records. Each holds a kind from BALL through CONE, `p[4]`, `q[4]` and three size parameters. |

### Joints, controllers and deformable bodies

| Operation | Fields and effect |
| --- | --- |
| JOINT | Body IDs in `a,b`, local anchors in `p,q`. HINGE or SLIDER uses axis `v` with optional LIMITS flag and min/max in `s[0..1]`. WELD and SPHERICAL constrain both anchors. SPRING takes rest length, stiffness and damping. ROPE takes maximum length. MULTIBODY selects a reduced-coordinate joint for the non-spring, non-rope kinds. |
| MOTOR, LIMITS, IK | Joint `id`. MOTOR takes position, velocity, stiffness, damping and optional force limit. LIMITS takes minimum and maximum. Both use angular X for `a=0`, linear X otherwise. IK moves a multibody link toward the target pose. |
| CHARACTER, MOVE | Create a controller with optional up vector `v` and offset `s[0]`. MOVE uses controller `id`, shape `b`, pose and desired displacement `v`. Optional excluded body `a`. Returns allowed displacement `v`, grounded `a` and collision count `b`. The cart applies the motion. |
| PID, CORRECT | PID takes proportional, integral and derivative gains. PD disables integral gain. CORRECT takes controller `id`, body `a`, target pose and velocities. Returns velocity corrections `v,w`. |
| VEHICLE, WHEEL | 3D raycast car with chassis body `a`. WHEEL takes vehicle `id`, local connection `p`, suspension direction `v`, axle `w`, rest length, radius and optional stiffness. Returns wheel index in `a`. Maximum 64 wheels. |
| DRIVE, WHEEL_STATE | Vehicle `id`, wheel index `a`. DRIVE takes force, steering angle and brake. Result includes wheel centre `p`, rotation `p[3]`, speed `v[3]` and road contact `a`. |
| SOFT | SOFT_ROPE from `p` to `v` with `a` particles. GRID (2D) or VOLUME (3D) takes centre `p`, half extents `v`, counts `a,b` and, for volume, `s[2]`. CLOTH (3D) uses origin `p`, spans `v,w` and counts `a,b`. Optional tear strain and force in `s[0..1]`. FEM requests finite elements. STREAM publishes particle positions. |
| PIN, ATTACH, SOFT_TARGET, SOFT_IMPULSE, PARTICLE | Soft body `id` and particle `a`. Pin when `b` is nonzero, attach to body `b`, target position `p`, or apply impulse `v`. PARTICLE returns position, velocity and particle count in `a`. |
| CUT, TEAR, VOLUME | CUT uses a segment `p,v` in 2D or triangle `p,v,w` in 3D. TEAR uses edge index `a`. VOLUME optionally sets a positive factor in `s[0]` and returns volume in `p[0]`. |

### Events and contact worklets

Drain `r2ZeusEvents` / `world.events` regularly. START and STOP carry the
collider IDs and sensor/removed bits (1 and 2). An already removed collider
can have ID zero. FORCE carries total impulse and magnitude in
`value[3]`. TEAR names the soft body. Each event has a physics tick.
`frame.lost_events` counts overflow. Use `r2ZeusParticles` for streamed
particles. Separate reads may observe different ticks. Compare their frame
headers before combining them.

For contact decisions enable HOOKS on a collider, register a function with
`r2ZeusSetHook` / `world.hook` and wait for that ticket. The worker calls
a restricted Wasm instance using the same cart memory, a separate stack
and its own thread-local storage. FILTER and SENSOR read `accept` (zero
rejects, one accepts, two on FILTER skips solver impulses). MODIFY can
discard rigid contacts or change friction, restitution and tangent velocity.
The record is temporary. Keep callbacks short and deterministic. Do not
wait, allocate, log or invoke other devices from the callback. Synchronize
shared data and wait for hook removal before freeing user data. See the [C callback](physics/fall.c).

JS hooks use a separate V8 isolate for each declared module used by an owner.
Declare `"physicsWorklets": ["hook.js"]` in the manifest and export a
synchronous default function from `hook.js`. The worklet has no device
APIs, shared buffers or module imports. It receives a temporary
`ZeusContact`. Use numeric values for `accept` and return nothing.

```js
// hook.js
export default function contact(c) {
    if (c.kind === 7) c.friction = 0.15; // MODIFY
}
```

Enable `.setActiveHooks(true)` on the collider descriptor. Await
`world.setContactHook("hook.js")` before stepping, and
`world.setContactHook(null)` to detach. The module is shared across that
owner's worlds. Use `bodyA`, `bodyB`, `a` and `b` for object IDs.
The physics thread waits up to 100 ms per callback, including first use.
An exception, invalid response or timeout fails the affected world with
`HOOK_FAILED`. A failed worklet cannot process more requests. Put
ordinary gameplay effects in the event consumer.

### Limits

- 32 worlds and 256 live tickets per cartridge across both dimensions. World
  and ticket handles are checked against the dimension and memory owner.
  Turbo ranks and JS isolates have separate address spaces.
- Up to 4,096 commands, 1,048,576 data floats and 240 manual steps per job.
  The queued input budget is 32 MiB. The capture budget is 64 MiB using
  serialized plus estimated object and geometry sizes. Keep room for an
  extra world while restoring.
- Per world, 131,072 objects, 8,192 queued events and 65,536 debug lines.
  Geometry is charged against 1,048,576 floats, including each reference
  to a reusable data shape and 32 floats per initial soft particle.
  The cartridge RAM budget covers queue and result storage, snapshots
  and an estimated high-water mark for each world. Free a world to return
  its reservation. Actual native memory also depends on
  solver data, allocation overhead and how many contact pairs form.
- Inputs must be finite and within ±10¹². Invalid memory ranges,
  oversized arrays and invalid float data fail submission. Stale IDs,
  unsupported shapes and other command errors appear in the job results.
