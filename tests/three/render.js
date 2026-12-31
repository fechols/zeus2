// Same unlit, PBR, sampler, shadow-target and blending probes as render.cpp.
import * as T from 'three/webgpu';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';

await Zeus.startup(async () => {
    const swatches = await new GLTFLoader().loadAsync('swatches.gltf');
    const renderer = await new T.WebGPURenderer().init();
    const scene = new T.Scene();
    const camera = new T.OrthographicCamera(-4, 4, 2, -2, 0.1, 20);
    camera.position.z = 4;
    scene.add(swatches.scene);
    const left = new T.Mesh(new T.PlaneGeometry(0.85, 0.85), new T.MeshBasicMaterial({ color: 0xff0000 }));
    const right = left.clone();
    left.geometry.setAttribute('color', new T.BufferAttribute(new Float32Array(12).fill(1), 3));
    right.material = new T.MeshBasicMaterial({ color: 0xff0000, vertexColors: true });
    left.position.set(-3.5, 1.3, 0);
    right.position.set(3.5, 1.3, 0);
    right.scale.x = -1;
    const band = new T.Mesh(
        new T.PlaneGeometry(7.8, 1),
        new T.MeshStandardMaterial({ color: 0x808080, metalness: 1, roughness: 0.5 })
    );
    const sun = new T.DirectionalLight(0xffffff, 0.85);
    sun.position.set(3, 0, 3);
    const parent = new T.Group().add(sun.target);
    parent.position.x = 3;
    const near = new T.Mesh(
        new T.PlaneGeometry(7, 1),
        new T.MeshBasicMaterial({ color: 0xff0000, opacity: 0.5, transparent: true })
    );
    const far = new T.Mesh(
        new T.PlaneGeometry(6, 1),
        new T.MeshBasicMaterial({ color: 0x0000ff, opacity: 0.5, transparent: true })
    );
    near.position.set(3, -1.3, 0.1);
    far.position.set(0, -1.3, 0);
    scene.add(left, right, parent, band, sun, new T.AmbientLight(0xffffff, 1), near, far);
    const { device } = renderer.backend;
    const target = device.createTexture({ size: [64, 64], format: 'rgba8unorm', usage: 16 });
    const encoder = device.createCommandEncoder();
    renderer.encode(scene, camera, encoder, target);
    device.queue.submit([encoder.finish()]);
    target.release();
    renderer.render(scene, camera);
});
