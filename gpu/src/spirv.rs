//! What the engine reads of a SPIR-V 1.6 module before it goes to the
//! driver as it is: that it is inside the console's profile (its
//! capabilities, extensions and memory model), its entry points, a vertex
//! shader's input locations, a compute shader's workgroup, and its bindings
//! (where each one's number is in the words, what it is, which entry points
//! use it, and the bind group layout entry WebGPU's `layout: auto` gives it).
//!
//! Nothing here validates the module: that is the driver's to answer for.

use crate::abi::enums;
use crate::recipe;
use std::collections::{HashMap, HashSet};

type R<T> = Result<T, String>;

/// The SPIR-V capabilities a module may declare: Matrix, Shader,
/// ClipDistance, ImageCubeArray, SampleRateShading, Sampled1D, Image1D,
/// SampledCubeArray, StorageImageExtendedFormats, ImageQuery,
/// DerivativeControl, and GroupNonUniform with its Vote, Arithmetic,
/// Ballot, Shuffle, ShuffleRelative and Quad operations.
const CAPABILITIES: [u32; 18] = [0, 1, 32, 34, 35, 43, 44, 45, 49, 50, 51, 61, 62, 63, 64, 65, 66, 68];
/// The SPIR-V extensions a module may name.
const EXTENSIONS: [&str; 2] = ["SPV_KHR_storage_buffer_storage_class", "SPV_KHR_non_semantic_info"];

/// What a binding is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Uniform,
    Storage,
    Sampler,
    Texture,
    StorageTexture,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Uniform => "a uniform buffer",
            Kind::Storage => "a storage buffer",
            Kind::Sampler => "a sampler",
            Kind::Texture => "a texture",
            Kind::StorageTexture => "a storage texture",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Stage {
    Vertex,
    Fragment,
    Compute,
}

/// A binding: its `Binding` decoration's number is the word at `at`.
#[derive(Clone, Debug)]
pub struct Bound {
    pub at: usize,
    /// Its variable's id (`Entry::uses`).
    pub var: u32,
    pub group: u32,
    pub binding: u32,
    pub kind: Kind,
    /// Its entry in a layout the shader implies, with no visibility yet;
    /// or why the shader does not say enough for one.
    pub auto: R<recipe::Binding>,
}

/// An entry point.
#[derive(Clone, Debug)]
pub struct Entry {
    pub stage: Stage,
    pub name: String,
    /// A vertex shader's input locations, each once, in order.
    pub inputs: Vec<u32>,
    /// A compute shader's workgroup size ([1, 1, 1] for the others).
    pub workgroup_size: [u32; 3],
    /// The bytes of workgroup memory a compute shader uses, at least.
    pub workgroup_bytes: u64,
    /// The module's variables it or what it calls names.
    pub uses: HashSet<u32>,
    /// Whether it uses immediates (a push constant block).
    pub immediates: bool,
}

#[derive(Clone, Debug)]
pub struct Module {
    pub subgroups: bool,
    pub clip_distance: bool,
    pub bound: Vec<Bound>,
    pub entries: Vec<Entry>,
}

#[derive(Clone)]
enum Ty {
    Bool,
    Int(u32, bool),
    Float(u32),
    Vector(u32, u32),
    Matrix(u32, u32),
    /// Sampled type, dimension, depth, arrayed, multisampled, sampled, format.
    Image([u32; 7]),
    Sampler,
    SampledImage,
    Array(u32, u32),
    RuntimeArray,
    Struct(Vec<u32>),
    /// To its pointee (the variable says its storage class).
    Pointer(u32),
}

#[derive(Default)]
struct Function {
    named: HashSet<u32>,
    calls: Vec<u32>,
}

/// A literal string's text, from the words it begins at.
fn string(words: &[u32]) -> String {
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).take_while(|&b| b != 0).collect();
    String::from_utf8_lossy(&bytes).to_string()
}

/// `WGPUTextureFormat` of a SPIR-V image format; 0 for one WebGPU has not.
fn image_format(format: u32) -> u32 {
    use enums::texture_format as f;
    const FORMATS: [u32; 40] = [
        0, f::RGBA32_FLOAT, f::RGBA16_FLOAT, f::R32_FLOAT, f::RGBA8_UNORM, f::RGBA8_SNORM, f::RG32_FLOAT, f::RG16_FLOAT, f::RG11_B10_UFLOAT,
        f::R16_FLOAT, f::RGBA16_UNORM, f::RGB10_A2_UNORM, f::RG16_UNORM, f::RG8_UNORM, f::R16_UNORM, f::R8_UNORM, f::RGBA16_SNORM,
        f::RG16_SNORM, f::RG8_SNORM, f::R16_SNORM, f::R8_SNORM, f::RGBA32_SINT, f::RGBA16_SINT, f::RGBA8_SINT, f::R32_SINT, f::RG32_SINT,
        f::RG16_SINT, f::RG8_SINT, f::R16_SINT, f::R8_SINT, f::RGBA32_UINT, f::RGBA16_UINT, f::RGBA8_UINT, f::R32_UINT, f::RGB10_A2_UINT,
        f::RG32_UINT, f::RG16_UINT, f::RG8_UINT, f::R16_UINT, f::R8_UINT,
    ];
    FORMATS.get(format as usize).copied().unwrap_or(0)
}

/// `WGPUTextureViewDimension` of an image's dimension and whether it is arrayed.
fn view_dimension(dim: u32, arrayed: u32) -> R<u32> {
    use enums::texture_view_dimension as d;
    Ok(match (dim, arrayed) {
        (0, 0) => d::_1D,
        (1, 0) => d::_2D,
        (1, 1) => d::_2D_ARRAY,
        (2, 0) => d::_3D,
        (3, 0) => d::CUBE,
        (3, 1) => d::CUBE_ARRAY,
        _ => return Err("is an image of a dimension WebGPU has not".into()),
    })
}

/// The module's profile checked, and what the engine needs of it.
pub fn read(words: &[u32]) -> R<Module> {
    if words.len() < 5 || words[0] != 0x0723_0203 {
        return Err("not a SPIR-V module".into());
    }
    if words[1] != 0x0001_0600 {
        return Err(format!("SPIR-V {}.{}: the console's shaders are SPIR-V 1.6", words[1] >> 16 & 0xFF, words[1] >> 8 & 0xFF));
    }

    if words[4] != 0 {
        return Err("unsupported SPIR-V schema".into());
    }
    let mut set = HashMap::new();
    let mut binding = HashMap::new(); // variable -> (number, where it is)
    let mut location = HashMap::new();
    let mut builtin = HashMap::new();
    let (mut block, mut buffer_block) = (HashSet::new(), HashSet::new());
    // Ids decorated NonWritable and NonReadable, and a structure's members so.
    let (mut no_write, mut no_read) = (HashSet::new(), HashSet::new());
    let mut members_no_write: HashMap<u32, HashSet<u32>> = HashMap::new();
    let mut types: HashMap<u32, Ty> = HashMap::new();
    let mut constants: HashMap<u32, u32> = HashMap::new();
    let mut composites: HashMap<u32, Vec<u32>> = HashMap::new();
    let mut variables = Vec::new(); // (id, pointer type, class), the module's own
    let (mut subgroups, mut clip_distance) = (false, false);
    let mut entry_points = Vec::new(); // (model, function, name, interface)
    let mut local_size: HashMap<u32, [u32; 3]> = HashMap::new();
    let mut local_size_id: HashMap<u32, [u32; 3]> = HashMap::new();
    let mut functions: HashMap<u32, Function> = HashMap::new();
    let mut current: Option<u32> = None;
    // What a load gave (its pointer), an image and a sampler put together,
    // and what was sampled against a depth.
    let mut loads: HashMap<u32, u32> = HashMap::new();
    let mut sampled: HashMap<u32, (u32, u32)> = HashMap::new();
    let mut compared = Vec::new();
    // Variables given to a function, which then uses them by another name.
    let mut passed: HashSet<u32> = HashSet::new();

    let mut at = 5;
    while at < words.len() {
        let (op, count) = (words[at] & 0xFFFF, (words[at] >> 16) as usize);
        let inst = words.get(at..at + count).filter(|_| count > 0).ok_or("not a SPIR-V module: an instruction runs past its end")?;
        let w = |i: usize| inst.get(i).copied().unwrap_or(0);
        let rest = |i: usize| inst.get(i..).unwrap_or(&[]);
        match op {
            // OpCapability
            17 => {
                subgroups |= matches!(w(1), 61..=68);
                clip_distance |= w(1) == 32;
                if !CAPABILITIES.contains(&w(1)) {
                    return Err(format!("it declares the SPIR-V capability {}, which the console's shaders have not", w(1)));
                }
            }
            // OpExtension
            10 => {
                let name = string(rest(1));
                if !EXTENSIONS.contains(&name.as_str()) {
                    return Err(format!("it names the SPIR-V extension {name}, which the console's shaders have not"));
                }
            }
            // OpExtInstImport
            11 => {
                let name = string(rest(2));
                if name != "GLSL.std.450" && !name.starts_with("NonSemantic.") {
                    return Err(format!("it imports the instructions {name}, which the console's shaders have not"));
                }
            }
            // OpMemoryModel: Logical, GLSL450
            14 if (w(1), w(2)) != (0, 1) => return Err("its memory model is not the logical one of GLSL (Logical GLSL450)".into()),
            // OpEntryPoint: the name's words end with the one that has a zero byte.
            15 => {
                let name_words = rest(3).iter().position(|w| w.to_le_bytes().contains(&0)).map_or(rest(3).len(), |i| i + 1);
                entry_points.push((w(1), w(2), string(rest(3)), rest(3 + name_words).to_vec()));
            }
            // OpExecutionMode: LocalSize
            16 if w(2) == 17 => drop(local_size.insert(w(1), [w(3), w(4), w(5)])),
            // OpExecutionModeId: LocalSizeId
            331 if w(2) == 38 => drop(local_size_id.insert(w(1), [w(3), w(4), w(5)])),
            // OpDecorate
            71 => match w(2) {
                2 => drop(block.insert(w(1))),
                3 => drop(buffer_block.insert(w(1))),
                11 => drop(builtin.insert(w(1), w(3))),
                24 => drop(no_write.insert(w(1))),
                25 => drop(no_read.insert(w(1))),
                30 => drop(location.insert(w(1), w(3))),
                33 => drop(binding.insert(w(1), (w(3), at + 3))),
                34 => drop(set.insert(w(1), w(3))),
                _ => {}
            },
            // OpMemberDecorate NonWritable
            72 if w(3) == 24 => drop(members_no_write.entry(w(1)).or_default().insert(w(2))),
            20 => drop(types.insert(w(1), Ty::Bool)),
            21 => drop(types.insert(w(1), Ty::Int(w(2), w(3) != 0))),
            22 => drop(types.insert(w(1), Ty::Float(w(2)))),
            23 => drop(types.insert(w(1), Ty::Vector(w(2), w(3)))),
            24 => drop(types.insert(w(1), Ty::Matrix(w(2), w(3)))),
            25 => drop(types.insert(w(1), Ty::Image([w(2), w(3), w(4), w(5), w(6), w(7), w(8)]))),
            26 => drop(types.insert(w(1), Ty::Sampler)),
            27 => drop(types.insert(w(1), Ty::SampledImage)),
            28 => drop(types.insert(w(1), Ty::Array(w(2), w(3)))),
            29 => drop(types.insert(w(1), Ty::RuntimeArray)),
            30 => drop(types.insert(w(1), Ty::Struct(rest(2).to_vec()))),
            32 => drop(types.insert(w(1), Ty::Pointer(w(3)))),
            // OpConstant, OpSpecConstant: the first word of the value
            43 | 50 => drop(constants.insert(w(2), w(3))),
            // OpConstantComposite, OpSpecConstantComposite
            44 | 51 => drop(composites.insert(w(2), rest(3).to_vec())),
            // OpVariable outside a function
            59 if current.is_none() => variables.push((w(2), w(1), w(3))),
            // OpFunction, OpFunctionEnd
            54 => {
                current = Some(w(2));
                functions.entry(w(2)).or_default();
            }
            56 => current = None,
            _ => {}
        }
        if let Some(function) = current.and_then(|f| functions.get_mut(&f)) {
            // Where an instruction may name a variable of the module's
            // (the logical addressing model has a pointer nowhere else).
            let ids: &[u32] = match op {
                57 => rest(4),                                    // OpFunctionCall's arguments
                12 => rest(5),                                    // OpExtInst's operands
                63 => rest(1).get(..2).unwrap_or(&[]),            // OpCopyMemory
                62 | 228 => rest(1).get(..1).unwrap_or(&[]),      // OpStore, OpAtomicStore
                60 | 61 | 65 | 66 | 68 | 83 | 227 | 229..=242 => rest(3).get(..1).unwrap_or(&[]), // loads, access chains, atomics
                _ => &[],
            };
            function.named.extend(ids);
            match op {
                57 => {
                    function.calls.push(w(3));
                    passed.extend(rest(4));
                }
                61 => drop(loads.insert(w(2), w(3))),
                86 => drop(sampled.insert(w(2), (w(3), w(4)))),
                // OpImageSample(Proj)Dref*, OpImageDrefGather
                89 | 90 | 93 | 94 | 97 => compared.push(w(3)),
                _ => {}
            }
        }
        at += count;
    }

    // The textures and samplers sampled against a depth.
    let mut depth = HashSet::new();
    for id in compared {
        if let Some((image, sampler)) = sampled.get(&id) {
            depth.extend([image, sampler].into_iter().filter_map(|load| loads.get(load).copied()));
        }
    }
    let pointee = |pointer: u32| match types.get(&pointer) {
        Some(Ty::Pointer(ty)) => Some(*ty),
        _ => None,
    };

    // The bindings.
    let mut bound = Vec::new();
    for &(id, pointer, class) in &variables {
        let Some(&(number, at)) = binding.get(&id) else { continue };
        let group = set.get(&id).copied().unwrap_or(0);
        let ty = pointee(pointer).and_then(|t| types.get(&t).cloned().map(|ty| (t, ty)));
        let what = format!("binding {number} of group {group}");
        let mut entry = recipe::Binding { binding: number, ..Default::default() };
        let mut auto = Ok(());
        let read_only = |t: u32| {
            no_write.contains(&id)
                || matches!(types.get(&t), Some(Ty::Struct(m)) if !m.is_empty() && members_no_write.get(&t).is_some_and(|n| n.len() == m.len()))
        };
        let kind = match (class, ty) {
            (_, Some((_, Ty::Array(..) | Ty::RuntimeArray))) => return Err(format!("its {what} is an array of bindings, which WebGPU has not")),
            (2, Some((t, Ty::Struct(_)))) if block.contains(&t) => {
                entry.buffer[0] = enums::buffer_binding_type::UNIFORM;
                Kind::Uniform
            }
            (2, Some((t, Ty::Struct(_)))) if buffer_block.contains(&t) => {
                entry.buffer[0] = if read_only(t) { enums::buffer_binding_type::READ_ONLY_STORAGE } else { enums::buffer_binding_type::STORAGE };
                Kind::Storage
            }
            (12, Some((t, _))) => {
                entry.buffer[0] = if read_only(t) { enums::buffer_binding_type::READ_ONLY_STORAGE } else { enums::buffer_binding_type::STORAGE };
                Kind::Storage
            }
            (0, Some((_, Ty::Sampler))) => {
                use enums::sampler_binding_type as t;
                entry.sampler = if depth.contains(&id) { t::COMPARISON } else { t::FILTERING };
                Kind::Sampler
            }
            (0, Some((_, Ty::Image([of, dim, is_depth, arrayed, multisampled, 1, _])))) => {
                use enums::texture_sample_type as t;
                let sample_type = match types.get(&of) {
                    _ if is_depth == 1 || depth.contains(&id) => t::DEPTH,
                    Some(Ty::Int(_, true)) => t::SINT,
                    Some(Ty::Int(_, false)) => t::UINT,
                    _ => t::FLOAT,
                };
                match view_dimension(dim, arrayed) {
                    Ok(dimension) => entry.texture = [sample_type, dimension, (multisampled != 0) as u32],
                    Err(why) => auto = Err(why),
                }
                Kind::Texture
            }
            (0, Some((_, Ty::Image([_, dim, _, arrayed, _, 2, format])))) => {
                use enums::storage_texture_access as a;
                let access = match (no_write.contains(&id), no_read.contains(&id)) {
                    (true, _) => a::READ_ONLY,
                    (_, true) => a::WRITE_ONLY,
                    _ => a::READ_WRITE,
                };
                match (view_dimension(dim, arrayed), image_format(format)) {
                    (Ok(dimension), format) if format != 0 => entry.storage = [access, format, dimension],
                    (Err(why), _) => auto = Err(why),
                    _ => auto = Err("is a storage image whose format the shader does not say, or WebGPU has not".into()),
                }
                Kind::StorageTexture
            }
            (0, Some((_, Ty::SampledImage))) => return Err(format!("its {what} is a combined image and sampler, which WebGPU has not")),
            _ => return Err(format!("its {what} is no kind of binding WebGPU has")),
        };
        // What a function was given, it may have sampled against a depth.
        if matches!(kind, Kind::Sampler | Kind::Texture) && passed.contains(&id) {
            auto = Err("is passed to a function, so how it is sampled is not known".into());
        }
        let auto = auto.map(|()| entry).map_err(|why| format!("the shader's {what} {why}: give the pipeline a layout"));
        bound.push(Bound { at, var: id, group, binding: number, kind, auto });
    }

    // Sizes: a vertex input's locations, and workgroup memory's bytes.
    fn slots(types: &HashMap<u32, Ty>, constants: &HashMap<u32, u32>, ty: u32, depth: u32) -> u32 {
        match types.get(&ty) {
            Some(Ty::Array(element, length)) if depth < 32 => {
                constants.get(length).copied().unwrap_or(1).saturating_mul(slots(types, constants, *element, depth + 1))
            }
            Some(Ty::Matrix(_, columns)) => *columns,
            _ => 1,
        }
    }
    fn bytes(types: &HashMap<u32, Ty>, constants: &HashMap<u32, u32>, ty: u32, depth: u32) -> u64 {
        if depth > 32 {
            return 0;
        }
        let of = |t: u32| bytes(types, constants, t, depth + 1);
        match types.get(&ty) {
            Some(Ty::Bool) => 4,
            Some(Ty::Int(width, _) | Ty::Float(width)) => u64::from(*width) / 8,
            Some(Ty::Vector(c, n) | Ty::Matrix(c, n)) => u64::from(*n).saturating_mul(of(*c)),
            Some(Ty::Array(element, length)) => u64::from(constants.get(length).copied().unwrap_or(1)).saturating_mul(of(*element)),
            Some(Ty::Struct(members)) => members.iter().fold(0u64, |sum, m| sum.saturating_add(of(*m))),
            _ => 0,
        }
    }
    // What an entry point reaches: its function and those it calls.
    let reach = |start: u32| {
        let mut named: HashSet<u32> = HashSet::new();
        let (mut seen, mut todo) = (HashSet::new(), vec![start]);
        while let Some(f) = todo.pop() {
            if let Some(function) = functions.get(&f).filter(|_| seen.insert(f)) {
                named.extend(&function.named);
                todo.extend(&function.calls);
            }
        }
        named
    };

    let mut entries = Vec::new();
    for (model, function, name, interface) in entry_points {
        let stage = match model {
            0 => Stage::Vertex,
            4 => Stage::Fragment,
            5 => Stage::Compute,
            _ => return Err(format!("its entry point {name} is a kind of shader WebGPU has not (execution model {model})")),
        };
        let uses = reach(function);
        let mut inputs = Vec::new();
        if stage == Stage::Vertex {
            for v in &interface {
                let Some(&(_, pointer, class)) = variables.iter().find(|(id, _, _)| id == v) else { continue };
                if class != 1 || builtin.contains_key(v) {
                    continue;
                }
                if let (Some(&first), Some(ty)) = (location.get(v), pointee(pointer)) {
                    inputs.extend(first..first.saturating_add(slots(&types, &constants, ty, 0).min(64)));
                }
            }
            inputs.sort();
            inputs.dedup();
        }
        let mut workgroup_size = [1, 1, 1];
        let mut workgroup_bytes = 0u64;
        if stage == Stage::Compute {
            if let Some(size) = local_size.get(&function) {
                workgroup_size = *size;
            } else if let Some(ids) = local_size_id.get(&function) {
                workgroup_size = ids.map(|id| constants.get(&id).copied().unwrap_or(1));
            }
            // A WorkgroupSize built-in, where there is one, is the size.
            for (id, parts) in &composites {
                if builtin.get(id) == Some(&25) && parts.len() == 3 {
                    workgroup_size = [0, 1, 2].map(|i| constants.get(&parts[i]).copied().unwrap_or(1));
                }
            }
            for &(id, pointer, class) in &variables {
                if class == 4 && uses.contains(&id) {
                    workgroup_bytes = workgroup_bytes.saturating_add(pointee(pointer).map_or(0, |t| bytes(&types, &constants, t, 0)));
                }
            }
        }
        let immediates = variables.iter().any(|&(id, _, class)| class == 9 && uses.contains(&id));
        entries.push(Entry { stage, name, inputs, workgroup_size, workgroup_bytes, uses, immediates });
    }
    Ok(Module { bound, entries, subgroups, clip_distance })
}
