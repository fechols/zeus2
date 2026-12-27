//! A cartridge's shader modules: SPIR-V 1.6, which goes to the host's
//! driver through wgpu's passthrough after binding remapping. The engine
//! checks that the module fits the console's profile, that each binding an entry point uses
//! is in the pipeline's layout as the kind the shader declares, that a
//! vertex shader's inputs have attributes, and that a compute shader's
//! workgroup is within the device's limits. Validation does not check
//! dynamic indices and texel coordinates out of
//! range, a fragment shader's outputs against the pass's targets.
//!
//! One thing is changed in the words: binding numbers. wgpu's Vulkan
//! numbers a bind group layout's entries from 0 in the order of their
//! binding numbers, so each `Binding` decoration is given its entry's
//! place, per pipeline layout (a module is made for each numbering it is
//! used with, which is one for nearly every module).
//!
//! A pipeline with no layout of its own has the one its shaders imply
//! (`implied`), read from the same words.

use crate::abi::enums::buffer_binding_type as buffer;
use crate::recipe;
use crate::spirv::{self, Bound, Entry, Kind};
pub use crate::spirv::Stage;
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Mutex;

type R<T> = Result<T, String>;

pub struct Shader {
    words: Vec<u32>,
    bound: Vec<Bound>,
    entries: Vec<Entry>,
    /// A module for each numbering of its bindings.
    made: Mutex<HashMap<Vec<u32>, wgpu::ShaderModule>>,
}

fn layout_kind(b: &recipe::Binding) -> Kind {
    if b.buffer[0] != 0 {
        if b.buffer[0] == buffer::STORAGE || b.buffer[0] == buffer::READ_ONLY_STORAGE { Kind::Storage } else { Kind::Uniform }
    } else if b.sampler != 0 {
        Kind::Sampler
    } else if b.texture[0] != 0 {
        Kind::Texture
    } else {
        Kind::StorageTexture
    }
}

/// What of a texture's or a sampler's shape a layout's entry has otherwise
/// than the shader, if anything. (Only what the shader itself says: a
/// float texture may be given filterable or not, and as a depth.)
///
/// `compares` is whether the words say if it is compared against a depth:
/// they do not of what is given to a function.
fn shape_differs(shader: &recipe::Binding, layout: &recipe::Binding, compares: bool) -> Option<&'static str> {
    use crate::abi::enums::{sampler_binding_type as sampler, texture_sample_type as sample, texture_view_dimension as dimension};
    let plane = |d: u32| if d == dimension::UNDEFINED { dimension::_2D } else { d };
    let class = |t: u32| if t == sample::SINT || t == sample::UINT { t } else { sample::FLOAT };
    if shader.texture[0] != 0 {
        let (s, l) = (shader.texture, layout.texture);
        if plane(s[1]) != plane(l[1]) {
            return Some("the texture's dimension");
        }
        if (s[2] != 0) != (l[2] != 0) {
            return Some("whether the texture is multisampled");
        }
        if class(s[0]) != class(l[0]) || compares && s[0] == sample::DEPTH && l[0] != sample::DEPTH {
            return Some("the texture's sample type");
        }
    } else if shader.storage[0] != 0 {
        // (A format WebGPU has not is no layout's.)
        if shader.storage[1] == 0 || shader.storage[1] != layout.storage[1] {
            return Some("the storage texture's format");
        }
        if plane(shader.storage[2]) != plane(layout.storage[2]) {
            return Some("the storage texture's dimension");
        }
    } else if compares && shader.sampler != 0 && (shader.sampler == sampler::COMPARISON) != (layout.sampler == sampler::COMPARISON) {
        return Some("whether the sampler compares");
    }
    None
}

/// Whether a compute shader's workgroup is within the device's limits.
fn workgroup_within(e: &Entry, limits: &wgpu::Limits) -> R<()> {
    let [x, y, z] = e.workgroup_size;
    let most = [limits.max_compute_workgroup_size_x, limits.max_compute_workgroup_size_y, limits.max_compute_workgroup_size_z];
    if x > most[0] || y > most[1] || z > most[2] || x == 0 || y == 0 || z == 0 {
        return Err(format!("the compute shader's workgroup is {x}x{y}x{z}, and the GPU's largest is {}x{}x{}", most[0], most[1], most[2]));
    }
    let invocations = u64::from(x) * u64::from(y) * u64::from(z);
    if invocations > u64::from(limits.max_compute_invocations_per_workgroup) {
        return Err(format!("the compute shader's workgroup has {invocations} invocations, and the GPU's most is {}", limits.max_compute_invocations_per_workgroup));
    }
    if e.workgroup_bytes > u64::from(limits.max_compute_workgroup_storage_size) {
        return Err(format!("the compute shader uses {} bytes of workgroup memory, and the GPU's most is {}", e.workgroup_bytes, limits.max_compute_workgroup_storage_size));
    }
    Ok(())
}

/// A stage's bit of a layout entry's visibility.
fn stage_bit(stage: Stage) -> u64 {
    match stage {
        Stage::Vertex => crate::abi::flags::shader_stage::VERTEX,
        Stage::Fragment => crate::abi::flags::shader_stage::FRAGMENT,
        Stage::Compute => crate::abi::flags::shader_stage::COMPUTE,
    }
}

/// The layout a pipeline's stages imply (WebGPU's `layout: auto`): the
/// bindings each stage's entry point uses, visible to the stages that use
/// them. An error for what the shaders do not say enough of.
pub fn implied(stages: &[(&Shader, Stage, Option<&str>)], max_groups: u32) -> R<recipe::Layout> {
    let mut groups: Vec<Option<Vec<recipe::Binding>>> = Vec::new();
    for &(shader, stage, name) in stages {
        let e = shader.entry(stage, name)?;
        if e.immediates {
            return Err("the shader uses immediates, whose size a pipeline's layout says: give the pipeline a layout".into());
        }
        let visibility = stage_bit(stage);
        for b in shader.bound.iter().filter(|b| e.uses.contains(&b.var)) {
            if b.group >= max_groups {
                return Err(format!("the shader's binding {} is of group {}, and a pipeline has {max_groups} groups", b.binding, b.group));
            }
            let entry = b.auto.clone()?;
            if groups.len() <= b.group as usize {
                groups.resize(b.group as usize + 1, Some(Vec::new()));
            }
            let group = groups[b.group as usize].as_mut().unwrap();
            match group.iter_mut().find(|have| have.binding == b.binding) {
                Some(have) if recipe::Binding { visibility: 0, ..*have } == entry => have.visibility |= visibility,
                Some(_) => return Err(format!("the pipeline's shaders differ on what binding {} of group {} is", b.binding, b.group)),
                None => group.push(recipe::Binding { visibility, ..entry }),
            }
        }
    }
    Ok(recipe::Layout { groups, immediate_size: 0 })
}

/// A module for a pipeline, and its entry point's name.
pub struct StageModule {
    pub module: wgpu::ShaderModule,
    pub entry: String,
}

// wgpu can return an invalid handle alongside an error. Always unwind
// all scopes before a shader variant or pipeline can reach a cache.
pub(super) fn validated<T>(device: &wgpu::Device, create: impl FnOnce() -> R<T>) -> R<T> {
    use wgpu::ErrorFilter::{Internal, OutOfMemory, Validation};
    let scopes = [Internal, OutOfMemory, Validation].map(|f| device.push_error_scope(f));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(create));
    let mut failed = None;
    for scope in scopes.into_iter().rev() {
        failed = failed.or(pollster::block_on(scope.pop()));
    }
    if let Some(error) = failed {
        return Err(error.to_string());
    }
    result.map_err(|_| "the driver rejected the shader or pipeline".to_string())?
}

impl Shader {
    pub fn matches(&self, bytes: &[u8]) -> bool {
        bytes.len() == self.words.len() * 4
            && self.words.iter().zip(bytes.as_chunks::<4>().0).all(|(word, chunk)| word.to_le_bytes() == *chunk)
    }

    /// A module of SPIR-V, read and found inside the console's profile.
    /// Nothing is made yet: a pipeline's layout says how it is numbered.
    pub fn new(device: &wgpu::Device, words: Vec<u32>) -> R<Shader> {
        let module = spirv::read(&words)?;
        let mut required = wgpu::Features::empty();
        required.set(wgpu::Features::SUBGROUP, module.subgroups);
        required.set(wgpu::Features::CLIP_DISTANCES, module.clip_distance);
        if !device.features().contains(required) {
            return Err(format!("the device lacks shader features {:?}", required - device.features()));
        }
        Ok(Shader { words, bound: module.bound, entries: module.entries, made: Mutex::new(HashMap::new()) })
    }

    /// The module with its bindings numbered as wgpu's Vulkan numbers the
    /// layout's.
    fn module(&self, device: &wgpu::Device, numbers: Vec<u32>) -> R<wgpu::ShaderModule> {
        let mut made = self.made.lock().unwrap();
        if let Some(m) = made.get(&numbers) {
            return Ok(m.clone());
        }
        let mut words = self.words.clone();
        for (b, &n) in self.bound.iter().zip(&numbers) {
            words[b.at] = n;
        }
        let entry_points: Vec<_> =
            self.entries.iter().map(|e| wgpu::PassthroughShaderEntryPoint { name: Cow::Owned(e.name.clone()), workgroup_size: (0, 0, 0) }).collect();
        if words != self.words {
            spirv::validate(&words)?;
        }
        // SAFETY: both the declared source and the exact remapped words
        // have passed Vulkan validation, with the ES profile checked above.
        let module = validated(device, || Ok(unsafe {
            device.create_shader_module_passthrough(wgpu::ShaderModuleDescriptorPassthrough {
                label: None,
                entry_points: Cow::Owned(entry_points),
                spirv: Some(Cow::Owned(words)),
                ..Default::default()
            })
        }))?;
        made.insert(numbers, module.clone());
        Ok(module)
    }

    /// The number each Binding decoration takes under a layout: its
    /// entry's place among its group's, in the order of their binding
    /// numbers. What the entry point uses and the layout has not, or has
    /// as something else, is said.
    fn numbers(&self, layout: &recipe::Layout, e: &Entry, stage: Stage) -> R<Vec<u32>> {
        let visibility = stage_bit(stage);
        let mut numbers = Vec::with_capacity(self.bound.len());
        for b in &self.bound {
            let used = e.uses.contains(&b.var);
            let group = layout.groups.get(b.group as usize).and_then(Option::as_ref);
            let mut sorted: Vec<&recipe::Binding> = group.map(|g| g.iter().collect()).unwrap_or_default();
            sorted.sort_by_key(|e| e.binding);
            match sorted.iter().position(|e| e.binding == b.binding) {
                Some(place) => {
                    let has = layout_kind(sorted[place]);
                    if used && has != b.kind {
                        return Err(format!("the shader's binding {} of group {} is {}, and the pipeline's layout has {} there", b.binding, b.group, b.kind.name(), has.name()));
                    }
                    // The shader is given to the driver as it is, so nothing
                    // after this compares its picture of a binding with the
                    // layout's: a cube where the shader samples a plane is
                    // the driver's to misread. (Also of a binding that no
                    // layout is implied for: the shader still says its shape.)
                    if let (true, Some(shader)) = (used, &b.shape)
                        && let Some(differs) = shape_differs(shader, sorted[place], !b.passed)
                    {
                        return Err(format!("the shader's binding {} of group {} and the pipeline's layout differ in {differs}", b.binding, b.group));
                    }
                    if used && sorted[place].visibility & visibility == 0 {
                        return Err(format!("the shader's {stage:?} stage uses binding {} of group {}, which the pipeline's layout does not show to that stage", b.binding, b.group));
                    }
                    numbers.push(place as u32);
                }
                None if used => return Err(format!("the shader uses binding {} of group {}, which the pipeline's layout does not have", b.binding, b.group)),
                // Not used: any number past the layout's.
                None => numbers.push((sorted.len() as u32).wrapping_add(b.binding)),
            }
        }
        Ok(numbers)
    }

    /// The entry point of a stage: the one named, or the only one.
    fn entry(&self, stage: Stage, name: Option<&str>) -> R<&Entry> {
        let mut of_stage = self.entries.iter().filter(|e| e.stage == stage && name.is_none_or(|n| n == e.name));
        match (of_stage.next(), of_stage.next(), name) {
            (Some(e), None, _) => Ok(e),
            (None, _, Some(n)) => Err(format!("the shader module has no {stage:?} entry point \"{n}\"")),
            (None, _, None) => Err(format!("the shader module has no {stage:?} entry point")),
            (Some(_), Some(_), _) => Err(format!("the shader module has several {stage:?} entry points: name one")),
        }
    }

    /// The module and entry point for a stage of a pipeline with `layout`.
    /// `attributes` are the shader locations a vertex stage is given.
    pub fn stage(&self, device: &wgpu::Device, layout: &recipe::Layout, stage: Stage, entry: Option<&str>, attributes: Option<&[u32]>) -> R<StageModule> {
        let e = self.entry(stage, entry)?;
        if let Some(given) = attributes {
            if let Some(missing) = e.inputs.iter().find(|l| !given.contains(l)) {
                return Err(format!("the vertex shader reads location {missing}, which no vertex buffer's attributes give"));
            }
        }
        if stage == Stage::Compute {
            workgroup_within(e, &device.limits())?;
        }
        // The driver reads as many immediates as the shader's block has,
        // and the pipeline has only what its layout says.
        if e.immediate_bytes > layout.immediate_size {
            return Err(format!("the shader reads {} bytes of immediates, and the pipeline's layout has {}", e.immediate_bytes, layout.immediate_size));
        }
        Ok(StageModule { module: self.module(device, self.numbers(layout, e, stage)?)?, entry: e.name.clone() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::abi::enums::{sampler_binding_type as sampler, texture_format, texture_sample_type as sample, texture_view_dimension as dimension};

    #[test]
    fn a_layout_of_another_shape_than_the_shaders_is_said() {
        let texture = |t: [u32; 3]| recipe::Binding { texture: t, ..Default::default() };
        let plane = texture([sample::FLOAT, dimension::_2D, 0]);
        // What WebGPU lets differ: the default dimension, filtering, a depth read as floats.
        for same in [[sample::FLOAT, dimension::UNDEFINED, 0], [sample::UNFILTERABLE_FLOAT, dimension::_2D, 0], [sample::DEPTH, dimension::_2D, 0]] {
            assert_eq!(shape_differs(&plane, &texture(same), true), None);
        }
        assert_eq!(shape_differs(&plane, &texture([sample::FLOAT, dimension::CUBE, 0]), true), Some("the texture's dimension"));
        assert_eq!(shape_differs(&plane, &texture([sample::FLOAT, dimension::_2D, 1]), true), Some("whether the texture is multisampled"));
        assert_eq!(shape_differs(&plane, &texture([sample::UINT, dimension::_2D, 0]), true), Some("the texture's sample type"));
        assert_eq!(shape_differs(&texture([sample::DEPTH, dimension::_2D, 0]), &plane, true), Some("the texture's sample type"));
        let storage = |s: [u32; 3]| recipe::Binding { storage: s, ..Default::default() };
        let image = storage([1, texture_format::RGBA8_UNORM, dimension::_2D]);
        assert_eq!(shape_differs(&image, &storage([2, texture_format::RGBA8_UNORM, dimension::UNDEFINED]), true), None);
        assert_eq!(shape_differs(&image, &storage([1, texture_format::R32_FLOAT, dimension::_2D]), true), Some("the storage texture's format"));
        assert_eq!(shape_differs(&image, &storage([1, texture_format::RGBA8_UNORM, dimension::_3D]), true), Some("the storage texture's dimension"));
        let of = |t: u32| recipe::Binding { sampler: t, ..Default::default() };
        assert_eq!(shape_differs(&of(sampler::FILTERING), &of(sampler::NON_FILTERING), true), None);
        assert_eq!(shape_differs(&of(sampler::COMPARISON), &of(sampler::FILTERING), true), Some("whether the sampler compares"));
        assert_eq!(shape_differs(&of(sampler::FILTERING), &of(sampler::COMPARISON), true), Some("whether the sampler compares"));
        // What is given to a function may be compared there: only that is unknown of it.
        assert_eq!(shape_differs(&of(sampler::FILTERING), &of(sampler::COMPARISON), false), None);
        assert_eq!(shape_differs(&plane, &texture([sample::FLOAT, dimension::_3D, 0]), false), Some("the texture's dimension"));
        assert_eq!(shape_differs(&storage([1, 0, dimension::_2D]), &image, true), Some("the storage texture's format"));
    }
}
