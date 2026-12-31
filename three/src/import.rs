//! Import glTF from bytes with no filesystem or network access.
use super::*;
use std::collections::HashMap;
use threers::{core::ObjectArena, loaders::gltf_parser::*, math::Matrix4};

mod image;
mod limits;

/// A load owns its reservations through upload. Sidecars are resolved by the
/// cartridge, never by passing filenames to an operating system loader.
pub trait Source {
    fn reserve(&mut self, bytes: usize) -> Result<()>;
    fn read(&mut self, uri: &str) -> Result<Vec<u8>>;
}

pub fn texture(bytes: &[u8], source: &mut impl Source, srgb: bool) -> Result<Image> {
    let (width, height, pixels) = image::decode(bytes, source)?;
    let mut image = Image {
        width,
        height,
        pixels,
        srgb,
        sampling: Sampling::default(),
    };
    image.make_mips();
    Ok(image)
}

pub fn load(bytes: &[u8], source: &mut impl Source) -> Result<Model> {
    limits::container(bytes, source)?;
    let mut doc = Document::from_bytes(bytes).map_err(|e| e.to_string())?;
    limits::select_scene(&mut doc.root, source)?;
    if let Some(required) = doc.root.get("extensionsRequired").and_then(|v| v.as_array()) {
        for ext in required {
            let name = ext.as_str().ok_or("invalid extension name")?;
            if !matches!(
                name,
                "KHR_materials_unlit" | "KHR_mesh_quantization" | "EXT_meshopt_compression"
            ) {
                return Err(format!("unsupported required glTF extension {name}"));
            }
        }
    }
    for (i, uri) in doc.external_buffers() {
        doc.set_buffer(i, source.read(&uri)?)
    }
    limits::buffers(&doc)?;
    let mut p = GltfParser::new(
        doc,
        GltfOptions {
            refuse_unknown_required: true,
            ..Default::default()
        },
    )
    .map_err(|e| e.to_string())?;
    loop {
        let images = p.pending_images().map_err(|e| e.to_string())?;
        if images.is_empty() {
            break;
        }
        for image in images {
            let bytes = match image.source.bytes {
                Some(b) => b,
                None => source.read(&image.source.uri.ok_or("missing image URI")?)?,
            };
            let (w, h, rgba) = image::decode(&bytes, source).map_err(|e| format!("image {}: {e}", image.index))?;
            p.set_image_rgba(image.index, w, h, rgba);
        }
    }
    let mut arena = ObjectArena::new();
    p.parse(&mut arena).map_err(|e| e.to_string())?;
    let mut out = Model::default();
    let mut mapping = HashMap::new();
    let mut stack = vec![(p.default_scene().ok_or("glTF needs a scene")?, NONE)];
    while let Some((i, parent)) = stack.pop() {
        let o = &p.objects[i];
        let id = out.nodes.len() as u32;
        check(
            (id as usize) < MAX_NODES && mapping.insert(i, id).is_none(),
            "too many nodes or cyclic graph",
        )?;
        let node = arena.get(o.id).ok_or("unresolved node")?;
        check(
            o.instances.is_none() && (o.geometry.is_none() || o.ty.is_mesh()),
            "only triangle meshes are supported",
        )?;
        out.nodes.push(Node {
            kind: match o.ty {
                ObjectType::Group => 2,
                ObjectType::Mesh => 3,
                ObjectType::Bone => 11,
                ObjectType::SkinnedMesh => 12,
                _ => 13,
            },
            name: node.name.clone(),
            parent,
            transform: Matrix4::compose(node.position, node.quaternion, node.scale).elements,
            geometry: o.geometry.map_or(NONE, |n| n as u32),
            material: o.material.map_or(NONE, |n| n as u32),
            skin: o.skeleton.map_or(NONE, |n| n as u32),
        });
        for &child in node.children.iter().rev() {
            stack.push((p.object_index(child).ok_or("missing child")?, id));
        }
    }
    for g in &p.geometries {
        check(g.get().morph_attributes.is_empty(), "morph targets are unsupported")?;
        out.geometry.push(Geometry::from_buffer(g.get())?);
    }
    for t in &p.textures {
        check(
            t.channel == 0 && t.offset == [0.; 2] && t.repeat == [1.; 2] && t.rotation == 0.,
            "expected untransformed TEXCOORD_0",
        )?;
        let ImageData::Rgba { width, height, data } = &t.image_data else {
            return Err("expected PNG or JPEG texture".into());
        };
        source.reserve(data.len() * 2)?;
        let mut image = Image {
            sampling: image::sampling(t)?,
            width: *width,
            height: *height,
            srgb: t.srgb,
            pixels: data.as_ref().clone(),
        };
        image.make_mips();
        out.images.push(image);
    }
    for m in &p.materials {
        let n = |key, default| m.num(key).unwrap_or(default) as f32;
        let [r, g, b] = m.color("color").map_or([1.; 3], |c| c.to_array());
        check(m.name.len() <= 1024 && !m.name.contains('\0'), "bad material name")?;
        out.material_names.push(m.name.clone());
        out.materials.push(Material {
            color: [r, g, b, n("opacity", 1.)],
            emissive: m
                .color("emissive")
                .map_or([0.; 3], |c| c.to_array())
                .map(|v| v * n("emissiveIntensity", 1.)),
            metalness: n("metalness", 1.),
            roughness: n("roughness", 1.),
            cutoff: n("alphaTest", 0.),
            normal_scale: m.gltf_normal_scale.unwrap_or(1.),
            ao_intensity: n("aoMapIntensity", 1.),
            basic: m.ty == MaterialType::MeshBasicMaterial,
            transparent: m.bool("transparent").unwrap_or(false),
            double_sided: n("side", 0.) == 2.,
            maps: [
                "map",
                "normalMap",
                "roughnessMap",
                "metalnessMap",
                "emissiveMap",
                "aoMap",
            ]
            .map(|key| m.texture(key).map_or(NONE, |i| i as u32)),
        });
    }
    for s in &p.skeletons {
        let mut bones = Vec::new();
        for (i, inverse) in s.bones.iter().zip(&s.inverses) {
            bones.push((*mapping.get(i).ok_or("joint outside default scene")?, *inverse));
        }
        out.skins.push(Skin { bones });
    }
    for i in p.animations.iter().flatten() {
        let c = &p.clips[*i];
        let mut tracks = Vec::new();
        for t in &c.tracks {
            let channel = match t.path.as_str() {
                "translation" => 0,
                "rotation" => 1,
                "scale" => 2,
                _ => return Err(format!("unsupported animation path {}", t.path)),
            };
            let interpolation = match t.interpolation {
                TrackInterpolation::Linear => 0,
                TrackInterpolation::Step => 1,
                TrackInterpolation::CubicSpline => 2,
            };
            tracks.push(Track {
                node: *mapping.get(&t.target).ok_or("track outside default scene")?,
                channel,
                interpolation,
                times: t.times.as_ref().clone(),
                values: t.values.as_ref().clone(),
            });
        }
        out.clips.push(Clip {
            name: c.name.clone(),
            tracks,
        })
    }
    check(
        out.nodes.iter().any(|n| n.geometry != NONE),
        "default scene has no renderable meshes",
    )?;
    out.check()?;
    Ok(out)
}
