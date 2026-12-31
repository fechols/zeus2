import {Vector3} from "three";
import R3 from "zeus:rapier3d";
const object = new R3.World(new Vector3(0,-10,0));
const body = object.createRigidBody(R3.RigidBodyDesc.dynamic().setTranslation(1,2,3));
object.createCollider(R3.ColliderDesc.ball(.25), body);
await object.step();
if (!(body.translation().y < 2)) throw Error("three vector");
object.free();

const {World,kind,op}=Zeus.physics;
const boards=[new World(2),new World(3)];
const cmds=[{op:op.GRAVITY,p:[0,-10,0]},
  {op:op.COLLIDER,kind:kind.BOX,params:[30,1,30],p:[0,-1,0]}];
for(let i=0;i<256;i++){
    cmds.push({op:op.BODY,id:2+2*i,p:[(i%16-8)*1.1,1+(i>>4)*1.1,0]},
        {op:op.COLLIDER,kind:kind.BALL,params:[.5],a:2+2*i});
}
const jobs=boards.map(w=>w.submit(cmds,240));
// No await, timer or JS task switch. Check the native thread publishing
// intermediate ticks while V8 is still executing this loop.
const seen=boards.map(()=>new Set());
for(let i=0;i<100000;i++){
    let n=0;
    for(let j=0;j<2;j++){
        const t=boards[j].read(0).tick;
        if(t>0 && t<240)seen[j].add(t);
        if(t===240)n++;
    }
    if (n===2 || seen.every(samples=>samples.size>=20)) break;
}
// A descheduled reader can miss arbitrarily many frames. Counts measure
// observed progress, so avoid a machine-dependent pass threshold.
for (const results of await Promise.all(jobs)) {
    if (results.some(r=>r.status)) throw Error("batch");
}
for(let j=0;j<2;j++){
   const w=boards[j], s=w.read(256);
   console.log("Physics",j+2,"bodies",s.count,"tick",s.tick,"intermediate ticks",seen[j].size);
   if(s.count!==256 || s.tick!==240)throw Error("missing sample");
   w.close();
}
Zeus.exit();
