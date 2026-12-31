"""Generate the glTF tests and the textured version of Automaton without external tools."""
import json
import struct
import zlib


def png(size, row):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    raw = b"".join(b"\0" + row(y) for y in range(size))
    header = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")


def split(glb):
    n = struct.unpack_from("<I", glb, 12)[0]
    return json.loads(glb[20:20 + n]), glb[28 + n:]


def textured(glb, size=1024):
    doc, data = split(glb)
    blob = bytearray(data)

    def view(b):
        blob.extend(b"\0" * (-len(blob) % 4))
        doc["bufferViews"].append(dict(buffer=0, byteOffset=len(blob), byteLength=len(b)))
        blob.extend(b)
        return len(doc["bufferViews"]) - 1

    prim = doc["meshes"][0]["primitives"][0]
    count = doc["accessors"][prim["attributes"]["POSITION"]]["count"]
    uv = struct.pack("<12f", 0, 0, 1, 0, 1, 1, 0, 0, 1, 1, 0, 1)
    prim["attributes"]["TEXCOORD_0"] = len(doc["accessors"])
    doc["accessors"].append(dict(bufferView=view(uv * (count // 6)), count=count, type="VEC2", componentType=5126))
    rows = [b"".join(bytes((x % 256, y, 220, 255)) for x in range(size)) for y in range(min(256, size))]
    pixels = png(size, lambda y: rows[y % 256])
    doc["images"] = [dict(bufferView=view(pixels), mimeType="image/png")]
    doc["textures"] = [dict(source=0)]
    doc["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"] = dict(index=0)
    doc["buffers"][0]["byteLength"] = len(blob)
    body = json.dumps(doc, separators=(",", ":")).encode()
    body += b" " * (-len(body) % 4)
    blob.extend(b"\0" * (-len(blob) % 4))
    return (struct.pack("<4sIII4s", b"glTF", 2, len(body) + len(blob) + 28, len(body), b"JSON")
            + body + struct.pack("<I4s", len(blob), b"BIN\0") + blob)


def indexed_triangles(count):
    data = struct.pack("<9f", 0, 0, 0, 1, 0, 0, 0, 1, 0) + b"\0\1\2" * (count // 3)
    return dict(
        asset=dict(version="2.0"), scenes=[dict(nodes=[0])], nodes=[dict(mesh=0)],
        buffers=[dict(byteLength=len(data), uri="mesh.bin")],
        meshes=[dict(primitives=[dict(attributes=dict(POSITION=0), indices=1)])],
        bufferViews=[dict(buffer=0, byteLength=36), dict(buffer=0, byteOffset=36, byteLength=count)],
        accessors=[dict(bufferView=0, componentType=5126, type="VEC3", count=3, min=[0]*3, max=[1, 1, 0]),
                   dict(bufferView=1, componentType=5121, type="SCALAR", count=count)],
    ), data


def swatches(folder):
    """Six squares with varying sampler, normal scale and occlusion strength."""
    data = bytearray()
    views, accessors, meshes, nodes, materials = [], [], [], [], []

    def floats(n, vectors):
        start = len(data)
        for v in vectors:
            data.extend(struct.pack(f"<{n}f", *v))
        views.append(dict(buffer=0, byteOffset=start, byteLength=len(data)-start))
        accessors.append(dict(bufferView=len(views)-1, componentType=5126, type=f"VEC{n}", count=6))
        return len(accessors)-1

    corners = [(0, 0), (1, 0), (1, 1), (0, 0), (1, 1), (0, 1)]
    pos = floats(3, [(x-.5, y-.5, 0) for x, y in corners])
    accessors[pos].update(min=[-.5, -.5, 0], max=[.5, .5, 0])
    normal = floats(3, [(0, 0, 1)]*6)
    uv = floats(2, corners)
    offset = floats(2, [(1.125, .5)]*6)
    for i in range(6):
        surface = dict(metallicFactor=0)
        material = dict(pbrMetallicRoughness=surface)
        if i < 2:
            surface.update(baseColorTexture=dict(index=i))
            material.update(extensions=dict(KHR_materials_unlit={}))
        elif i < 4:
            material.update(normalTexture=dict(index=2, scale=i-2))
        else:
            material.update(occlusionTexture=dict(index=3, strength=i-4))
        materials.append(material)
        attrs = dict(POSITION=pos, NORMAL=normal, TEXCOORD_0=offset if i < 2 else uv)
        meshes.append(dict(primitives=[dict(attributes=attrs, material=i)]))
        nodes.append(dict(mesh=i, translation=[i-2.5, 1.3, 0], scale=[.85, .85, 1]))
    names = ["stripes.png", "normal.png", "ao.png"]
    for name, row in zip(names, (bytes([255, 0, 0, 255, 0, 0, 255, 255]),
                                 bytes([255, 128, 128, 255])*2, bytes([0, 0, 0, 255])*2)):
        (folder / name).write_bytes(png(2, lambda y: row))
    doc = dict(asset=dict(version="2.0"), scenes=[dict(nodes=list(range(6)))], nodes=nodes,
               extensionsUsed=["KHR_materials_unlit"], materials=materials, meshes=meshes,
               images=[dict(uri=name) for name in names],
               samplers=[dict(wrapS=wrap, magFilter=9728, minFilter=9728) for wrap in (10497, 33071)],
               textures=[dict(source=0, sampler=0), dict(source=0, sampler=1), dict(source=1), dict(source=2)],
               buffers=[dict(byteLength=len(data), uri="squares.bin")], bufferViews=views, accessors=accessors)
    (folder / "squares.bin").write_bytes(data)
    (folder / "swatches.gltf").write_text(json.dumps(doc))


def animated_variants(folder, glb):
    """One STEP channel, one quaternion spline, duplicate names and two primitives."""
    doc, data = split(glb)
    blob = bytearray(data)
    clip = doc["animations"][0]
    clip["samplers"][0]["interpolation"] = "STEP"
    spline = clip["samplers"][1]
    spline["interpolation"] = "CUBICSPLINE"
    accessor = doc["accessors"][spline["output"]]
    view = doc["bufferViews"][accessor["bufferView"]]
    values = data[view["byteOffset"]:view["byteOffset"] + view["byteLength"]]
    accessor["bufferView"] = len(doc["bufferViews"])
    accessor["count"] *= 3
    doc["bufferViews"].append(dict(buffer=0, byteOffset=len(blob), byteLength=3 * len(values)))
    for pos in range(0, len(values), 16):
        blob.extend(bytes(16) + values[pos:pos + 16] + bytes(16))
    primitives = doc["meshes"][0]["primitives"]
    primitives.append(primitives[0].copy())
    doc["scenes"][0]["nodes"].append(len(doc["nodes"]))
    doc["nodes"].append(dict(name="Arm"))
    doc["buffers"][0].update(byteLength=len(blob), uri="variants.bin")
    (folder / "variants.bin").write_bytes(blob)
    (folder / "variants.gltf").write_text(json.dumps(doc))
