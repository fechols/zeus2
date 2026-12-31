//! Transient, word-aligned transfer to the V8 adapter. Only the player writes
//! these records. They are never accepted as cartridge files or GPU commands.
use super::*;
use bytemuck::cast_slice;

fn transfer(mut write: impl FnMut(&[u8]), model: Option<&Model>, images: &[Image]) {
    macro_rules! words {
        ($($x:expr),+) => {write(cast_slice(&[$($x as u32),+]))};
    }
    macro_rules! name {
        ($s:expr) => {{
            let s = $s.as_bytes();
            words!(s.len());
            write(s);
            write(&[0; 3][..(4 - s.len() % 4) % 4]);
        }};
    }
    words!(images.len());
    for i in images {
        let s = i.sampling;
        let [x, y] = s.wrap;
        words!(
            i.width,
            i.height,
            i.srgb,
            x,
            y,
            s.linear_mag,
            s.linear_min,
            s.linear_mip.map_or(0, |v| u32::from(v) + 1),
            i.pixels.len()
        );
        write(&i.pixels);
    }
    let Some(m) = model else { return };
    words!(m.geometry.len());
    for g in &m.geometry {
        words!(g.attributes, g.vertices.len(), g.indices.len());
        write(cast_slice(&g.vertices));
        write(cast_slice(&g.indices));
    }
    words!(m.materials.len());
    for (index, mat) in m.materials.iter().enumerate() {
        name!(m.material_names.get(index).map_or("", String::as_str));
        write(cast_slice(&mat.color));
        write(cast_slice(&mat.emissive));
        write(cast_slice(&[
            mat.metalness,
            mat.roughness,
            mat.cutoff,
            mat.normal_scale,
            mat.ao_intensity,
        ]));
        words!(mat.basic, mat.transparent, mat.double_sided);
        write(cast_slice(&mat.maps));
    }
    words!(m.nodes.len());
    for n in &m.nodes {
        name!(n.name);
        words!(n.kind, n.parent, n.geometry, n.material, n.skin);
        write(cast_slice(&n.transform));
    }
    words!(m.skins.len());
    for skin in &m.skins {
        words!(skin.bones.len());
        for (id, bind) in &skin.bones {
            words!(*id);
            write(cast_slice(bind));
        }
    }
    words!(m.clips.len());
    for clip in &m.clips {
        name!(clip.name);
        words!(clip.tracks.len());
        for t in &clip.tracks {
            words!(t.node, t.channel, t.interpolation, t.times.len(), t.values.len());
            write(cast_slice(&t.times));
            write(cast_slice(&t.values));
        }
    }
}

fn pack(m: Option<&Model>, images: &[Image], mut reserve: impl FnMut(usize) -> bool) -> Option<Vec<u8>> {
    let mut n = 0usize;
    transfer(|b| n = n.saturating_add(b.len()), m, images);
    if n > (1 << 30) || !reserve(n) {
        return None;
    }
    let mut data = Vec::new();
    data.try_reserve_exact(n).ok()?;
    transfer(|b| data.extend_from_slice(b), m, images);
    Some(data)
}

impl Model {
    pub fn js_data(&self, reserve: impl FnMut(usize) -> bool) -> Option<Vec<u8>> {
        pack(Some(self), &self.images, reserve)
    }
}
impl Image {
    pub fn js_data(&self, reserve: impl FnMut(usize) -> bool) -> Option<Vec<u8>> {
        pack(None, std::slice::from_ref(self), reserve)
    }
}
