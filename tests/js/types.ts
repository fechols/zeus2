// Compile against the declarations copied by zeus-cart new --lang js.
import { Application, Assets, Sprite, Graphics, Spritesheet, AnimatedSprite, RenderTexture } from "zeus:pixi";
import { AV1Reader } from "zeus:av1";

const app=new Application();
await app.init({autoStart:false});
const sheet=await Assets.load<Spritesheet>("sheet.json");
const hero=app.stage.addChild(new AnimatedSprite(sheet.animations.hop));
hero.anchor.set(.5);
const badge=RenderTexture.create({width:80,height:80});
app.renderer.render({container:new Graphics().circle(40,40,30).fill("#f08"),target:badge});
app.stage.addChild(new Sprite(badge));
app.ticker.add(({deltaTime})=>{hero.x+=deltaTime;});
const asset=await Zeus.fetchBuffer("picture.ktx2");
const copy=asset.retain();
asset.release();
await Zeus.saves.write("picture",copy);
copy.release();
const tick=await Zeus.createInputReader().wait();
if(tick)console.log(tick.sequence);
const reader=await AV1Reader.open("clip.webm");
const decoder=(VideoDecoder as ZeusDecoderConstructor).createQueued();
decoder.configure(reader.config);
const chunk=await reader.read();
if(chunk)decoder.decode(chunk);
await decoder.flush();
const frame=await decoder.nextFrameAsync();
if(frame)await frame.copyToTexture(app.renderer.device.queue,{texture:badge.source.gpu});
frame?.close();decoder.close();reader.close();
const audio=await (AudioContext as ZeusAudioContextConstructor).createAsync();
const impulse=await audio.createBufferAsync(1,1024,48000);
await audio.createConvolver().setBufferAsync(impulse);

import * as THREE from "three/webgpu";
import { Mesh as CoreMesh } from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
const view3d = await new THREE.WebGPURenderer().init();
view3d.setSize(innerWidth, innerHeight);
const world3d = new THREE.Scene();
const gltf = await new GLTFLoader().loadAsync("robot.glb");
world3d.add(gltf.scene);
gltf.scene.traverse(node => {
    if (node instanceof CoreMesh) node.material.color.setHex(0xff0000);
    if (node instanceof THREE.SkinnedMesh) node.skeleton.getBoneByName("Claw")?.rotation.set(0,1,0);
});
const modelMixer = new THREE.AnimationMixer(gltf.scene);
modelMixer.clipAction(gltf.animations[0]).setLoop(THREE.LoopRepeat, Infinity).play();
const sceneCamera = new THREE.PerspectiveCamera(40, 16/9, 0.1, 100);
view3d.setAnimationLoop(ms => {
    modelMixer.setTime(ms / 1000);
    view3d.render(world3d, sceneCamera);
});

import R2 from "zeus:rapier2d";
import {World as World3, ColliderDesc as Collider3} from "zeus:rapier3d";
const physics2 = new R2.World({x:0, y:-10});
const physics3 = new World3({x:0, y:-10, z:0});
const ball = physics2.createRigidBody(R2.RigidBodyDesc.dynamic().setTranslation(2, 3));
physics2.createCollider(R2.ColliderDesc.ball(1).setActiveHooks(true), ball);
const ground = physics3.createShape(Collider3.cuboid(10, 1, 10));
physics3.createCollider(ground);
await physics2.step();
await physics3.run(60);
const rawPhysics = new Zeus.physics.World(2);
await rawPhysics.submit([{op: Zeus.physics.op.GRAVITY, p:[0,-10]}], 1);
rawPhysics.close();
physics2.free();
physics3.free();
