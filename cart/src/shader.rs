//! SPIR-V 1.6 is the only shader language. The player gives the words to the
//! driver as they are, so it only checks the header: the packer (`tool`)
//! is where a module is read and validated, on the developer's machine.
use anyhow::{Result, ensure};

/// What the player checks at load: complete little-endian SPIR-V 1.6.
pub fn header(data: &[u8]) -> Result<()> {
    ensure!(
        data.len() >= 20 && data.len().is_multiple_of(4),
        "expected complete SPIR-V words"
    );
    ensure!(
        data[..4] == 0x07230203u32.to_le_bytes(),
        "expected little-endian SPIR-V"
    );
    ensure!(
        data[4..8] == 0x00010600u32.to_le_bytes(),
        "expected SPIR-V 1.6"
    );
    ensure!(data[16..20] == [0; 4], "unsupported SPIR-V schema");
    Ok(())
}

/// The packer's check: the header, then Naga reads and validates the module.
#[cfg(feature = "tool")]
pub fn parse(data: &[u8]) -> Result<naga::Module> {
    use anyhow::{Context, anyhow};
    use naga::valid::{Capabilities, ValidationFlags, Validator};
    header(data)?;
    let module =
        naga::front::spv::parse_u8_slice(data, &Default::default()).context("decoding SPIR-V")?;
    ensure!(
        !module.entry_points.is_empty(),
        "expected a shader entry point"
    );
    // wgpu performs additional per-device feature, layout and limit checks.
    Validator::new(ValidationFlags::all(), Capabilities::all())
        .validate(&module)
        .map_err(|e| anyhow!("{e:#?}"))?;
    Ok(module)
}
#[cfg(all(test, feature = "tool"))]
pub(crate) mod tests {
    use super::*;
    /// `void main() {}` as a compute shader with a 1x1x1 workgroup.
    pub const COMPUTE: [u32; 35] = [
        0x07230203, 0x00010600, 0, 5, 0,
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
        assert_eq!(parse(&data).unwrap().entry_points[0].name, "main");
        assert!(parse(&data[..20]).is_err());
        assert!(parse(&data[..data.len() - 1]).is_err());
        for minor in [0, 3, 5, 7] {
            data[5] = minor;
            assert!(parse(&data).is_err());
        }
        data[5] = 6;
        data[16] = 1;
        assert!(parse(&data).is_err());
        assert!(parse(&[0; 20]).is_err());
    }
}
