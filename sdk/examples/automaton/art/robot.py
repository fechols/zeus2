"""Build the Automaton sample's original, self-contained glTF 2.0 rig."""
import json
import math
import struct
from pathlib import Path

blob = bytearray()
views, accessors, primitives = [], [], []


def accessor(rows, shape, fmt="f"):
    while len(blob) % 4:
        blob.append(0)
    start = len(blob)
    for row in rows:
        blob.extend(struct.pack("<" + fmt * len(row), *row))
    info = dict(bufferView=len(views), count=len(rows), type=shape, componentType=5126 if fmt == "f" else 5123)
    if shape in ("VEC3", "SCALAR"):
        info.update(min=list(map(min, zip(*rows))), max=list(map(max, zip(*rows))))
    views.append(dict(buffer=0, byteOffset=start, byteLength=len(blob) - start))
    accessors.append(info)
    return len(accessors) - 1


# Rigid sections with all vertices in the same bind space.
joints = [("Core", 0, 0, 0), ("Head", 0, .72, 0), ("Arm", 1, .37, 0), ("Claw", 1, -.47, 0)]
vertices, normals, colors, bones = [], [], [], []
ivory, teal, orange, glass, gold = (1, .84, .55), (.04, .55, .55), (1, .21, .055), (.02, .05, .11), (1, .68, .1)


def box(bone, color, x, y, z, width, height, depth):
    for axis in range(3):
        for sign in (-1, 1):
            for a, b in ((-1, -1), (1, -1), (1, 1), (-1, -1), (1, 1), (-1, 1)):
                unit = [0, 0, 0]
                unit[axis] = sign
                normals.append(unit.copy())
                unit[(axis + 1) % 3], unit[(axis + 2) % 3] = a * sign, b
                vertices.append([v + u * s / 2 for v, u, s in zip((x, y, z), unit, (width, height, depth))])
                bones.append([bone, 0, 0, 0])
                colors.append([*color, 1])


box(0, teal, 0, 0, 0, 1.46, 1.2, .96)
box(0, glass, 0, 0, .51, .87, .44, .06)
for i in range(3):
    box(0, (gold, teal, orange)[i], -.24 + i * .24, 0, .56, .12, .26, .07)
box(0, glass, 0, .7, 0, .48, .36, .46)
for s in (-1, 1):
    box(0, glass, .41 * s, -.94, 0, .34, .82, .4)
    box(0, ivory, .41 * s, -1.33, .1, .6, .42, .8)
    box(0, orange, .41 * s, -1.58, .1, .65, .1, .89)
    box(1, orange, .88 * s, 1.32, 0, .21, .53, .52)
    box(1, teal, .39 * s, 1.31, .61, .14, .27, .08)
    arm, hand = (2, 3) if s > 0 else (0, 0)
    box(arm, orange, s, .36, 0, .48, .48, .63)
    box(arm, glass, s, -.06, 0, .3, .56, .35)
    box(hand, ivory, s, -.47, 0, .53, .45, .61)
    for side in (-1, 1):
        box(hand, gold, s + .18 * side, -.8, 0, .12, .25, .38)
box(1, ivory, 0, 1.32, 0, 1.65, 1.04, 1.02)
box(1, glass, 0, 1.31, .53, 1.38, .59, .1)
box(1, teal, 0, 1.99, 0, .09, .31, .09)
box(1, orange, 0, 2.21, 0, .22, .22, .22)

attrs = dict(POSITION=accessor(vertices, "VEC3"), NORMAL=accessor(normals, "VEC3"),
             COLOR_0=accessor(colors, "VEC4"), JOINTS_0=accessor(bones, "VEC4", "H"),
             WEIGHTS_0=accessor([[1, 0, 0, 0]] * len(bones), "VEC4"))
primitives.append(dict(attributes=attrs, material=0))
nodes = [dict(name=name, translation=[x, y, z]) for name, x, y, z in joints]
nodes[0]["children"] = [1, 2]
nodes[2]["children"] = [3]
nodes[3]["translation"] = [0, -.84, 0]
nodes.append(dict(name="Robot", mesh=0, skin=0))
bind = accessor([[1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, -x, -y, -z, 1] for _, x, y, z in joints], "MAT4")
times = accessor([[i * .5] for i in range(7)], "SCALAR")


def animation(name, *tracks):
    channels, samplers = [], []
    for bone, axis, degrees in tracks:
        keys = []
        for angle in degrees:
            t = math.radians(angle) / 2
            q = [0, 0, 0, math.cos(t)]
            q[axis] = math.sin(t)
            keys.append(q)
        channels.append(dict(sampler=len(samplers), target=dict(node=bone, path="rotation")))
        samplers.append(dict(input=times, output=accessor(keys, "VEC4")))
    return dict(name=name, channels=channels, samplers=samplers)


clips = [animation("Wave", (2, 2, [0, 80, 130, 100, 130, 80, 0]),
                   (3, 2, [0, 20, 42, -18, 42, 20, 0]), (1, 2, [0, 5, -9, 0, -9, 5, 0])),
         animation("Scan", (1, 1, [0, -35, -35, 0, 35, 35, 0]))]
doc = dict(asset=dict(version="2.0"), scene=0, scenes=[dict(nodes=[0, 4])], nodes=nodes,
           skins=[dict(joints=list(range(4)), inverseBindMatrices=bind, skeleton=0)],
           meshes=[dict(primitives=primitives)], materials=[dict(pbrMetallicRoughness=dict(metallicFactor=.24, roughnessFactor=.39))],
           animations=clips, buffers=[dict(byteLength=len(blob))], bufferViews=views, accessors=accessors)
data = json.dumps(doc, separators=(",", ":")).encode()
data += b" " * (-len(data) % 4)
(Path(__file__).parent.parent / "game/robot.glb").write_bytes(
    struct.pack("<4sIII4s", b"glTF", 2, len(data) + len(blob) + 28, len(data), b"JSON")
    + data + struct.pack("<I4s", len(blob), b"BIN\0") + blob
)
