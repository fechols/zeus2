// Private capability passed only to the player-owned Three module.
// Do not export the temporary heap or raw GPU dispatch to cartridge modules.
const threeBridge = Object.freeze({
    load(path, image) {
        return temporary(() => prepare(image ? 24 : 23, ...string(path)));
    },
    parse(data) {
        return retained(data, id => prepare(23, id));
    },
    prepare(format) {
        if (!gpu(0x1010, 15, enumValue('texture_format', format))) throw Error('Three.js pipeline preparation failed');
    },
    geometry(position, index, normal, uv, color, joints, weights) {
        return temporary(() => {
            const ptr = data => (data ? copy(data) : 0);
            const id = gpu(
                0x1010,
                3,
                ptr(position),
                position.length / 3,
                ptr(index),
                index?.length ?? 0,
                ptr(normal),
                ptr(uv),
                ptr(color),
                ptr(joints),
                ptr(weights)
            );
            if (!id) throw Error('Invalid Three.js geometry or GPU quota exceeded');
            return id;
        });
    },
    release(id) {
        gpu(0x1010, 6, id);
    },
    encode(encoder, target, keep, records, bones) {
        if (!(encoder instanceof GPUCommandEncoder && target instanceof GPUTexture))
            throw TypeError('Expected a WebGPU encoder and texture');
        temporary(() => {
            if (
                !gpu(
                    0x1010,
                    22,
                    copy(records),
                    records.length / 65,
                    copy(bones),
                    bones.length / 16,
                    encoder,
                    target,
                    +keep
                )
            )
                throw Error('Three.js render refused');
        });
    }
});
