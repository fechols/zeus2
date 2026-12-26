//! A render pipeline's description, whole and free of the program that
//! gave it: its shader modules by the hash of their source in place of
//! handles, everything else as `webgpu.h` numbers it. One is what a
//! cartridge's pipeline list holds, so that the pipeline can be made before
//! the cartridge starts; its bytes' hash is what a pipeline made during
//! play is looked for by.
//!
//! The label is left out: two descriptions that differ only in it are one
//! pipeline.
//!
//! A pipeline given a layout of its own (`wgpuDeviceCreatePipelineLayout`)
//! has that layout in its description, binding for binding, since the
//! layout's handle means nothing before the cartridge starts. One with the
//! layout its shaders imply has none, and its bytes are of the first form.

use crate::R;

#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Buffer {
    pub step_mode: u32,
    pub stride: u64,
    /// Each attribute's format, offset and shader location.
    pub attributes: Vec<(u32, u64, u32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(crate) struct DepthStencil {
    pub format: u32,
    pub depth_write: u32,
    pub depth_compare: u32,
    /// Compare, fail, depth fail and pass, for the front then the back.
    pub faces: [[u32; 4]; 2],
    pub read_mask: u32,
    pub write_mask: u32,
    pub bias: i32,
    pub slope_scale: f32,
    pub clamp: f32,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Target {
    pub format: u32,
    /// Operation, source and destination factors, for colour then alpha.
    pub blend: Option<[[u32; 3]; 2]>,
    pub write_mask: u64,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Fragment {
    pub module: u64,
    pub entry: Option<String>,
    pub targets: Vec<Target>,
}

/// A binding of a bind group layout, as `webgpu.h` numbers it
/// (`WGPUBindGroupLayoutEntry`).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(crate) struct Binding {
    pub binding: u32,
    pub visibility: u64,
    pub array_size: u32,
    /// A buffer's type and whether its offset is dynamic, and its least size.
    pub buffer: [u32; 2],
    pub min_size: u64,
    pub sampler: u32,
    /// A texture's sample type, view dimension and whether it is multisampled.
    pub texture: [u32; 3],
    /// A storage texture's access, format and view dimension.
    pub storage: [u32; 3],
}

/// A pipeline layout: each group's bindings (none for a group left out)
/// and the bytes of immediate data.
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Layout {
    pub groups: Vec<Option<Vec<Binding>>>,
    pub immediate_size: u32,
}

impl Layout {
    fn put(&self, o: &mut Out) {
        o.u32(self.immediate_size);
        o.u32(self.groups.len() as u32);
        for group in &self.groups {
            let Some(bindings) = group else {
                o.u32(u32::MAX);
                continue;
            };
            o.u32(bindings.len() as u32);
            for b in bindings {
                o.u32(b.binding);
                o.u64(b.visibility);
                o.u64(b.min_size);
                for v in [b.array_size].into_iter().chain(b.buffer).chain([b.sampler]).chain(b.texture).chain(b.storage) {
                    o.u32(v);
                }
            }
        }
    }

    fn take(i: &mut In) -> R<Layout> {
        let mut l = Layout { immediate_size: i.u32()?, groups: Vec::new() };
        for _ in 0..i.count()? {
            let n = i.u32()?;
            if n == u32::MAX {
                l.groups.push(None);
                continue;
            }
            // (WebGPU's own limit on a group's bindings.)
            if n > 1000 {
                return Err("a pipeline's description is not one".into());
            }
            let mut bindings = Vec::new();
            for _ in 0..n {
                let mut b = Binding { binding: i.u32()?, visibility: i.u64()?, min_size: i.u64()?, array_size: i.u32()?, ..Default::default() };
                for v in b.buffer.iter_mut() {
                    *v = i.u32()?;
                }
                b.sampler = i.u32()?;
                for v in b.texture.iter_mut().chain(b.storage.iter_mut()) {
                    *v = i.u32()?;
                }
                bindings.push(b);
            }
            l.groups.push(Some(bindings));
        }
        Ok(l)
    }
}

#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Recipe {
    /// The layout the program gave it; none, the one its shaders imply.
    pub layout: Option<Layout>,
    pub vertex: u64,
    pub vertex_entry: Option<String>,
    pub buffers: Vec<Buffer>,
    /// Topology, strip index format, front face, cull mode, unclipped depth.
    pub primitive: [u32; 5],
    pub depth_stencil: Option<DepthStencil>,
    /// Count, mask, alpha to coverage.
    pub multisample: [u32; 3],
    pub fragment: Option<Fragment>,
}

/// What a recipe's bytes begin with: the form's number, another when the
/// form changes (lists of another are not read).
const FORM: u32 = 1;
/// And a compute pipeline's.
const FORM_COMPUTE: u32 = 2;
/// The same two with a layout after them.
const FORM_LAYOUT: u32 = 3;
const FORM_COMPUTE_LAYOUT: u32 = 4;

/// A compute pipeline's description: its module and entry point.
#[derive(Clone, Debug, PartialEq, Default)]
pub(crate) struct Compute {
    pub layout: Option<Layout>,
    pub module: u64,
    pub entry: Option<String>,
}

impl Compute {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut o = Out(Vec::new());
        o.u32(if self.layout.is_some() { FORM_COMPUTE_LAYOUT } else { FORM_COMPUTE });
        o.u64(self.module);
        o.string(&self.entry);
        if let Some(l) = &self.layout {
            l.put(&mut o);
        }
        o.0
    }

    pub fn from_bytes(bytes: &[u8]) -> R<Compute> {
        let mut i = In(bytes);
        let form = i.u32()?;
        if form != FORM_COMPUTE && form != FORM_COMPUTE_LAYOUT {
            return Err("a compute pipeline's description of another form".into());
        }
        let mut c = Compute { layout: None, module: i.u64()?, entry: i.string()? };
        if form == FORM_COMPUTE_LAYOUT {
            c.layout = Some(Layout::take(&mut i)?);
        }
        if !i.0.is_empty() {
            return Err("a pipeline's description with more after it".into());
        }
        Ok(c)
    }
}

/// True of the bytes of a compute pipeline's description.
pub fn is_compute(bytes: &[u8]) -> bool {
    [FORM_COMPUTE, FORM_COMPUTE_LAYOUT].iter().any(|f| bytes.get(..4) == Some(&f.to_le_bytes()))
}

struct Out(Vec<u8>);

impl Out {
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn string(&mut self, s: &Option<String>) {
        match s {
            None => self.u32(u32::MAX),
            Some(s) => {
                self.u32(s.len() as u32);
                self.0.extend_from_slice(s.as_bytes());
                self.0.resize(self.0.len().next_multiple_of(4), 0);
            }
        }
    }
}

struct In<'a>(&'a [u8]);

impl In<'_> {
    fn take(&mut self, n: usize) -> R<&[u8]> {
        let padded = n.checked_next_multiple_of(4).filter(|&p| p <= self.0.len()).ok_or("a pipeline's description is cut short")?;
        let (got, rest) = self.0.split_at(padded);
        self.0 = rest;
        Ok(&got[..n])
    }
    fn u32(&mut self) -> R<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn u64(&mut self) -> R<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn count(&mut self) -> R<usize> {
        // (No list in a pipeline is long: a wrong count stops here, not at
        // an allocation.)
        Ok(self.u32().ok().filter(|&n| n <= 64).ok_or("a pipeline's description is not one")? as usize)
    }
    fn string(&mut self) -> R<Option<String>> {
        match self.u32()? {
            u32::MAX => Ok(None),
            n => Ok(Some(String::from_utf8_lossy(self.take(n as usize)?).into_owned())),
        }
    }
}

impl Recipe {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut o = Out(Vec::new());
        o.u32(if self.layout.is_some() { FORM_LAYOUT } else { FORM });
        o.u64(self.vertex);
        o.string(&self.vertex_entry);
        o.u32(self.buffers.len() as u32);
        for b in &self.buffers {
            o.u32(b.step_mode);
            o.u64(b.stride);
            o.u32(b.attributes.len() as u32);
            for &(format, offset, location) in &b.attributes {
                o.u32(format);
                o.u64(offset);
                o.u32(location);
            }
        }
        self.primitive.iter().for_each(|&v| o.u32(v));
        o.u32(self.depth_stencil.is_some() as u32);
        if let Some(d) = &self.depth_stencil {
            for v in [d.format, d.depth_write, d.depth_compare].into_iter().chain(d.faces.into_iter().flatten()).chain([
                d.read_mask,
                d.write_mask,
                d.bias as u32,
                d.slope_scale.to_bits(),
                d.clamp.to_bits(),
            ]) {
                o.u32(v);
            }
        }
        self.multisample.iter().for_each(|&v| o.u32(v));
        o.u32(self.fragment.is_some() as u32);
        if let Some(f) = &self.fragment {
            o.u64(f.module);
            o.string(&f.entry);
            o.u32(f.targets.len() as u32);
            for t in &f.targets {
                o.u32(t.format);
                o.u64(t.write_mask);
                o.u32(t.blend.is_some() as u32);
                t.blend.iter().flatten().flatten().for_each(|&v| o.u32(v));
            }
        }
        if let Some(l) = &self.layout {
            l.put(&mut o);
        }
        o.0
    }

    pub fn from_bytes(bytes: &[u8]) -> R<Recipe> {
        let mut i = In(bytes);
        let form = i.u32()?;
        if form != FORM && form != FORM_LAYOUT {
            return Err("a pipeline's description of another form".into());
        }
        let mut r = Recipe { vertex: i.u64()?, vertex_entry: i.string()?, ..Default::default() };
        for _ in 0..i.count()? {
            let mut b = Buffer { step_mode: i.u32()?, stride: i.u64()?, attributes: Vec::new() };
            for _ in 0..i.count()? {
                b.attributes.push((i.u32()?, i.u64()?, i.u32()?));
            }
            r.buffers.push(b);
        }
        for v in &mut r.primitive {
            *v = i.u32()?;
        }
        if i.u32()? != 0 {
            let mut d = DepthStencil { format: i.u32()?, depth_write: i.u32()?, depth_compare: i.u32()?, ..Default::default() };
            for v in d.faces.iter_mut().flatten() {
                *v = i.u32()?;
            }
            (d.read_mask, d.write_mask, d.bias) = (i.u32()?, i.u32()?, i.u32()? as i32);
            (d.slope_scale, d.clamp) = (f32::from_bits(i.u32()?), f32::from_bits(i.u32()?));
            r.depth_stencil = Some(d);
        }
        for v in &mut r.multisample {
            *v = i.u32()?;
        }
        if i.u32()? != 0 {
            let mut f = Fragment { module: i.u64()?, entry: i.string()?, targets: Vec::new() };
            for _ in 0..i.count()? {
                let mut t = Target { format: i.u32()?, write_mask: i.u64()?, blend: None };
                if i.u32()? != 0 {
                    let mut blend = [[0; 3]; 2];
                    for v in blend.iter_mut().flatten() {
                        *v = i.u32()?;
                    }
                    t.blend = Some(blend);
                }
                f.targets.push(t);
            }
            r.fragment = Some(f);
        }
        if form == FORM_LAYOUT {
            r.layout = Some(Layout::take(&mut i)?);
        }
        if !i.0.is_empty() {
            return Err("a pipeline's description with more after it".into());
        }
        Ok(r)
    }
}

/// What a list of pipelines begins with ("ZPL" and the list's form).
const LIST: u32 = u32::from_le_bytes(*b"ZPL1");

/// A list of recipes' bytes, as a cartridge or a file holds it.
pub fn list_to_bytes<'a>(recipes: impl Iterator<Item = &'a Vec<u8>>) -> Vec<u8> {
    let mut o = Out(Vec::new());
    o.u32(LIST);
    o.u32(0);
    let mut count = 0u32;
    for r in recipes {
        o.u32(r.len() as u32);
        o.0.extend_from_slice(r);
        o.0.resize(o.0.len().next_multiple_of(4), 0);
        count += 1;
    }
    o.0[4..8].copy_from_slice(&count.to_le_bytes());
    o.0
}

/// The recipes' bytes in a list. Nothing of one that is not a list (an
/// empty file, or a list of a form this program does not write).
pub fn list_from_bytes(bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut i = In(bytes);
    let mut out = Vec::new();
    if i.u32() != Ok(LIST) {
        return out;
    }
    for _ in 0..i.u32().unwrap_or(0) {
        let Ok(len) = i.u32() else { break };
        let Ok(r) = i.take(len as usize) else { break };
        out.push(r.to_vec());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recipe_is_its_bytes() {
        let layout = Layout {
            groups: vec![
                Some(vec![
                    Binding { binding: 0, visibility: 3, buffer: [2, 0], min_size: 64, ..Default::default() },
                    Binding { binding: 4, visibility: 2, texture: [2, 2, 0], ..Default::default() },
                ]),
                None,
                Some(vec![]),
            ],
            immediate_size: 16,
        };
        let r = Recipe {
            layout: Some(layout.clone()),
            vertex: 0x1122_3344_5566_7788,
            vertex_entry: Some("main".into()),
            buffers: vec![Buffer { step_mode: 1, stride: 20, attributes: vec![(28, 0, 0), (30, 8, 1)] }, Buffer::default()],
            primitive: [4, 0, 1, 1, 0],
            depth_stencil: Some(DepthStencil { format: 0x2A, depth_write: 2, depth_compare: 2, bias: -3, slope_scale: 1.5, ..Default::default() }),
            multisample: [4, u32::MAX, 0],
            fragment: Some(Fragment {
                module: 9,
                entry: None,
                targets: vec![Target { format: 0x16, blend: Some([[1, 5, 6], [1, 2, 6]]), write_mask: 15 }, Target::default()],
            }),
        };
        let bytes = r.to_bytes();
        assert_eq!(Recipe::from_bytes(&bytes).unwrap(), r);
        assert_eq!(bytes.len() % 4, 0);
        // Cut anywhere, it is refused and nothing is read past its end.
        for cut in 0..bytes.len() {
            assert!(Recipe::from_bytes(&bytes[..cut]).is_err(), "cut at {cut}");
        }
        // Without a layout its bytes are the first form's, as lists written
        // before there were layouts have them.
        let plain = Recipe { layout: None, ..r.clone() };
        assert_eq!(&plain.to_bytes()[..4], &1u32.to_le_bytes());
        assert_eq!(Recipe::from_bytes(&plain.to_bytes()).unwrap(), plain);
        let kernel = Compute { layout: None, module: 7, entry: Some("main".into()) };
        assert_eq!(Compute::from_bytes(&kernel.to_bytes()).unwrap(), kernel);
        let laid = Compute { layout: Some(layout), ..kernel.clone() };
        assert_eq!(Compute::from_bytes(&laid.to_bytes()).unwrap(), laid);
        assert!(is_compute(&laid.to_bytes()) && Recipe::from_bytes(&laid.to_bytes()).is_err());
        assert!(is_compute(&kernel.to_bytes()) && !is_compute(&bytes));
        assert!(Recipe::from_bytes(&kernel.to_bytes()).is_err() && Compute::from_bytes(&bytes).is_err());
        let simple = Recipe::default().to_bytes();
        let list = list_to_bytes([&bytes, &simple].into_iter());
        assert_eq!(list_from_bytes(&list), [bytes, simple]);
        assert!(list_from_bytes(&list[..list.len() - 4]).len() == 1);
        assert!(list_from_bytes(b"").is_empty());
    }
}
