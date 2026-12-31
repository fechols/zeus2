import { Application, Sprite, TilingSprite, AnimatedSprite, NineSliceSprite, Texture, RenderTexture, Assets,
    BitmapText, BitmapFont, Container, Graphics, Ticker, Particle, ParticleContainer, Point, Matrix } from "zeus:pixi";
import * as again from "zeus:pixi";
const check=(condition,text)=>{if(!condition)throw Error(text);};
check(again.Assets===Assets,"module cache");
const m=new Matrix().scale(2,4).translate(8,3).rotate(.2);
check(Math.abs(m.applyInverse(m.apply(new Point(8,2))).x-8)<1e-6,"matrix inverse");
const order=[],ticker=new Ticker();
ticker.add(()=>order.push(2));ticker.addOnce(()=>order.push(1),null,20);
ticker.update(20);ticker.update(1020);
check(order.join()==="1,2,2"&&ticker.deltaTime===6,"ticker priority");
const app=new Application();
await app.init({background:"#146",autoStart:false,width:640,height:360});
Assets.add({alias:"atlas",src:"sheet.json"});
const {atlas,"tile.ktx2":tile,"font.fnt":font}=await Assets.load(["atlas","tile.ktx2","font.fnt"]);
check(font instanceof BitmapFont&&font.layout("Zeus Zeus",{wordWrap:true,wordWrapWidth:80}).height===90,"font");
const clip=atlas.animations.hop;
check(clip.length===4&&Texture.from("mote0.png")===clip[0]&&clip[0].defaultAnchor.y===1,"atlas");
const sky=app.stage.addChild(new TilingSprite({texture:tile,width:640,height:360}));
const root=app.stage.addChild(new Container({scale:2,angle:90,x:200,sortableChildren:true}));
const hero=root.addChild(new AnimatedSprite(clip));
hero.label="hero";hero.position.set(3,8);hero.gotoAndStop(2);hero.update({deltaTime:1});
check(hero.currentFrame===3&&app.stage.getChildByLabel("hero",true)===hero,"animation");
check(Math.abs(hero.getGlobalPosition().x-184)<.001&&Math.abs(root.getBounds().width-96)<.001,"transform");
let rejected=false;
try{root.addChild(app.stage);}catch{rejected=true;}
check(rejected,"cycle");
app.stage.addChild(new NineSliceSprite({texture:clip[0],width:140,height:80,x:340,y:180}));
const badge=RenderTexture.create({width:100,height:100});
const shape=new Graphics().roundRect(0,0,100,100,8).fill("#fc0").circle(50,50,36).fill(0xff0000)
    .stroke({color:0xffffff,width:3});
app.renderer.render({container:shape,target:badge});
app.stage.addChild(new Sprite({texture:badge,x:200,y:175}));
app.stage.addChild(new BitmapText({text:"Hello Zeus",x:10,y:120,style:{fontFamily:font.fontFamily,fontSize:32}}));
const particles=app.stage.addChild(new ParticleContainer());
for(let i=0;i<64;i++)particles.addParticle(new Particle({texture:clip[i%4],x:i*10,y:290,scaleX:.5,scaleY:.5}));
const device=app.renderer.device;
const b=device.createBuffer({size:256,usage:9}),e=device.createCommandEncoder();
e.copyTextureToBuffer({texture:badge.source.gpu,origin:[50,50,0]},{buffer:b,bytesPerRow:256},[1,1]);
device.queue.submit([e.finish()]);
await b.mapAsync(1);
check(new Uint8Array(b.getMappedRange()).slice(0,4).join()==="255,0,0,255","offscreen graphics readback");
b.unmap();b.destroy();
for(let i=0;i<3;i++){
    await Zeus.nextAnimationFrame();
    sky.tilePosition.x=i;app.render();
}
await Zeus.nextAnimationFrame();
await Assets.unload("atlas");
check(!Assets.get("mote0.png"),"unload");
shape.destroy();badge.destroy(true);app.destroy({children:true});
console.log("JS scene OK");
Zeus.exit();
