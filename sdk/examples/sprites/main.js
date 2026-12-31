// Same seed, particle count and 1280x720 scene as the C++ and Rust examples.
import { Application, Assets, Container, Sprite, AnimatedSprite, TilingSprite, NineSliceSprite,
    ParticleContainer, Particle, Graphics, RenderTexture, BitmapText } from "zeus:pixi";

let seed=1;
function rnd(){seed=(Math.imul(seed,1664525)+1013904223)>>>0;return (seed>>>8)/16777216;}
await Zeus.startup(async()=>{
    const app=new Application(),config=await (await fetch("config.txt")).text();
    const count=Math.max(0,parseInt(config)||0);
    await app.init({background:0x0b112c,antialias:config.includes("aa")});
    const sheet=await Assets.load("sheet.json"),tile=await Assets.load("tile.ktx2");
    await Assets.load("font.fnt");
    const colors=[0xff6681,0xffc45c,0x55f1ce,0x95afff,0xffffff];
    const world=app.stage.addChild(new Container({scale:app.screen.width/1280}));
    const sky=world.addChild(new TilingSprite({texture:tile,width:1280,height:720}));
    const stars=Array.from({length:24},(_,i)=>world.addChild(new Sprite({
        texture:sheet.textures["star.png"],anchor:{x:.3,y:.5},x:rnd()*1280,y:rnd()*300,
        rotation:2.6,blendMode:"add",tint:colors[i%5]})));
    const crowd=world.addChild(new ParticleContainer());
    const motes=Array.from({length:count},(_,i)=>({
        p:crowd.addParticle(new Particle({texture:sheet.textures["mote0.png"],x:rnd()*1280,y:rnd()*600,
            anchorX:.5,anchorY:1,tint:colors[i%5]})),vx:rnd()*8-4,vy:rnd()*4
    }));
    const ground=world.addChild(new Container({sortableChildren:true}));
    const hoppers=Array.from({length:10},(_,i)=>{
        const s=ground.addChild(new AnimatedSprite(sheet.animations.hop));
        s.position.set(rnd()*1280,560+rnd()*150);
        s.zIndex=Math.floor(s.y);s.scale.set(1+(s.y-560)/150);s.tint=colors[i%4];
        s.animationSpeed=.12+rnd()*.08;s.play();
        return {s,speed:(rnd()<.5?-1:1)*(1+rnd()*2)};
    });
    const coins=Array.from({length:8},(_,i)=>{
        const c=world.addChild(Sprite.from("coin.png"));
        c.anchor.set(.5);c.position.set(160+i*137,420);return c;
    });
    const badge=RenderTexture.create({width:192,height:192}),scene=new Container();
    scene.addChild(new Graphics()).circle(96,96,92).fill(0x637cea).circle(96,96,78).fill(0x141e43)
        .circle(96,96,70).stroke({color:0x55f1ce,width:4});
    scene.addChild(new BitmapText({text:"Z2",style:{fontFamily:"Noto Sans",fontSize:72,fill:0xffc45c},anchor:.5,x:96,y:96}));
    app.renderer.render({container:scene,target:badge});
    const medal=world.addChild(new Sprite({texture:badge,anchor:.5,x:1180,y:100,scale:.5}));
    const panel=world.addChild(new NineSliceSprite({texture:sheet.textures["panel.png"],leftWidth:16,topHeight:16,
        rightWidth:16,bottomHeight:16,width:430,height:72,x:24,y:24}));
    const label=panel.addChild(new BitmapText({text:"",style:{fontFamily:"Noto Sans",fontSize:28},
        anchor:{x:0,y:.5},x:22,y:36}));
    let frames=0,time=0;
    app.ticker.add(ticker=>{
        const dt=ticker.deltaTime;
        time+=dt;
        sky.tilePosition.x-=.5*dt;sky.tilePosition.y+=.25*dt;
        stars.forEach((s,i)=>s.alpha=.55+.45*Math.sin(time*.05+i));
        for(const m of motes){
            const {p}=m;
            m.vy+=.3*dt;p.x+=m.vx*dt;p.y+=m.vy*dt;
            if(p.x<24||p.x>1256)m.vx=p.x<24?Math.abs(m.vx):-Math.abs(m.vx);
            if(p.y>700){p.y=700;m.vy=-(6+rnd()*9);}
        }
        for(const h of hoppers){
            const {s}=h;
            s.x+=h.speed*s.scale.y*dt;
            if(s.x< -40||s.x>1320)h.speed=s.x<0?Math.abs(h.speed):-Math.abs(h.speed);
            s.scale.x=h.speed<0?-s.scale.y:s.scale.y;
        }
        coins.forEach((c,i)=>{c.y=420+14*Math.sin(time*.06+i*.8);c.scale.x=Math.cos(time*.07+i*.8);});
        medal.rotation+=.01*dt;
        if(frames++%30===0)label.text=motes.length+" motes at "+Math.round(ticker.FPS)+" fps";
        if(frames===12)console.log("JS sprites running");
    });
});
