// Reference for the C, C++ and Rust SDKs, evaluated in upstream Three.js.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const read = path => readFileSync(new URL(path, import.meta.url));
const spec = JSON.parse(read('../../sdk/three.json'));
const THREE = await import(spec.module);
assert.equal(THREE.REVISION, spec.revision);
const { GLTFLoader } = await import(spec.addon.GLTFLoader);
const file = read('../../sdk/examples/automaton/game/robot.glb');
const gltf = await new GLTFLoader().parseAsync(file.buffer.slice(file.byteOffset, file.byteOffset + file.length), '');
const mixer = new THREE.AnimationMixer(gltf.scene);
const wave = mixer.clipAction(gltf.animations[0]);
const samples = { SkinnedMesh: gltf.scene.getObjectByName("Robot"), GLTFLoader: new GLTFLoader(), AnimationAction: wave, AnimationMixer: mixer,
    AnimationClip: gltf.animations[0], WebGPURenderer: new THREE.WebGPURenderer({canvas: {width: 1, height: 1}}) };
for (const [name, members] of Object.entries(spec.classes)) {
    const type = THREE[name] ?? samples[name]?.constructor;
    assert(type, name);
    const object = samples[name] ?? (members.length ? new type() : type.prototype);
    for (const key of members) assert(key in object, name + '.' + key);
}
for (const [name, keys] of Object.entries(spec.properties)) {
    const object = samples[name] ?? new THREE[name]();
    for (const key of keys) assert(key in object, name + '.' + key);
}
for (const [key, value] of Object.entries(spec.constants)) assert.equal(THREE[key], value);

const parent = new THREE.Group(), child = new THREE.Object3D();
parent.position.set(1, 2, -3);
parent.rotation.set(.4, -.7, .2);
parent.scale.set(2, .5, 3);
child.position.set(-.5, 1, 2);
assert.equal(parent.add(child), parent);
const position = child.getWorldPosition(new THREE.Vector3());
const values = position.toArray();
parent.scale.setScalar(1);
child.lookAt(2, 4, -5);
values.push(...child.quaternion.toArray());
const angles = () => values.push(child.rotation.x, child.rotation.y, child.rotation.z, child.quaternion.w);
angles();
child.rotation.set(0, 0, 0);
values.push(...child.quaternion.toArray());
child.quaternion.setFromAxisAngle(new THREE.Vector3(1, 0, 0), .6);
child.quaternion.z = .1;
angles();
child.updateMatrixWorld();
values.push(...child.matrixWorld.elements.slice(0,4));
child.rotation.y = -.37;
values.push(...child.quaternion.toArray());
child.rotation.set(.1,.2,.3);
child.quaternion.set(0,0,0,1);
angles();
child.updateMatrixWorld();
values.push(...child.matrixWorld.elements.slice(8,12));
const sample = () => {
    gltf.scene.updateMatrixWorld(true);
    const e = gltf.scene.getObjectByName('Claw').matrixWorld.elements;
    values.push(e[0], e[1], e[12], e[13]);
};
assert.equal(mixer.clipAction(gltf.animations[0]), wave);
wave.play();
mixer.update(.25);
sample();
wave.paused = true;
mixer.update(.5);
sample();
wave.paused = false;
assert.equal(mixer.setTime(1), mixer);
sample();
mixer.clipAction(gltf.animations[1]).play().crossFadeFrom(wave, .5, false);
mixer.update(.25);
sample();
mixer.stopAllAction();
sample();
const claw = samples.SkinnedMesh.skeleton.getBoneByName('Claw');
claw.rotation.z = .35;
claw.position.x += .25;
sample();
console.log(JSON.stringify(values));
