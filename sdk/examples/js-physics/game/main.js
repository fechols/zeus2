// Twin Gravity. Both boards keep simulating while the display reads poses.
// Press Space or tap to launch the marbles again.
import R2 from "zeus:rapier2d";
import R3 from "zeus:rapier3d";

const colors = [0xff7865ff, 0xffcf55ff, 0x57ebbaff, 0x80baffff, 0xc695ffff];
const pegs = [];
for (let row=0; row<5; ++row) {
    for (let i=0; i<5-(row%2); ++i)
        pegs.push([(i-2+(row%2)*0.5)*1.72, 7.1-row*1.15]);
}

async function board(R, flat) {
    const vector = (x,y,z=0) => flat ? {x,y} : {x,y,z};
    const coords = (x,y,z) => flat ? [x,y] : [x,y,z];
    const world = new R.World(vector(0,-14));
    function wall(x,y,z,w,h,d) {
        world.createCollider(R.ColliderDesc.cuboid(...coords(w,h,d))
            .setTranslation(...coords(x,y,z)).setRestitution(0.45));
    }
    wall(0,-0.25,0,5,0.25,2);
    for (const side of [-1,1]) {
        wall(4.75*side,5,0,0.25,5,2);
        if (!flat) wall(0,5,1.75*side,5,5,0.25);
    }
    for (const [x,y] of pegs) {
        for (const z of flat ? [0] : [-0.9,0,0.9]) {
            world.createCollider(R.ColliderDesc.ball(0.24)
                .setTranslation(...coords(x,y,z)).setRestitution(0.75));
        }
    }
    const balls = Array.from({length:24}, (_,i)=>{
        const p = vector((i%8-3.5)*1.02, 8.5+Math.floor(i/8)*0.8, Math.sin(i));
        const body = world.createRigidBody(R.RigidBodyDesc.dynamic()
            .setTranslation(...coords(p.x,p.y,p.z)).setCcdEnabled(true));
        world.createCollider(R.ColliderDesc.ball(0.33).setRestitution(0.7),body);
        return {p,body,color:colors[i%colors.length]};
    });
    await world.run(120);
    return {
        reset() {
            for (const {p,body} of balls) {
                body.setTranslation(p);
                body.setLinvel(vector(0,0));
                body.setAngvel(flat ? 0 : vector(0,0));
            }
            return world.flush();
        },
        draw(b) {
            const origin = flat ? 320 : 960;
            const ink = flat ? 0x62edcaff : 0xffb45aff;
            const point = (x,y,z=0) => [origin+50*x+30*z,610-50*y+16*z];
            const left = -4.5, right = 4.5, back = flat ? 0 : -1.5, front = -back;
            const base = [point(left,0,back),point(right,0,back),point(right,0,front),point(left,0,front)];
            b.polygon([base[0],base[1],point(right,10.6,back),point(left,10.6,back)],0x152640ff);
            if (!flat) {
                b.polygon(base,0x263957ff);
                b.polygon([base[1],point(right,10.6,back),point(right,10.6,front),base[2]],0x1d324fff);
                for (let y=0; y<=10; ++y)
                    b.line(...point(right,y,back),...point(right,y,front),1,0x395070ff);
            }
            for (let i=-4; i<=4; ++i) {
                b.line(...point(i,0,back),...point(i,10.6,back),1,0x29405cff);
                if (!flat) b.line(...point(i,0,back),...point(i,0,front),1,0x395070ff);
            }
            for (let y=1;y<=10;++y) b.line(...point(left,y,back),...point(right,y,back),1,0x29405cff);
            const dots = [];
            for (const [x,y] of pegs)
                for (const z of flat ? [0] : [-0.9,0,0.9]) dots.push({x,y,z});
            for (const {body,color} of balls) dots.push({z:0,...body.translation(),color});
            dots.sort((a,b)=>a.z-b.z);
            for (const dot of dots) {
                const [x,y] = point(dot.x,dot.y,dot.z);
                const r = dot.color ? 16.5 : 12;
                b.circle(x+2,y+5,r,0,0x08152a99);
                b.circle(x,y,r,0,dot.color ?? 0x476282ff);
                if (dot.color) b.circle(x-5,y-6,4,0,0xffffffb0);
                else b.circle(x,y,6,2,ink);
            }
            b.polyline([point(left,10.6,front),base[3],base[2],point(right,10.6,front)],4,ink);
            if (!flat) {
                for(const x of [left,right]) {
                    b.line(...point(x,0,back),...point(x,10.6,back),2,0xa4886fff);
                    b.line(...point(x,10.6,back),...point(x,10.6,front),3,ink);
                }
                b.line(...base[0],...base[3],3,ink);
                b.line(...base[1],...base[2],3,ink);
            }
            // Segmented dimension label
            const paths = flat ? [[0,0],[22,0],[22,16],[0,16],[0,32],[22,32]]
                               : [[0,0],[22,0],[22,32],[0,32]];
            const label = points=>b.polyline(points.map(([x,y])=>[origin-30+x,664+y]),4,ink);
            label(paths);
            if (!flat) label([[0,16],[22,16]]);
            label([[36,0],[51,0],[60,9],[60,23],[51,32],[36,32],[36,0]]);
        }
    };
}

const {device,surface,boards} = await Zeus.startup(async()=>{
    const device = await (await navigator.gpu.requestAdapter()).requestDevice();
    const surface = Zeus.canvas.getContext("webgpu");
    await surface.configureAsync({device,format:"rgba8unorm"});
    Zeus.vector.prepare();
    const boards = await Promise.all([board(R2,true),board(R3,false)]);
    return {device,surface,boards};
});
let resetting = false;
async function reset() {
    if (resetting) return;
    resetting = true;
    try { await Promise.all(boards.map(b=>b.reset())); }
    finally { resetting = false; }
}
addEventListener("keydown", e=>{ if(e.code==="Space" && !e.repeat) reset(); });
addEventListener("pointerdown", reset);
function render() {
    const b = Zeus.vector.begin(0x0b1526ff);
    for (const board of boards) board.draw(b);
    const encoder = device.createCommandEncoder();
    b.encode(encoder,surface.getCurrentTexture());
    device.queue.submit([encoder.finish()]);
    requestAnimationFrame(render);
}
requestAnimationFrame(render);
