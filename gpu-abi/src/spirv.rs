//! The shader profile shared by cartridge tools and the GPU's reflection pass.
//! The packer and restricted worker both run Vulkan validation in zeus-spirv.
use alloc::{format, string::String, vec::Vec};

pub const VERSION: u32 = 0x0001_0600;
pub const COMPILER_FLAGS: &str = "--target-env=vulkan1.3 --target-spv=spv1.6";

/// Inspect cartridge and WebGPU byte buffers without copying the entire shader.
pub fn header_bytes(data: &[u8]) -> Result<(), String> {
    if data.len() < 20 || !data.len().is_multiple_of(4) {
        return Err("expected complete SPIR-V words".into());
    }
    let words: [u32; 5] = core::array::from_fn(|i| u32::from_le_bytes(data.as_chunks::<4>().0[i]));
    header(&words)
}

/// Check the first five words without decoding the entire file on the shelf.
pub fn header(words: &[u32]) -> Result<(), String> {
    if words.len() < 5 || words[0] != 0x0723_0203 {
        return Err("expected a little-endian SPIR-V module".into());
    }
    let v = words[1];
    if v != VERSION {
        return Err(format!(
            "found SPIR-V {}.{} ({v:#010x}), expected SPIR-V 1.6. Recompile with glslc {COMPILER_FLAGS} and re-record pipelines",
            v >> 16 & 255,
            v >> 8 & 255
        ));
    }
    if words[4] != 0 {
        return Err("unsupported SPIR-V schema".into());
    }
    Ok(())
}

/// The bytes of a literal string up to the first NUL.
pub fn string(words: &[u32]) -> String {
    let bytes: Vec<_> = words
        .iter()
        .flat_map(|w| w.to_le_bytes())
        .take_while(|&b| b != 0)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Check profile restrictions while walking the instructions once. The
/// offset is the original word index, needed to remap binding decorations.
pub fn visit(words: &[u32], mut read: impl FnMut(usize, u32, &[u32])) -> Result<(), String> {
    header(words)?;
    let (mut memory_model, mut entry) = (false, false);
    let mut workgroup_size = None;
    let mut at = 5;
    while at < words.len() {
        let op = words[at] & 0xffff;
        let count = (words[at] >> 16) as usize;
        let inst = words
            .get(at..at + count)
            .filter(|_| count > 0)
            .ok_or("not a SPIR-V module: an instruction runs past its end")?;
        match op {
            // Matrix, Shader, ClipDistance, images, sample rate shading,
            // derivatives, subgroups and DemoteToHelperInvocation (discard).
            17 => match inst {
                [_, 0 | 1 | 32 | 34 | 35 | 43..=45 | 49..=51 | 61..=66 | 68 | 5379] => {}
                [_, cap] => {
                    return Err(format!(
                        "unsupported SPIR-V capability {cap}. Use the Zeus ES WebGPU shader profile"
                    ));
                }
                _ => return Err("invalid OpCapability".into()),
            },
            10 => {
                let name = string(&inst[1..]);
                if !matches!(
                    name.as_str(),
                    "SPV_KHR_storage_buffer_storage_class" | "SPV_KHR_non_semantic_info"
                ) {
                    return Err(format!(
                        "unsupported SPIR-V extension {name}. Use core SPIR-V 1.6 instructions"
                    ));
                }
            }
            11 => {
                let name = string(inst.get(2..).unwrap_or_default());
                if name != "GLSL.std.450" && !name.starts_with("NonSemantic.") {
                    return Err(format!("unsupported SPIR-V instruction set {name}. Use GLSL.std.450"));
                }
            }
            14 => {
                if memory_model || !matches!(inst, [_, 0, 1]) {
                    return Err("expected a single Logical GLSL450 memory model".into());
                }
                memory_model = true;
            }
            15 => {
                if !matches!(inst, [_, 0 | 4 | 5, _, _, ..]) {
                    return Err("expected a vertex, fragment or compute entry point".into());
                }
                entry = true;
            }
            // WorkgroupSize can override LocalSize. Its decoration precedes
            // the constant, so reject a specialized size before reflection.
            71 if matches!(inst, [_, _, 11, 25]) => workgroup_size = Some(inst[1]),
            51 | 52 if workgroup_size.is_some_and(|id| inst.get(2) == Some(&id)) => {
                return Err("unsupported specialized WorkgroupSize. Use fixed workgroup dimensions".into());
            }
            // OpDecorationGroup, OpGroupDecorate, OpGroupMemberDecorate: a
            // binding, block or built-in given through a group is one that
            // reflection, which reads each target's own decorations, misses.
            73..=75 => {
                return Err("unsupported SPIR-V decoration group. Decorate each variable and type directly".into());
            }
            // LocalSizeId requires maintenance4 on the logical device.
            331 if inst.get(2) == Some(&38) => {
                return Err("unsupported LocalSizeId. Compile compute shaders with fixed LocalSize dimensions".into());
            }
            _ => {}
        }
        read(at, op, inst);
        at += count;
    }
    if !memory_model || !entry {
        return Err("expected a SPIR-V memory model and shader entry point".into());
    }
    Ok(())
}
