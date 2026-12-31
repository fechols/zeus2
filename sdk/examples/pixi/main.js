// Catch ten drops with the keyboard, left stick, pointer or touchscreen.
import {Application, Container, Graphics, Sprite, Texture} from "zeus:pixi";

await Zeus.startup(async()=>{
    const app=new Application();
    await app.init({background:0x0b112c,antialias:true});
    const board=app.stage.addChild(new Container({scale:innerWidth/1280}));
    const ink=0x101937,mint=0x55f1ce,pink=0xff6681,gold=0xffc45c;
    const art=board.addChild(new Graphics());
    art.roundRect(160,18,960,684,64).fill(0x253365).roundRect(174,31,932,658,54).fill(0x141e43);
    for(const x of [174,1106])for(let y=96;y<650;y+=48)art.roundRect(x-5,y,10,22,5).fill(0x637cea);
    const pegs=[];
    for(let row=0;row<5;row++){
        const n=row%2?8:7;
        for(let i=0;i<n;i++){
            const x=640+(i-(n-1)/2)*106,y=140+row*97;
            pegs.push({x,y});
            art.circle(x,y+6,18).fill(ink).circle(x,y,16).fill(0x394d95)
                .circle(x,y,11).fill(0x95afff).circle(x-3,y-3,5).fill(0xd9e7ff);
        }
    }
    const lamps=Array.from({length:10},(_,i)=>[82,1198].map(x=>{
        const y=603-54*i;
        art.roundRect(x-29,y-18,58,36,14).fill(0x202c58);
        return board.addChild(new Sprite({texture:Texture.WHITE,x:x-18,y:y-7,width:36,height:14,tint:0x405486}));
    }));
    const scoop=board.addChild(new Graphics());
    scoop.roundRect(-88,-10,176,32,16).fill(0x218c9d).roundRect(-88,-16,176,28,14).fill(mint)
        .roundRect(-53,-6,106,7,4).fill(0xd1fff2);
    scoop.position.set(640,633);
    const keys=new Set();
    let pointer=-1,caught=0;
    addEventListener("keydown",e=>keys.add(e.code));
    addEventListener("keyup",e=>keys.delete(e.code));
    addEventListener("pointerdown",e=>pointer=e.clientX);
    addEventListener("pointermove",e=>{if(e.buttons)pointer=e.clientX;});
    const drops=Array.from({length:12},(_,i)=>{
        const sprite=board.addChild(new Graphics());
        sprite.circle(0,4,21).fill(ink).circle(0,0,19).fill([pink,gold,mint][i%3]).circle(-5,-6,6).fill(0xffffff)
            .circle(0,0,15).stroke({color:0xffffff,width:2,alpha:.35});
        return {sprite,x:240+i*70,y:-i*56,vx:i%2?-1:1,vy:1};
    });
    app.ticker.maxFPS=60;
    app.ticker.add(({deltaTime:dt})=>{
        const stick=navigator.getGamepads()[0]?.axes[0]??0;
        const move=keys.has("ArrowLeft")||keys.has("KeyA")?-1:keys.has("ArrowRight")||keys.has("KeyD")?1:stick;
        if(pointer>=0){scoop.x=board.toLocal({x:pointer,y:0}).x;pointer=-1;}
        scoop.x=Math.min(1004,Math.max(276,scoop.x+move*15*dt));
        for(const d of drops){
            d.vy+=.27*dt;d.x+=d.vx*dt;d.y+=d.vy*dt;
            if(d.x<199||d.x>1081)d.vx=d.x<199?Math.abs(d.vx)*.9:-Math.abs(d.vx)*.9;
            for(const peg of pegs){
                let nx=d.x-peg.x,ny=d.y-peg.y;
                const dist=Math.hypot(nx,ny);
                if(dist>0&&dist<32){
                    nx/=dist;ny/=dist;
                    const speed=d.vx*nx+d.vy*ny;
                    if(speed<0){d.vx-=1.78*speed*nx;d.vy-=1.78*speed*ny;}
                    d.x=peg.x+nx*32;d.y=peg.y+ny*32;
                }
            }
            d.sprite.position.set(d.x,d.y);d.sprite.rotation+=d.vx*.02*dt;
            const hit=d.vy>0&&Math.abs(d.y-620)<14&&Math.abs(d.x-scoop.x)<88;
            if(hit){
                if(caught===lamps.length){for(const l of lamps.flat())l.tint=0x405486;caught=0;}
                for(const l of lamps[caught++])l.tint=gold;
            }
            if(hit||d.y>780){d.x=240+Math.random()*800;d.y=-60;d.vx=Math.random()*4-2;d.vy=1;}
        }
    });
});
