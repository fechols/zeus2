import * as THREE from 'three/webgpu';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';

const renderer = new THREE.WebGPURenderer();
renderer.setSize(innerWidth, innerHeight);
renderer.shadowMap.enabled = true;
document.body.appendChild(renderer.domElement);
await renderer.init();

const scene = new THREE.Scene();
scene.background = new THREE.Color(0x101a37);
const gltf = await new GLTFLoader().loadAsync('robot.glb');
gltf.scene.traverse(node => {
    if (node.isMesh) node.castShadow = true;
});
scene.add(gltf.scene);
const mixer = new THREE.AnimationMixer(gltf.scene);
mixer.clipAction(gltf.animations[0]).play();

const ground = new THREE.Mesh(
    new THREE.CylinderGeometry(3.4, 3.6, 0.36, 72),
    new THREE.MeshStandardMaterial({ color: 0x596599, roughness: 0.7 })
);
ground.position.y = -1.81;
ground.receiveShadow = true;

const key = new THREE.DirectionalLight(0xfff0da, 3.8);
key.position.set(4, 6, 4);
key.castShadow = true;
key.shadow.mapSize.set(1024, 1024);
scene.add(ground, key, new THREE.HemisphereLight(0xcfefff, 0xf7a5cc, 1.9));

const camera = new THREE.PerspectiveCamera(39, innerWidth / innerHeight, 0.1, 100);
camera.position.set(3, 2, 7.7);
camera.lookAt(0, 0.25, 0);
let last;
renderer.setAnimationLoop(ms => {
    mixer.update((ms - (last ?? ms)) * 0.001);
    last = ms;
    renderer.render(scene, camera);
});
