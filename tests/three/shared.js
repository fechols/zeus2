// This module is used byte-for-byte in Chromium with three@0.188.0 and V8.
import * as T from 'three/webgpu';
import * as Core from 'three';
import { GLTFLoader } from 'three/addons/loaders/GLTFLoader.js';

function check(ok, what) {
    if (!ok) throw Error('Three.js contract failed: ' + what);
}

export async function exercise(spec) {
    const output = {};
    const loader = new GLTFLoader();
    const renderer = new T.WebGPURenderer();
    const scene = new T.Scene();
    scene.background = new T.Color(0x101a37);
    const camera = new T.PerspectiveCamera(39, 16 / 9, 0.1, 100);
    camera.position.set(3, 2, 7.7);
    camera.lookAt(0, 0.25, 0);
    let refused = false;
    try {
        renderer.render(scene, camera);
    } catch {
        refused = true;
    }
    check(refused && !renderer.initialized, 'before init');
    document.body.appendChild(renderer.domElement);
    renderer.setPixelRatio(2);
    renderer.setSize(160, 90);
    output.canvas = [
        ...renderer.getSize(new T.Vector2()).toArray(),
        ...renderer.getDrawingBufferSize(new T.Vector2()).toArray(),
        renderer.getPixelRatio()
    ];
    check((await renderer.init()) === renderer && (await renderer.init()) === renderer, 'init');
    const model = await loader.loadAsync('robot.glb');
    const robot = model.scene.getObjectByName('Robot');
    const claw = robot.skeleton.getBoneByName('Claw');
    check(
        robot instanceof Core.SkinnedMesh &&
            robot instanceof T.Mesh &&
            claw instanceof T.Bone &&
            claw === model.scene.getObjectByName('Claw'),
        'imported class identity'
    );
    const mixer = new T.AnimationMixer(model.scene);
    const wave = mixer.clipAction(model.animations[0]);
    const objects = {
        GLTFLoader: loader,
        WebGPURenderer: renderer,
        AnimationAction: wave,
        AnimationMixer: mixer,
        AnimationClip: model.animations[0],
        SkinnedMesh: robot,
        Skeleton: robot.skeleton,
        Bone: claw,
        BufferAttribute: robot.geometry.attributes.position
    };
    for (const [name, methods] of Object.entries(spec.classes)) {
        const Type = name === 'GLTFLoader' ? GLTFLoader : T[name];
        if (!['WebGPURenderer', 'GLTFLoader'].includes(name)) check(Type === Core[name], name + ' identity');
        const obj = objects[name] ?? new Type();
        check(obj instanceof Type, name);
        for (const key of [...methods, ...(spec.properties[name] ?? []), ...(spec.js.members[name] ?? [])])
            check(key in obj, name + '.' + key);
    }
    for (const [key, value] of Object.entries({ ...spec.constants, ...spec.js.constants }))
        check(T[key] === value && Core[key] === value, key);
    output.types = Object.keys(spec.classes).length;
    // Non-default constructors, including partial arcs and open ends.
    const shapes = [
        new T.BoxGeometry(2, 3, 4, 2, 1, 3),
        new T.PlaneGeometry(2, 3, 2, 4),
        new T.SphereGeometry(2, 8, 6, 0.2, Math.PI),
        new T.CylinderGeometry(0.5, 1, 2, 8, 2, true),
        new T.ConeGeometry(2, 3, 8, 2),
        new T.TorusGeometry(2, 0.4, 6, 12, Math.PI)
    ];
    output.shapes = shapes.map(g => [
        g.index.count,
        g.attributes.position.count,
        ...g.attributes.position.array.slice(0, 3)
    ]);
    const spot = new T.SpotLight(0xabcdef, 1.5, 6, 0.75, 0.3, 2);
    const point = new T.PointLight(0x987654, 2.5, 10, 2);
    output.lights = [spot.angle, spot.intensity, spot.target.type, point.color.getHex(), point.distance, point.decay];
    const vector = new T.Vector3(1, 2, 3).add(spot.position).sub(point.position).multiplyScalar(2);
    const matrix = new T.Matrix4().multiply(camera.matrixWorld);
    output.math = [vector.length(), vector.dot(spot.position), ...vector.normalize().applyMatrix4(matrix).toArray()];
    output.hierarchy = [];
    model.scene.traverse(o => {
        output.hierarchy.push([o.type, o.name, o.parent?.name ?? '']);
        if (o.isMesh) o.castShadow = true;
    });
    const other = await loader.loadAsync('models/robot.gltf');
    check(
        other.scene !== model.scene && other.scene.getObjectByName('Robot').material !== robot.material,
        'isolated instances'
    );
    const clone = model.scene.clone();
    check(
        clone.getObjectByName('Robot').geometry === robot.geometry &&
            clone.getObjectByName('Robot').material === robot.material &&
            clone.getObjectByName('Robot').skeleton === robot.skeleton,
        'clone sharing'
    );
    const box = new T.Box3().setFromObject(model.scene);
    output.bounds = [
        ...box.getSize(new T.Vector3()).toArray(),
        ...box.getCenter(new T.Vector3()).toArray(),
        box.isEmpty()
    ];
    const pivot = new T.Group(),
        child = new T.Object3D();
    check(pivot.add(child) === pivot && child.parent === pivot, 'parent');
    child.rotation.x = 0.6;
    child.quaternion.z = 0.1;
    child.rotation.y = -0.37;
    pivot.position.set(1, 2, 3);
    child.position.setScalar(0.5);
    output.transform = [...child.quaternion.toArray(), ...child.getWorldPosition(new T.Vector3()).toArray()];
    check(pivot.remove(child) === pivot && child.parent === null, 'remove');

    output.animation = [];
    function sample() {
        model.scene.updateMatrixWorld(true);
        output.animation.push(claw.matrixWorld.elements.slice());
    }
    check(mixer.clipAction(model.animations[0]) === wave, 'action identity');
    wave.reset().setEffectiveWeight(1).setEffectiveTimeScale(1).setLoop(T.LoopRepeat, Infinity).play();
    mixer.update(0.25);
    sample();
    wave.paused = true;
    mixer.update(0.5);
    sample();
    wave.paused = false;
    mixer.setTime(1);
    sample();
    const scan = mixer.clipAction(model.animations[1]).play();
    wave.crossFadeTo(scan, 0.5, false);
    mixer.update(0.25);
    sample();
    mixer.stopAllAction();
    sample();
    claw.rotation.z += 0.35;
    sample();
    robot.material.color.setHex(0xf89d9d);
    output.edits = [
        robot.material.color.getHex(),
        other.scene.getObjectByName('Robot').material.color.getHex(),
        other.scene.getObjectByName('Claw').rotation.z
    ];

    const parsed = await loader.parseAsync(await (await fetch('robot.glb')).arrayBuffer(), '');
    check(parsed.scene.getObjectByName('Robot') instanceof Core.SkinnedMesh, 'GLB from memory');
    const variants = await loader.loadAsync('variants.gltf');
    output.variants = [];
    variants.scene.traverse(o => output.variants.push([o.type, o.name]));
    const primitives = variants.scene.getObjectByName('Robot').children;
    check(primitives.length === 2 && primitives[0].material === primitives[1].material, 'shared glTF material');
    const variantMixer = new T.AnimationMixer(variants.scene);
    variantMixer.clipAction(variants.animations[0]).play();
    for (const time of [0, 0.15, 0.5, 0.62, 2.75]) {
        variantMixer.setTime(time);
        variants.scene.updateMatrixWorld(true);
        output.variants.push(variants.scene.getObjectByName('Claw').matrixWorld.elements.slice());
    }

    const swatches = await loader.loadAsync('swatches.gltf');
    output.sampling = swatches.scene.children.map(o => {
        const m = o.material,
            tex = m.map || m.normalMap || m.aoMap;
        return [m.type, tex.wrapS, tex.minFilter, tex.flipY, tex.colorSpace, m.normalScale?.x ?? 1, m.aoMapIntensity];
    });
    const textures = new T.TextureLoader();
    const png = await textures.loadAsync('stripes.png');
    const jpg = await new Promise((resolve, reject) => {
        const t = textures.load('photo.jpg', loaded => resolve(loaded === t && loaded), undefined, reject);
    });
    output.images = [png.image.width, png.image.height, jpg.image.width, jpg.image.height];

    const target = new T.RenderTarget(64, 64);
    renderer.setRenderTarget(target);
    check(renderer.getRenderTarget() === target, 'target');
    const plane = new T.Mesh(new T.PlaneGeometry(2, 2), new T.MeshBasicMaterial({ map: png }));
    const ortho = new T.OrthographicCamera(-1, 1, 1, -1, 0.1, 10);
    ortho.position.z = 2;
    const pass = new T.Scene().add(plane);
    renderer.render(pass, ortho);
    plane.geometry.attributes.position.setX(0, -0.85);
    plane.geometry.attributes.position.needsUpdate = true;
    plane.material.map = jpg;
    renderer.render(pass, ortho);
    renderer.setRenderTarget(null);
    check(renderer.getRenderTarget() === null, 'restore canvas');
    plane.material.map = target.texture;
    plane.position.set(-2, 0, -0.5);
    const light = new T.DirectionalLight(0xfff0da, 3.8);
    light.position.set(4, 6, 4);
    light.castShadow = true;
    light.shadow.mapSize.set(256, 256);
    renderer.shadowMap.enabled = true;
    scene.add(model.scene, light, new T.HemisphereLight(0xcfefff, 0xf7a5cc, 1.9), plane);
    renderer.render(scene, camera);
    return {
        output,
        async frames(done) {
            let count = 0;
            await renderer.setAnimationLoop(async time => {
                check(Number.isFinite(time), 'RAF timestamp');
                robot.visible = count !== 0;
                renderer.render(scene, camera);
                if (++count === 3) {
                    await renderer.setAnimationLoop(null);
                    check(renderer.getAnimationLoop() === null, 'cancel');
                    plane.geometry.dispose();
                    target.dispose();
                    await renderer.dispose();
                    done(output);
                }
            });
        }
    };
}
