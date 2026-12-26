//! Inspect headers on the shelf. The packer and restricted worker use
//! the same Vulkan validator and console profile before use.
use anyhow::Result;
use zeus_gpu_abi::spirv;

/// Require complete little-endian SPIR-V 1.6 words.
pub fn header(data: &[u8]) -> Result<()> {
    spirv::header_bytes(data).map_err(anyhow::Error::msg)
}

/// Validate the full module and check the console profile.
#[cfg(feature = "tool")]
pub fn validate(data: &[u8]) -> Result<()> {
    header(data)?;
    let words: Vec<_> = data.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes).collect();
    zeus_spirv::read(&words).map(|_| ()).map_err(anyhow::Error::msg)
}
#[cfg(all(test, feature = "tool"))]
pub(crate) mod tests {
    use super::*;
    /// `void main() {}` as a compute shader with a 1x1x1 workgroup.
    pub const COMPUTE: [u32; 35] = [
        0x07230203, spirv::VERSION, 0, 5, 0,
        2 << 16 | 17, 1,                              // OpCapability Shader
        3 << 16 | 14, 0, 1,                           // OpMemoryModel Logical GLSL450
        5 << 16 | 15, 5, 3, 0x6e69616d, 0,            // OpEntryPoint GLCompute %3 "main"
        6 << 16 | 16, 3, 17, 1, 1, 1,                 // OpExecutionMode %3 LocalSize 1 1 1
        2 << 16 | 19, 1,                              // %1 = OpTypeVoid
        3 << 16 | 33, 2, 1,                           // %2 = OpTypeFunction %1
        5 << 16 | 54, 1, 3, 0, 2,                     // %3 = OpFunction %1 None %2
        2 << 16 | 248, 4,                             // %4 = OpLabel
        1 << 16 | 253,                                // OpReturn
        1 << 16 | 56,                                 // OpFunctionEnd
    ];
    #[test]
    fn binary_profile() {
        let mut data = COMPUTE.map(u32::to_le_bytes).concat();
        validate(&data).unwrap();
        assert!(validate(&data[..20]).is_err());
        assert!(validate(&data[..data.len() - 1]).is_err());
        assert!(validate(&[0; 20]).is_err());
        for minor in [3, 4, 5, 7] {
            data[5] = minor;
            let err = header(&data).unwrap_err().to_string();
            assert!(err.contains(&format!("found SPIR-V 1.{minor}")));
            assert!(err.contains(spirv::COMPILER_FLAGS));
            assert!(validate(&data).is_err());
        }
    }
    #[test]
    fn glsl_discard_passes_the_packers_full_validator() {
        // Fragment main with a demote followed by return, as emitted by glslc.
        let fragment: [u32; 35] = [
            0x07230203, spirv::VERSION, 0, 5, 0,
            2 << 16 | 17, 1,                              // OpCapability Shader
            2 << 16 | 17, 5379,                           // DemoteToHelperInvocation
            3 << 16 | 14, 0, 1,                           // Logical GLSL450
            5 << 16 | 15, 4, 3, 0x6e69616d, 0,            // Fragment %3 "main"
            3 << 16 | 16, 3, 7,                           // OriginUpperLeft
            2 << 16 | 19, 1,                              // %1 = OpTypeVoid
            3 << 16 | 33, 2, 1,                           // %2 = OpTypeFunction %1
            5 << 16 | 54, 1, 3, 0, 2,                     // %3 = OpFunction %1 None %2
            2 << 16 | 248, 4,                             // %4 = OpLabel
            1 << 16 | 5380,                               // OpDemoteToHelperInvocation
            1 << 16 | 253,                                // OpReturn
            1 << 16 | 56,                                 // OpFunctionEnd
        ];
        validate(&fragment.map(u32::to_le_bytes).concat()).unwrap();
    }
    #[test]
    fn enforce_both_console_and_vulkan_rules() {
        for (word, value, reason) in [
            (6, 2, "capability 2"),
            (8, 1, "Logical GLSL450"),
            (3, 2, "Vulkan 1.3 validation failed"), // ID bound smaller than %3
        ] {
            let mut words = COMPUTE;
            words[word] = value;
            let data = words.map(u32::to_le_bytes).concat();
            assert!(validate(&data).unwrap_err().to_string().contains(reason));
        }
    }
}
