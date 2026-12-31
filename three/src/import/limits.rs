//! Bound work before handing cartridge data to the recursive three.js parser.
use super::*;
use threers::loaders::json::Value;

fn index(v: &Value) -> Result<usize> {
    let n = v.as_number().ok_or("expected glTF index")?;
    check(n >= 0. && n.fract() == 0. && n <= u32::MAX as f64, "invalid glTF index")?;
    Ok(n as usize)
}
fn field(v: &Value, key: &str) -> Result<usize> {
    index(v.get(key).ok_or_else(|| format!("missing {key}"))?)
}
fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

// Bound stack use and account for the JSON tree before allocating it. String
// contents (including data URIs) count towards bytes, not nesting or entries.
pub(super) fn container(bytes: &[u8], source: &mut impl Source) -> Result<()> {
    check(bytes.len() <= MAX_BYTES, "source exceeds 128 MiB")?;
    let json = if bytes.starts_with(b"glTF") {
        let word = |i| {
            bytes
                .get(i..i + 4)
                .map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize)
        };
        check(
            word(4) == Some(2) && word(8) == Some(bytes.len()) && word(16) == Some(0x4e4f534a),
            "invalid GLB header",
        )?;
        let n = word(12).ok_or("missing GLB JSON")?;
        check(n.is_multiple_of(4), "unaligned GLB JSON")?;
        let json = bytes.get(20..20 + n).ok_or("short GLB JSON")?;
        let mut next = 20 + n;
        while next < bytes.len() {
            let kind = word(next + 4).ok_or("short GLB chunk")?;
            let len = word(next).ok_or("short GLB chunk")?;
            check(
                len.is_multiple_of(4) && kind != 0x4e4f534a && (kind != 0x004e4942 || next == 20 + n),
                "invalid GLB chunk",
            )?;
            next += 8 + len;
        }
        check(next == bytes.len(), "invalid GLB length")?;
        json
    } else {
        bytes
    };
    let (mut depth, mut quoted, mut escaped, mut entries) = (0i32, false, false, 0usize);
    for &b in json {
        if escaped {
            escaped = false;
            continue;
        }
        if quoted && b == b'\\' {
            escaped = true;
            continue;
        }
        if b == b'"' {
            quoted = !quoted;
            continue;
        }
        if quoted {
            continue;
        }
        match b {
            b'{' | b'[' => {
                depth += 1;
                entries += 1;
                check(depth <= 128, "glTF JSON nesting too deep")?
            }
            b'}' | b']' => {
                depth -= 1;
                check(depth >= 0, "invalid JSON nesting")?
            }
            b',' | b':' => entries += 1,
            _ => {}
        }
    }
    source.reserve(4096 + bytes.len() + 4 * json.len() + entries * 128)
}

// The parser normally builds every scene into a single-parent arena. Select
// one beforehand so a shared node cannot be moved into another scene.
pub(super) fn select_scene(root: &mut Value, source: &mut impl Source) -> Result<()> {
    check(
        root.get("asset").and_then(|v| v.get("version")).and_then(Value::as_str) == Some("2.0"),
        "expected glTF 2.0",
    )?;
    let chosen = root.get("scene").map(index).transpose()?.unwrap_or(0);
    let scene = list(root, "scenes").get(chosen).ok_or("missing default scene")?;
    let nodes = list(root, "nodes");
    check(nodes.len() <= MAX_NODES, "too many glTF nodes")?;
    let mut used = vec![false; nodes.len()];
    let mut stack = Vec::new();
    for n in list(scene, "nodes") {
        stack.push((index(n)?, 2));
    }
    let mut count = 0;
    while let Some((n, d)) = stack.pop() {
        check(d <= DEPTH, "model hierarchy too deep")?;
        let node = nodes.get(n).ok_or("invalid glTF node")?;
        check(!used[n], "cyclic or repeated node in selected scene")?;
        used[n] = true;
        count += 1;
        if let Some(m) = node.get("mesh") {
            let mesh = list(root, "meshes").get(index(m)?).ok_or("invalid mesh")?;
            let primitives = list(mesh, "primitives");
            check(!primitives.is_empty(), "mesh has no primitives")?;
            if primitives.len() > 1 {
                count += primitives.len()
            }
            check(
                node.get("extensions")
                    .and_then(|e| e.get("EXT_mesh_gpu_instancing"))
                    .is_none(),
                "instanced glTF is unsupported",
            )?;
        }
        check(count < MAX_NODES, "too many scene objects")?;
        for c in list(node, "children") {
            stack.push((index(c)?, d + 1))
        }
    }
    for (n, _) in nodes.iter().zip(&used).filter(|(_, u)| **u) {
        if let Some(s) = n.get("skin") {
            let skin = list(root, "skins").get(index(s)?).ok_or("missing skin")?;
            let joints = list(skin, "joints");
            check((1..=128).contains(&joints.len()), "expected 1..128 joints")?;
            for j in joints {
                check(used.get(index(j)?) == Some(&true), "joint outside default scene")?;
            }
            if let Some(a) = skin.get("inverseBindMatrices") {
                let v = list(root, "accessors")
                    .get(index(a)?)
                    .ok_or("missing inverse bind matrices")?;
                check(
                    field(v, "count")? == joints.len() && v.get("type").and_then(Value::as_str) == Some("MAT4"),
                    "invalid inverse bind matrices",
                )?;
            }
        }
    }
    let scene = scene.clone();
    let obj = root.as_object_mut().ok_or("expected glTF object")?;
    obj.insert("scenes".into(), Value::Array(vec![scene]));
    obj.insert("scene".into(), Value::Number(0.));
    if let Some(Value::Array(animations)) = obj.get_mut("animations") {
        let mut tracks = 0;
        for animation in animations.iter_mut() {
            let samplers = list(animation, "samplers").len();
            let Some(Value::Array(channels)) = animation.as_object_mut().and_then(|a| a.get_mut("channels"))
            else {
                return Err("missing animation channels".into());
            };
            let mut keep = Vec::new();
            for channel in std::mem::take(channels) {
                let target = channel.get("target").ok_or("missing animation target")?;
                let n = field(target, "node")?;
                if !*used.get(n).ok_or("invalid animation target")? {
                    continue;
                }
                check(field(&channel, "sampler")? < samplers, "missing animation sampler")?;
                check(
                    matches!(
                        target.get("path").and_then(Value::as_str),
                        Some("rotation" | "translation" | "scale")
                    ),
                    "unsupported animation path",
                )?;
                keep.push(channel);
            }
            tracks += keep.len();
            check(tracks <= 32768, "too many animation tracks")?;
            *channels = keep;
        }
        animations.retain(|a| !list(a, "channels").is_empty());
        check(animations.len() <= 256, "too many animation clips")?;
    }
    source.reserve(4096 * count)?;
    arrays(root, source)
}

pub(super) fn buffers(doc: &Document) -> Result<()> {
    let buffers = list(&doc.root, "buffers");
    for (i, b) in buffers.iter().enumerate() {
        if b.get("extensions")
            .and_then(|v| v.get("EXT_meshopt_compression"))
            .and_then(|v| v.get("fallback"))
            .and_then(Value::as_bool)
            == Some(true)
        {
            continue;
        }
        let declared = field(b, "byteLength")?;
        check(
            declared > 0 && doc.buffer(i).map_err(|_| format!("missing buffer {i}"))?.len() >= declared,
            "short glTF buffer",
        )?;
    }
    let validate = |v: &Value| -> Result<()> {
        let b = buffers.get(field(v, "buffer")?).ok_or("invalid buffer index")?;
        let offset = v.get("byteOffset").map(index).transpose()?.unwrap_or(0);
        let length = field(v, "byteLength")?;
        check(
            length > 0 && offset + length <= field(b, "byteLength")?,
            "buffer view out of bounds",
        )
    };
    for view in list(&doc.root, "bufferViews") {
        validate(view)?;
        if let Some(m) = view.get("extensions").and_then(|e| e.get("EXT_meshopt_compression")) {
            validate(m)?
        }
    }
    Ok(())
}

fn arrays(root: &Value, source: &mut impl Source) -> Result<()> {
    let accessors = list(root, "accessors");
    let views = list(root, "bufferViews");
    let mut scratch = 0usize;
    let mut add = |n: usize| -> Result<()> {
        scratch = scratch
            .checked_add(n)
            .filter(|&n| n <= 1 << 30)
            .ok_or("excessive glTF data")?;
        Ok(())
    };
    for v in views {
        if let Some(stride) = v.get("byteStride") {
            let n = index(stride)?;
            check((4..=252).contains(&n) && n.is_multiple_of(4), "invalid buffer stride")?;
        }
        if let Some(m) = v.get("extensions").and_then(|e| e.get("EXT_meshopt_compression")) {
            let stride = field(m, "byteStride")?;
            let count = field(m, "count")?;
            check(
                (1..=256).contains(&stride) && count <= MAX_INDICES,
                "invalid meshopt dimensions",
            )?;
            add(count * stride)?;
        }
    }
    for a in accessors {
        let n = field(a, "count")?;
        check((1..=MAX_INDICES).contains(&n), "accessor exceeds 3000000 elements")?;
        if let Some(view) = a.get("bufferView") {
            let v = views.get(index(view)?).ok_or("missing accessor view")?;
            let offset = a.get("byteOffset").map(index).transpose()?.unwrap_or(0);
            check(offset < field(v, "byteLength")?, "accessor starts outside buffer view")?;
        }
        if let Some(sparse) = a.get("sparse") {
            check((1..=n).contains(&field(sparse, "count")?), "invalid sparse accessor")?;
            for key in ["indices", "values"] {
                let v = sparse.get(key).ok_or("missing sparse accessor data")?;
                check(field(v, "bufferView")? < views.len(), "missing sparse buffer view")?;
                v.get("byteOffset").map(index).transpose()?;
            }
        }
    }
    let count = |id: &Value| field(accessors.get(index(id)?).ok_or("missing accessor")?, "count");
    let mut primitives = 0;
    for mesh in list(root, "meshes") {
        for p in list(mesh, "primitives") {
            primitives += 1;
            check(primitives <= MAX_NODES, "too many mesh primitives")?;
            check(list(p, "targets").is_empty(), "morph targets are unsupported")?;
            if let Some(m) = p.get("material") {
                check(index(m)? < list(root, "materials").len(), "invalid material")?
            }
            let attrs = p
                .get("attributes")
                .and_then(Value::as_object)
                .ok_or("missing attributes")?;
            let n = count(attrs.get("POSITION").ok_or("missing POSITION")?)?;
            check(n <= MAX_VERTICES, "geometry exceeds 1000000 vertices")?;
            for a in attrs.values() {
                check(count(a)? == n, "mismatched vertex attributes")?
            }
            let idx = if let Some(id) = p.get("indices") {
                let size = count(id)?;
                let a = &accessors[index(id)?];
                check(
                    a.get("type").and_then(Value::as_str) == Some("SCALAR")
                        && matches!(field(a, "componentType")?, 5121 | 5123 | 5125)
                        && a.get("normalized").and_then(Value::as_bool) != Some(true),
                    "invalid index accessor",
                )?;
                size
            } else {
                n
            };
            let triangles = match p.get("mode").map(index).transpose()?.unwrap_or(4) {
                4 => idx,
                5 | 6 => idx.saturating_sub(2) * 3,
                _ => return Err("expected triangle primitives".into()),
            };
            check(
                triangles > 0 && triangles.is_multiple_of(3) && triangles <= MAX_INDICES,
                "invalid triangle count",
            )?;
            add(n * (128 + attrs.len() * 64) + triangles * 12)?;
        }
    }
    for a in list(root, "animations") {
        for ch in list(a, "channels") {
            let s = &list(a, "samplers")[field(ch, "sampler")?];
            let input = accessors.get(field(s, "input")?).ok_or("missing keyframe times")?;
            let output = accessors.get(field(s, "output")?).ok_or("missing keyframe values")?;
            let cubic = match s.get("interpolation").and_then(Value::as_str) {
                None | Some("LINEAR" | "STEP") => false,
                Some("CUBICSPLINE") => true,
                _ => return Err("invalid animation interpolation".into()),
            };
            let shape = if ch.get("target").and_then(|t| t.get("path")).and_then(Value::as_str) == Some("rotation")
            {
                "VEC4"
            } else {
                "VEC3"
            };
            let keys = field(input, "count")?;
            let values = field(output, "count")?;
            check(
                input.get("type").and_then(Value::as_str) == Some("SCALAR")
                    && field(input, "componentType")? == 5126
                    && output.get("type").and_then(Value::as_str) == Some(shape)
                    && values == keys * if cubic { 3 } else { 1 },
                "invalid animation keyframes",
            )?;
            add(8192 + (keys + values) * 64)?;
        }
    }
    check(
        list(root, "images").len() <= 1024
            && list(root, "textures").len() <= 1024
            && list(root, "skins").len() <= 1024
            && list(root, "materials").len() <= MAX_NODES,
        "excessive glTF resources",
    )?;
    for mat in list(root, "materials") {
        for (m, keys) in [
            (Some(mat), &["normalTexture", "emissiveTexture", "occlusionTexture"][..]),
            (
                mat.get("pbrMetallicRoughness"),
                &["baseColorTexture", "metallicRoughnessTexture"][..],
            ),
        ] {
            for key in keys {
                let Some(info) = m.and_then(|v| v.get(key)) else {
                    continue;
                };
                let texture = list(root, "textures")
                    .get(field(info, "index")?)
                    .ok_or("invalid texture index")?;
                check(
                    field(texture, "source")? < list(root, "images").len(),
                    "invalid texture source",
                )?;
                if let Some(s) = texture.get("sampler") {
                    check(index(s)? < list(root, "samplers").len(), "invalid sampler")?
                }
            }
        }
    }
    for image in list(root, "images") {
        if let Some(view) = image.get("bufferView") {
            add(field(
                views.get(index(view)?).ok_or("missing image buffer view")?,
                "byteLength",
            )?)?;
        }
    }
    source.reserve(scratch)
}
