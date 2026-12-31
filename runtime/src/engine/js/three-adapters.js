// Bundled with the pinned Three.Core module and r188's glTF interpolants.
import * as T from 'three/src/Three.Core.js';
import CanvasTarget from 'three/src/renderers/common/CanvasTarget.js';
const host = import.meta.three;
const maps = ['map', 'normalMap', 'roughnessMap', 'metalnessMap', 'emissiveMap', 'aoMap'];
const compressed = new WeakMap(),
    mipmaps = new WeakMap();
let devicePromise;
function device() {
    return (devicePromise ??= (async () => {
        const adapter = await navigator.gpu.requestAdapter();
        if (!adapter) throw Error('WebGPU adapter unavailable');
        const requiredFeatures = [...adapter.features].filter(f => f.startsWith('texture-compression-'));
        try {
            return await adapter.requestDevice({ requiredFeatures });
        } finally {
            adapter.release();
        }
    })());
}

// The native importer has checked all counts, references and image sizes.
// Copy the individual buffers so one retained attribute cannot pin a whole file.
function decode(data, standalone) {
    const u = new Uint32Array(data.buffer),
        f = new Float32Array(data.buffer);
    let i = 0;
    const word = () => u[i++];
    const floats = n => f.slice(i, (i += n));
    const name = () => {
        const length = word(),
            start = i * 4;
        i += Math.ceil(length / 4);
        return new TextDecoder().decode(data.subarray(start, start + length));
    };
    const list = fn => Array.from({ length: word() }, fn);
    const textures = list(() => {
        const t = standalone ?? new T.Texture();
        const width = word(),
            height = word(),
            srgb = word();
        const wrap = [T.RepeatWrapping, T.ClampToEdgeWrapping, T.MirroredRepeatWrapping];
        const x = word(),
            y = word(),
            mag = word(),
            min = word(),
            mip = word(),
            size = word();
        const pixels = data.slice(i * 4, i * 4 + size);
        i += size / 4;
        t.image = { width, height, data: pixels.subarray(0, width * height * 4) };
        mipmaps.set(t.image, pixels);
        if (!standalone) {
            t.flipY = false;
            t.colorSpace = srgb ? T.SRGBColorSpace : T.NoColorSpace;
            t.wrapS = wrap[x];
            t.wrapT = wrap[y];
            t.magFilter = mag ? T.LinearFilter : T.NearestFilter;
            t.minFilter = [
                [T.NearestFilter, T.LinearFilter],
                [T.NearestMipmapNearestFilter, T.LinearMipmapNearestFilter],
                [T.NearestMipmapLinearFilter, T.LinearMipmapLinearFilter]
            ][mip][min];
        }
        t.needsUpdate = true;
        return t;
    });
    if (standalone) return standalone;

    const geometry = list(() => {
        const g = new T.BufferGeometry();
        const mask = word(),
            count = word(),
            indices = word();
        const attribute = (key, size, offset, source = f, Type = Float32Array) => {
            const array = new Type(count * size);
            for (let j = 0; j < count; j++) {
                const at = i + j * 20 + offset;
                for (let k = 0; k < size; k++) array[j * size + k] = source[at + k];
            }
            g.setAttribute(key, new T.BufferAttribute(array, size));
        };
        attribute('position', 3, 0);
        if (mask & 1) attribute('normal', 3, 3);
        if (mask & 2) attribute('uv', 2, 6);
        if (mask & 4) attribute('color', mask & 64 ? 3 : 4, 8);
        if (mask & 8) attribute('skinIndex', 4, 12, u, Uint16Array);
        if (mask & 16) attribute('skinWeight', 4, 16);
        i += count * 20;
        if (mask & 32) g.setIndex(new T.BufferAttribute(u.slice(i, i + indices), 1));
        i += indices;
        return g;
    });
    const materials = list(() => {
        const label = name(),
            values = floats(12);
        const m = word() ? new T.MeshBasicMaterial() : new T.MeshStandardMaterial();
        m.name = label;
        m.color.fromArray(values);
        m.opacity = values[3];
        m.emissive?.fromArray(values, 4);
        if (m.isMeshStandardMaterial) {
            m.metalness = values[7];
            m.roughness = values[8];
            m.normalScale.setScalar(values[10]);
        }
        m.alphaTest = values[9];
        m.aoMapIntensity = values[11];
        m.transparent = !!word();
        m.depthWrite = !m.transparent;
        m.side = word() ? T.DoubleSide : T.FrontSide;
        for (const key of maps) {
            const t = textures[word()];
            if (t) m[key] = t;
        }
        return m;
    });
    const parents = [],
        skinIds = [];
    const nodes = list(() => {
        const label = name(),
            kind = word(),
            parent = word(),
            g = geometry[word()],
            m = materials[word()];
        parents.push(parent);
        skinIds.push(word());
        const obj =
            kind === 11
                ? new T.Bone()
                : kind === 2
                  ? new T.Group()
                  : kind === 12
                    ? new T.SkinnedMesh(g, m)
                    : kind === 3
                      ? new T.Mesh(g, m)
                      : new T.Object3D();
        if (m && g?.attributes.color) m.vertexColors = true;
        obj.name = label;
        obj.applyMatrix4(new T.Matrix4().fromArray(floats(16)));
        return obj;
    });
    for (let n = 1; n < nodes.length; n++) nodes[parents[n]].add(nodes[n]);
    const skins = list(() => {
        const inverses = [];
        const bones = list(() => {
            const bone = nodes[word()];
            inverses.push(new T.Matrix4().fromArray(floats(16)));
            return bone;
        });
        return new T.Skeleton(bones, inverses);
    });
    for (let n = 0; n < nodes.length; n++)
        if (nodes[n].isSkinnedMesh) nodes[n].bind(skins[skinIds[n]], new T.Matrix4());
    const animations = list(() => {
        const label = name();
        const tracks = list(() => {
            const node = nodes[word()],
                channel = word(),
                mode = word(),
                nt = word(),
                nv = word();
            const path = (node.name || node.uuid) + '.' + ['position', 'quaternion', 'scale'][channel];
            const Track = channel === 1 ? T.QuaternionKeyframeTrack : T.VectorKeyframeTrack;
            const track = new Track(
                path,
                floats(nt),
                floats(nv),
                mode === 1 ? T.InterpolateDiscrete : T.InterpolateLinear
            );
            if (mode === 2) {
                const C = channel === 1 ? GLTFCubicSplineQuaternionInterpolant : GLTFCubicSplineInterpolant;
                track.createInterpolant = function (result) {
                    return new C(this.times, this.values, this.getValueSize() / 3, result);
                };
                track.createInterpolant.isInterpolantFactoryMethodGLTFCubicSpline = true;
            }
            return track;
        });
        return new T.AnimationClip(label, -1, tracks);
    });
    if (i !== u.length) throw Error('Invalid native model data');
    const scene = nodes[0];
    scene.updateMatrixWorld();
    return { scene, scenes: [scene], animations, cameras: [], asset: { version: '2.0' }, userData: {} };
}
function load(loader, path, texture, onLoad, onError) {
    const url = loader.manager.resolveURL(loader.path + path);
    loader.manager.itemStart(url);
    (async () => {
        if (texture && /\.ktx2$/i.test(url)) {
            const gpu = await Zeus.texture.load(await device(), url);
            texture.image = { width: gpu.width, height: gpu.height };
            texture.flipY = false;
            texture.colorSpace = gpu.format.endsWith('srgb') ? T.SRGBColorSpace : T.NoColorSpace;
            const source = texture.source;
            compressed.set(source, gpu);
            texture.addEventListener('dispose', () => {
                if (compressed.delete(source)) gpu.release();
            });
            texture.needsUpdate = true;
            return texture;
        }
        return decode(await host.load(url, !!texture), texture);
    })()
        .then(
            asset => onLoad?.(asset),
            err => {
                loader.manager.itemError(url);
                if (onError) onError(err);
                else console.error(err);
            }
        )
        .finally(() => loader.manager.itemEnd(url));
}
export class TextureLoader extends T.Loader {
    load(url, onLoad, onProgress, onError) {
        const texture = new T.Texture();
        load(this, url, texture, onLoad, onError);
        return texture;
    }
}
export class GLTFLoader extends T.Loader {
    async parseAsync(data, path = '') {
        if (path) throw TypeError('Buffer models must be self-contained');
        return decode(await host.parse(typeof data === 'string' ? new TextEncoder().encode(data) : data));
    }
    load(url, onLoad, onProgress, onError) {
        load(this, url, null, onLoad, onError);
    }
}

const attrs = ['position', 'normal', 'uv', 'color', 'skinIndex', 'skinWeight'];
function uploadGeometry(g, vertexColors) {
    const count = g.attributes.position?.count;
    if (!Number.isInteger(count) || count <= 0 || count > 1e6 || g.index?.count > 3e6)
        throw RangeError('Invalid triangle geometry');
    const arrays = attrs.map((name, index) => {
        const a = g.attributes[name],
            size = [3, 3, 2, 4, 4, 4][index];
        if (!a || (name === 'color' && !vertexColors)) return null;
        if (a.count !== count || (a.itemSize !== size && !(name === 'color' && a.itemSize === 3)))
            throw RangeError('Invalid ' + name + ' attribute');
        if (a.array instanceof Float32Array && a.itemSize === size && !a.isInterleavedBufferAttribute) return a.array;
        const values = new Float32Array(count * size);
        for (let j = 0; j < count; j++)
            for (let k = 0; k < size; k++) values[j * size + k] = k < a.itemSize ? a.getComponent(j, k) : 1;
        return values;
    });
    const index = g.index ? Uint32Array.from(g.index.array) : null;
    return host.geometry(arrays[0], index, ...arrays.slice(1));
}
function cleanup(entry) {
    if (entry.owner.delete(entry)) entry.release();
}
const registryCleanup = new FinalizationRegistry(cleanup);
class Resources {
    constructor() {
        this.entries = new WeakMap();
        this.owned = new Set();
    }
    cache(key, value, release) {
        const entry = { owner: this.owned, release, token: {}, key: new WeakRef(key) };
        const remove = () => {
            key.removeEventListener('dispose', remove);
            this.entries.delete(key);
            registryCleanup.unregister(entry.token);
            cleanup(entry);
        };
        entry.listener = new WeakRef(remove);
        // The registry must not retain the source object through its listener.
        registryCleanup.register(key, entry, entry.token);
        this.entries.set(key, { value, remove });
        key.addEventListener('dispose', remove);
        this.owned.add(entry);
        return value;
    }
    clear() {
        for (const entry of this.owned) {
            registryCleanup.unregister(entry.token);
            entry.key.deref()?.removeEventListener('dispose', entry.listener.deref());
            entry.release();
        }
        this.owned.clear();
        this.entries = new WeakMap();
    }
    geometry(g, vertexColors) {
        // Two meshes can reference the same geometry in a single draw list
        // while only one material enables the vertex color attribute.
        const colored = !!(vertexColors && g.attributes.color);
        const variants = this.entries.get(g)?.value ?? new Map();
        const prev = variants.get(colored);
        const attributes = [g.index, ...attrs.map(k => g.attributes[k])];
        if (prev && attributes.every((a, j) => prev.attributes[j] === a && prev.versions[j] === a?.version))
            return prev.id;
        const id = uploadGeometry(g, colored);
        if (!variants.size)
            this.cache(g, variants, () => {
                for (const entry of variants.values()) host.release(entry.id);
            });
        if (prev) host.release(prev.id);
        variants.set(colored, { id, attributes, versions: attributes.map(a => a?.version) });
        return id;
    }
    target(t, dev) {
        const old = this.entries.get(t);
        if (old) return old.value;
        if (t.samples > 1 || t.depth !== 1 || t.textures.length !== 1)
            throw Error('Expected a single-sample 2D render target');
        const texture = dev.createTexture({ size: [t.width, t.height], format: 'rgba8unorm-srgb', usage: 23 });
        this.entries.set(t.texture, { value: texture });
        const key = new WeakRef(t.texture),
            entries = this.entries;
        return this.cache(t, texture, () => {
            entries.delete(key.deref());
            texture.release();
        });
    }
    texture(t, dev) {
        if (!t) return 0;
        if (compressed.has(t.source)) return compressed.get(t.source).id;
        const old = this.entries.get(t);
        if (t.isRenderTargetTexture) return old?.value.id ?? 0;
        if (old && old.value.version === t.version && old.value.space === t.colorSpace) return old.value.texture.id;
        const image = t.image;
        if (!image?.data) return 0;
        const { width, height, data } = image;
        if (!(data instanceof Uint8Array) || data.length !== width * height * 4)
            throw TypeError('Expected RGBA8 pixels');
        const levelsData = mipmaps.get(image);
        const pixels = levelsData?.buffer === data.buffer ? levelsData : data;
        const levels = pixels.length === data.length ? 1 : Math.floor(Math.log2(Math.max(width, height))) + 1;
        const texture = dev.createTexture({
            format: t.colorSpace === T.SRGBColorSpace ? 'rgba8unorm-srgb' : 'rgba8unorm',
            size: [width, height],
            mipLevelCount: levels,
            usage: 6
        });
        try {
            for (let level = 0, offset = 0; level < levels; level++) {
                const w = Math.max(1, width >> level),
                    h = Math.max(1, height >> level),
                    length = w * h * 4;
                dev.queue.writeTexture(
                    { texture, mipLevel: level },
                    pixels.subarray(offset, offset + length),
                    { bytesPerRow: w * 4, rowsPerImage: h },
                    [w, h, 1]
                );
                offset += length;
            }
        } catch (e) {
            texture.release();
            throw e;
        }
        old?.remove();
        this.cache(t, { texture, version: t.version, space: t.colorSpace }, () => texture.release());
        return texture.id;
    }
}

function sampling(t) {
    const wrap = w => (w === T.RepeatWrapping ? 0 : w === T.MirroredRepeatWrapping ? 2 : 1);
    const filter = t.minFilter;
    const linear = [T.LinearFilter, T.LinearMipmapNearestFilter, T.LinearMipmapLinearFilter].includes(filter);
    const mip = [T.NearestFilter, T.LinearFilter].includes(filter)
        ? 0
        : [T.LinearMipmapNearestFilter, T.NearestMipmapNearestFilter].includes(filter)
          ? 1
          : 2;
    return (
        256 |
        wrap(t.wrapS) |
        (wrap(t.wrapT) << 2) |
        ((t.magFilter === T.LinearFilter) << 4) |
        (linear << 5) |
        (mip << 6) |
        (+t.flipY << 9)
    );
}

// Record layout matches Snapshot in gpu::three. Scene and camera come first,
// followed by visible lights and meshes sharing immutable geometry handles.
function snapshot(renderer, resources, dev, scene, camera) {
    if (camera.coordinateSystem !== T.WebGPUCoordinateSystem) {
        camera.coordinateSystem = T.WebGPUCoordinateSystem;
        camera.updateProjectionMatrix();
    }
    if (scene.matrixWorldAutoUpdate) scene.updateMatrixWorld();
    if (!camera.parent && camera.matrixWorldAutoUpdate) camera.updateMatrixWorld();
    const visible = [];
    let joints = 0;
    scene.traverseVisible(o => {
        if (!o.layers.test(camera.layers)) return;
        if (o.isLight) visible.push(o);
        else if (o.isMesh && o.material?.visible) {
            if (o.isSkinnedMesh) joints += o.skeleton.bones.length;
            visible.push(o);
        }
    });
    if (visible.length > 8192 || joints > 262143) throw RangeError('Three.js frame limit exceeded');
    const u = new Uint32Array((visible.length + 2) * 65),
        f = new Float32Array(u.buffer);
    const bones = new Float32Array(joints * 16);
    const texture = t => resources.texture(t, dev);
    u[1] = renderer.shadowMap.enabled ? 128 : 0;
    u[2] = scene.background?.getHex() ?? 0;
    u[4] = texture(scene.environment);
    f[26] = scene.environmentIntensity ?? 1;
    f.set(camera.projectionMatrix.elements, 34);
    f.set(camera.matrixWorld.elements, 65 + 34);
    u[65 + 56] = camera.isPerspectiveCamera ? 4 : camera.isOrthographicCamera ? 5 : 0;
    const target = new T.Vector3(),
        m = new T.Matrix4();
    let offset = 0;
    for (let k = 0; k < visible.length; k++) {
        const o = visible[k],
            p = (k + 2) * 65;
        u[p + 1] = (o.castShadow ? 2 : 0) | (o.receiveShadow ? 4 : 0);
        f.set(o.matrixWorld.elements, p + 34);
        if (o.isLight) {
            u[p + 56] = o.isAmbientLight
                ? 6
                : o.isDirectionalLight
                  ? 7
                  : o.isPointLight
                    ? 8
                    : o.isSpotLight
                      ? 9
                      : o.isHemisphereLight
                        ? 10
                        : 0;
            o.color.toArray(f, p + 50);
            o.groundColor?.toArray(f, p + 53);
            if (o.target) target.setFromMatrixPosition(o.target.matrixWorld).toArray(f, p + 23);
            const shadow = o.shadow;
            if (o.isDirectionalLight && o.castShadow && shadow.mapSize.x !== shadow.mapSize.y)
                throw RangeError('Expected a square directional shadow map');
            f.set(
                [
                    o.intensity,
                    o.distance ?? 0,
                    o.decay ?? 2,
                    o.angle ?? 0,
                    shadow?.bias ?? 0,
                    shadow?.camera.right ?? 5,
                    shadow?.mapSize.x ?? 512
                ],
                p + 26
            );
            continue;
        }
        const mat = o.material;
        if (!mat.isMeshBasicMaterial && !mat.isMeshStandardMaterial) throw TypeError('Unsupported Three.js material');
        u[p] = resources.geometry(o.geometry, mat.vertexColors);
        u[p + 56] = 3;
        u[p + 1] |=
            (mat.isMeshBasicMaterial ? 8 : 0) | (mat.transparent ? 16 : 0) | (mat.side === T.DoubleSide ? 32 : 0);
        mat.color.toArray(f, p + 50);
        if (mat.emissive) {
            mat.emissive.toArray(f, p + 53);
            for (let i = 0; i < 3; i++) f[p + 53 + i] *= mat.emissiveIntensity;
        }
        f.set(
            [
                mat.opacity,
                mat.metalness ?? 0,
                mat.roughness ?? 1,
                mat.alphaTest,
                mat.normalScale?.x ?? 1,
                mat.aoMapIntensity ?? 1
            ],
            p + 26
        );
        for (let j = 0; j < maps.length; j++) {
            const t = mat[maps[j]];
            if (t) {
                u[p + 4 + j] = texture(t);
                u[p + 59 + j] = sampling(t);
            }
        }
        if (o.isSkinnedMesh) {
            const sk = o.skeleton;
            u[p + 57] = offset;
            u[p + 58] = sk.bones.length;
            for (let j = 0; j < sk.bones.length; j++) {
                m.multiplyMatrices(sk.bones[j].matrixWorld, sk.boneInverses[j]).multiply(o.bindMatrix);
                m.premultiply(o.bindMatrixInverse).toArray(bones, 16 * offset++);
            }
        }
    }
    return [u, bones];
}

export class WebGPURenderer extends T.EventDispatcher {
    #resources = new Resources();
    #canvas;
    #init;
    #dev;
    #context;
    #target = null;
    #frame;
    #callback;
    constructor({ canvas = Zeus.canvas } = {}) {
        super();
        if (canvas !== Zeus.canvas) throw TypeError('Expected the Zeus canvas');
        this.isWebGPURenderer = true;
        this.domElement = canvas;
        this.#canvas = new CanvasTarget(canvas);
        this.shadowMap = { enabled: false, transmitted: false, type: T.PCFShadowMap };
        this.autoClear = true;
    }
    get initialized() {
        return !!this.#dev;
    }
    get backend() {
        return { device: this.#dev };
    }
    get coordinateSystem() {
        return T.WebGPUCoordinateSystem;
    }
    async init() {
        return (this.#init ??= (async () => {
            const dev = await device();
            const ctx = this.domElement.getContext('webgpu');
            host.prepare('rgba8unorm');
            await ctx.configureAsync({ device: dev, format: 'rgba8unorm' });
            this.#context = ctx;
            this.#dev = dev;
            return this;
        })());
    }
    setSize(w, h, updateStyle = true) {
        this.#canvas.setSize(w, h, updateStyle);
    }
    getSize(out) {
        return this.#canvas.getSize(out);
    }
    setPixelRatio(value = 1) {
        this.#canvas.setPixelRatio(value);
    }
    getPixelRatio() {
        return this.#canvas.getPixelRatio();
    }
    getDrawingBufferSize(out) {
        return this.#canvas.getDrawingBufferSize(out);
    }
    setRenderTarget(target) {
        this.#target = target;
    }
    getRenderTarget() {
        return this.#target;
    }
    encode(scene, camera, encoder, target, load = false) {
        if (!this.initialized)
            throw Error(
                'THREE.Renderer: .render() called before the backend is initialized. Use "await renderer.init();" before rendering.'
            );
        host.encode(encoder, target, load, ...snapshot(this, this.#resources, this.#dev, scene, camera));
    }
    render(scene, camera) {
        if (!this.initialized)
            throw Error(
                'THREE.Renderer: .render() called before the backend is initialized. Use "await renderer.init();" before rendering.'
            );
        const target = this.#target
            ? this.#resources.target(this.#target, this.#dev)
            : this.#context.getCurrentTexture();
        const encoder = this.#dev.createCommandEncoder();
        try {
            this.encode(scene, camera, encoder, target, !this.autoClear);
            this.#dev.queue.submit([encoder.finish()]);
        } finally {
            encoder.release();
        }
    }
    async setAnimationLoop(callback) {
        if (!this.initialized) await this.init();
        cancelAnimationFrame(this.#frame);
        this.#callback = callback;
        if (callback !== null) {
            const tick = time => {
                this.#frame = requestAnimationFrame(tick);
                callback(time);
            };
            this.#frame = requestAnimationFrame(tick);
        }
    }
    getAnimationLoop() {
        return this.#callback ?? null;
    }
    async dispose() {
        if (this.#init)
            try {
                await this.#init;
            } catch {}
        cancelAnimationFrame(this.#frame);
        this.#callback = this.#target = null;
        this.#resources.clear();
        this.#context?.unconfigure();
        this.#init = this.#dev = this.#context = null;
    }
}
