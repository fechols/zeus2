// Run against the player, exercising the same two native engines as Wasm.
import R2 from "zeus:rapier2d";
import * as R3 from "zeus:rapier3d";

function check(ok, message) { if (!ok) throw new Error(message); }

for (const R of [R2, R3]) {
    const flat = R === R2;
    const coords = (x,y) => flat ? [x,y] : [x,y,0];
    const vec = (x,y) => flat ? {x,y} : {x,y,z:0};
    const world = new R.World(vec(0,-10));
    const queue = new R.EventQueue(true);
    const floor = world.createCollider(R.ColliderDesc.cuboid(...(flat ? [5,0.5] : [5,0.5,5])));
    const body = world.createRigidBody(R.RigidBodyDesc.dynamic().setTranslation(...coords(0,1.1))
        .setAngvel(flat ? 0.25 : vec(0,0.25)).setCcdEnabled(true));
    const ball = world.createCollider(R.ColliderDesc.ball(0.5)
        .setActiveEvents(R.ActiveEvents.COLLISION_EVENTS | R.ActiveEvents.CONTACT_FORCE_EVENTS),body);
    check(world.getRigidBody(body.handle) === body && ball.parent() === body, "body lookup");
    const other = new R.World(vec(0,0));
    let rejected = false;
    try { other.createCollider(R.ColliderDesc.ball(1),body); } catch { rejected = true; }
    check(rejected, "cross-world handle");
    other.free();

    const pending = world.step(queue);
    rejected = false;
    try { body.sleep(); } catch { rejected = true; }
    check(rejected,"overlapping edit");
    await pending;
    check(body.translation().y < 1.1 && body.linvel().y < 0,"gravity");
    check(flat ? body.rotation() > 0 : body.rotation().y > 0,"rotation");
    let collisions = 0, forces = 0;
    for (let i=0;i<24;i++) {
        await world.step(queue);
        queue.drainContactForceEvents(e => {
            if (Math.abs(e.totalForce().y)>0 && e.totalForceMagnitude()>0) ++forces;
        });
        queue.drainCollisionEvents((a,b,start) => {
            if (start && a+b === floor.handle+ball.handle) ++collisions;
        });
    }
    check(collisions && forces && !world.lostEvents && world.tick===25,"collision event");
    const ray = new R.Ray(vec(0,5),vec(0,-1));
    const hit = await world.castRayAndGetNormal(ray,10,true);
    check(hit?.collider === ball && hit.normal.y > 0.99 &&
        Math.abs(ray.pointAt(hit.timeOfImpact).y-1.5)<0.05,"ray cast");
    body.applyImpulse(vec(0,3),true);
    await world.step();
    check(body.linvel().y > 0,"impulse");
    const pose = body.translation();
    pose.y = 200;
    check(body.translation().y < 2,"detached pose");
    world.removeRigidBody(body);
    check(!body.isValid() && !ball.isValid() && !world.getCollider(ball.handle),"cascade removal");
    world.removeCollider(floor);
    check(await world.castRay(ray,10) === null,"query after removal");
    const platform = world.createRigidBody(R.RigidBodyDesc.kinematicPositionBased());
    const shape = flat ? R.ColliderDesc.convexHull([0,0,1,0,1,1,0,1]) : R.ColliderDesc.cylinder(1,1);
    world.createCollider(shape,platform);
    await world.flush();
    platform.setNextKinematicTranslation(vec(1,2));
    platform.setNextKinematicRotation(flat ? 0.5 : {x:0,y:0,z:0,w:1});
    await world.step();
    check(platform.translation().x === 1 && platform.translation().y === 2, "kinematic pose");
    world.free();
    check(!platform.isValid(),"free");
    queue.free();
    console.log(flat ? "Native Rapier 2D passed" : "Native Rapier 3D passed");
}

const {kind,op,status,flag} = Zeus.physics;
check(Object.keys(op).length===50,"command inventory");
for (const dim of [2,3]) {
    const w=new Zeus.physics.World(dim);
    const init=[
        {op:op.GRAVITY,p:[0,-10]},
        {op:op.BODY,id:1,p:[0,4]},
        {op:op.COLLIDER,a:1,kind:kind.BALL,params:[0.5]},
        {op:op.DEBUG,a:1}
    ];
    const pending=w.submit(init,60);
    init[1].p[1]=100;
    check(w.read(0).tick<=60,"nonblocking read");
    const results=await pending;
    check(results.length===4&&results.every(r=>!r.status),"batch");
    const state=w.read();
    check(state.tick===60 && state.bodies[0].position[1]<0 && w.lines().segments.length>0,"sample");
    console.log("Physics sample "+dim+" "+state.bodies[0].position[1].toFixed(5));
    const snap=await w.snapshot(), copy=snap.restore();
    snap.free();
    await Promise.all([copy.step(20),w.step(20)]);
    check(copy.read().bodies[0].position[1]===w.read().bodies[0].position[1],"restore");
    copy.close();
    const bad=await w.submit([{op:op.GET,id:999},{op:op.GET,id:1}]);
    check(bad[0].status===status.STALE&&!bad[1].status,"partial failure");
    let failed=false;
    try {await w.submit([{op:op.BODY,p:[NaN]}]);} catch {failed=true;}
    check(failed,"bad numbers");
    await w.run(240);
    const before=w.read().tick;
    await new Promise(resolve=>setTimeout(resolve,40));
    await w.pause();
    check(w.read().tick>before,"automatic stepping");
    w.close();

    const R=dim===2?R2:R3;
    const vec=(x,y)=>dim===2?{x,y}:{x,y,z:0};
    const rot=dim===2?0:{x:0,y:0,z:0,w:1};
    const scene=new R.World(vec(0,-10));
    const body=scene.createRigidBody(R.RigidBodyDesc.dynamic());
    const shape=scene.createShape(R.ColliderDesc.ball(0.25));
    const sphere=scene.createCollider(shape,body);
    scene.setDebug(true);
    await scene.run(120);
    await new Promise(resolve=>setTimeout(resolve,50));
    check(body.translation().y<0 && scene.tick>0,"automatic pose");
    await scene.pause();
    const saved=await scene.snapshot();
    const restored=await saved.restore();
    saved.free();
    await Promise.all([scene.step(),restored.step()]);
    check(body.translation().y===restored.getRigidBody(body.handle).translation().y,"object restoration");
    check(restored.getCollider(sphere.handle).parent().handle===body.handle,"restored parent");
    restored.free();
    check((await scene.projectPoint(vec(0,1),10)).collider===sphere,"projection");
    check((await scene.intersectionWithAabb(vec(-1,-1),vec(1,1))).collider===sphere,"bounds");
    check((await scene.castShape(shape,vec(0,2),rot,vec(0,-1),5)).collider===sphere,"cast");
    check((await scene.intersectionWithShape(shape,body.translation(),rot)).collider===sphere,"intersection");
    const controller=scene.createCharacterController();
    const motion=await scene.moveCharacter(controller,shape,vec(0,2),rot,vec(1,0));
    check(motion.translation.x>0.9,"character");
    const soft=scene.createSoftBody(kind.SOFT_ROPE,{origin:vec(0,4),span:vec(2,4),columns:6});
    scene.pinParticle(soft,0);
    scene.applyParticleImpulse(soft,5,vec(0,1));
    await scene.step();
    check((await scene.particle(soft,2)).count===6 && scene.particles().points.length===6,"particles");
    scene.free();

    const machinery=new R.World(vec(0,0));
    const fixed=machinery.createRigidBody(R.RigidBodyDesc.fixed());
    const dynamic=machinery.createRigidBody(R.RigidBodyDesc.dynamic().setAdditionalMass(1));
    const link=machinery.createJoint(kind.HINGE,fixed,dynamic,{multibody:true});
    machinery.solveIK(link,vec(1,1),rot);
    const pid=machinery.createPidController(0.5,0.5,0.5);
    const correction=await machinery.correct(pid,dynamic,vec(1,1),rot);
    check(Number.isFinite(correction.linvel.y),"PID correction");
    if(dim===3) {
        const chassis=machinery.createRigidBody(R.RigidBodyDesc.dynamic().setAdditionalMass(1));
        const car=machinery.createVehicleController(chassis);
        const wheel=await machinery.addWheel(car,vec(0,0),vec(0,-1),vec(1,0),0.5,0.5);
        machinery.drive(car,wheel,1,0,0);
        await machinery.step();
        check(Number.isFinite((await machinery.wheelState(car,wheel)).speed),"wheel telemetry");
    }
    machinery.removeRigidBody(dynamic);
    await machinery.flush();
    check(!link.isValid(),"joint lifetime");
    machinery.free();

    const hooks=new R.World(vec(0,0));
    const b=hooks.createRigidBody(R.RigidBodyDesc.dynamic());
    const a=hooks.createCollider(R.ColliderDesc.ball(1).setActiveHooks(true),b);
    const floor=hooks.createCollider(R.ColliderDesc.ball(1));
    await hooks.setContactHook("hook.js");
    await hooks.step();
    check(!(await hooks.contactPair(a,floor)).active,"worklet rejected contact");
    await hooks.setContactHook(null);
    hooks.free();
}
// An unresponsive contact worklet must fail only the affected world.
const slow=new Zeus.physics.World(2);
let rejected=false;
try { await slow.setContactHook("missing.js"); } catch { rejected=true; }
check(rejected,"undeclared hook");
await slow.setContactHook("slow.js");
rejected=false;
try {
    await slow.submit([{op:op.BODY,id:1},
        {op:op.COLLIDER,kind:kind.BALL,params:[1],flags:flag.HOOKS,a:1},
        {op:op.COLLIDER,kind:kind.BALL,params:[1]}],1);
} catch {rejected=true;}
check(rejected && slow.read(0).error===status.HOOK_FAILED,"worklet timeout");
slow.close();
const worker=new Worker("worker.js");
const completed=new Promise(resolve=>worker.onmessage=e=>resolve(e.data));
check(await completed===17,"physics on a worker");
worker.terminate();
console.log("JS physics OK");
Zeus.exit();
