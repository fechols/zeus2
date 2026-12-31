import * as THREE from 'three/webgpu';

const renderer = new THREE.WebGPURenderer();
renderer.shadowMap.enabled = true;
const scene = new THREE.Scene();
scene.background = new THREE.Color(0x0b1126);
const camera = new THREE.PerspectiveCamera(43, innerWidth / innerHeight, 0.1, 80);
camera.position.set(0, 2.5, 7);
camera.lookAt(0, 0, 0);

const sun = new THREE.DirectionalLight(0xffecda, 3.1);
sun.position.set(4, 7, 3);
sun.castShadow = true;
Object.assign(sun.shadow.camera, { left: -6, right: 6, top: 6, bottom: -6 });
sun.shadow.camera.updateProjectionMatrix();
sun.shadow.mapSize.set(1024, 1024);
scene.add(sun, new THREE.HemisphereLight(0xbcdfff, 0x795492, 1.7));

function mesh(parent, geometry, color, roughness = 1, emissive = 0) {
    const material = new THREE.MeshStandardMaterial({color, roughness, emissive});
    const object = new THREE.Mesh(geometry, material);
    object.castShadow = true;
    parent.add(object);
    return object;
}
const base = mesh(scene, new THREE.CylinderGeometry(3.8, 4, 0.32, 96), 0x354372);
base.position.y = -1.97;
base.castShadow = false;
base.receiveShadow = true;
mesh(scene, new THREE.SphereGeometry(0.67, 48, 32), 0xff912f, 0.45, 0x873604);
const rings = [0x7aefff, 0xff6498, 0xffd284].map((color, i) => {
    const radius = 1.02 + 0.28 * i;
    const ring = mesh(scene, new THREE.TorusGeometry(radius, 0.033, 12, 96), color, 1, color & 0x313131);
    ring.rotation.x = 0.65 + 0.4 * i;
    mesh(ring, new THREE.SphereGeometry(0.16, 32, 16), color, 0.25).position.x = radius;
    return ring;
});
await renderer.setAnimationLoop(ms => {
    rings.forEach((ring, i) => { ring.rotation.y = ms * 0.0005 * (i + 1) + i; });
    renderer.render(scene, camera);
});
