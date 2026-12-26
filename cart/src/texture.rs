//! UASTC is an asset encoding. Only ordinary WebGPU formats leave this module.
use anyhow::{Result, anyhow, ensure};
use basisu::{DecodeFlags, SourceFormat, TargetFormat as T, Transcoder};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    R,
    Rg,
    Rgb,
    Rgba,
    Hdr,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Texture {
    pub kind: Kind,
    #[serde(default)]
    pub srgb: bool,
}
#[derive(Serialize, Debug)]
pub struct Info {
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub levels: u32,
    pub layers: u32,
    pub faces: u32,
    pub block: u32,
    pub stride: u32,
}
impl Texture {
    pub fn open<'a>(&self, data: &'a [u8]) -> Result<Transcoder<'a>> {
        ensure!(
            data.starts_with(b"\xabKTX 20\xbb\r\n\x1a\n"),
            "expected KTX2"
        );
        ensure!(data.get(44..48) == Some(&[0; 4]), "nested KTX2 supercompression");
        let tex = Transcoder::new(data).map_err(|e| anyhow!("KTX2: {e:?}"))?;
        let expected = if self.kind == Kind::Hdr {
            SourceFormat::UastcHdr4x4
        } else {
            SourceFormat::UastcLdr
        };
        ensure!(
            tex.source_format() == expected && !tex.is_video(),
            "expected UASTC 4x4 {expected:?}"
        );
        ensure!(
            !self.srgb || matches!(self.kind, Kind::Rgb | Kind::Rgba),
            "sRGB is for LDR colour textures"
        );
        let (w, h) = tex.base_dimensions();
        ensure!(
            (1..=16384).contains(&w)
                && (1..=16384).contains(&h)
                && tex.level_count() <= w.max(h).ilog2() + 1
                && tex.layer_count() <= 2048
                && matches!(tex.face_count(), 1 | 6),
            "invalid texture dimensions"
        );
        Ok(tex)
    }
    fn target(&self, caps: u32) -> (T, &'static str) {
        use Kind::*;
        match (self.kind, caps & 1 != 0, caps & 2 != 0, caps & 4 != 0) {
            (R, true, ..) => (T::Bc4R, "bc4-r-unorm"),
            (Rg, true, ..) => (T::Bc5Rg, "bc5-rg-unorm"),
            (Rgb, true, ..) => (T::Bc1Rgb, "bc1-rgba-unorm"),
            (Rgba, true, ..) => (T::Bc7Rgba, "bc7-rgba-unorm"),
            (Hdr, true, ..) => (T::Bc6h, "bc6h-rgb-ufloat"),
            (R, _, true, _) => (T::EacR11, "eac-r11unorm"),
            (Rg, _, true, _) => (T::EacRg11, "eac-rg11unorm"),
            (Rgb, _, true, _) => (T::Etc1Rgb, "etc2-rgb8unorm"),
            (Rgb | Rgba, _, _, true) => (T::Astc4x4Rgba, "astc-4x4-unorm"),
            (Rgba, _, true, _) => (T::Etc2Rgba, "etc2-rgba8unorm"),
            (Hdr, ..) => (T::RgbaHalf, "rgba16float"),
            _ => (T::Rgba32, "rgba8unorm"),
        }
    }
    fn format(&self, t: &Transcoder<'_>, caps: u32) -> (T, &'static str) {
        let (w, h) = t.base_dimensions();
        self.target(if (w | h) % 4 == 0 { caps } else { 0 })
    }
    pub fn info(&self, bytes: &[u8], caps: u32) -> Result<Info> {
        let t = self.open(bytes)?;
        let (width, height) = t.base_dimensions();
        let (dest, name) = self.format(&t, caps);
        let format = format!("{}{}", name, if self.srgb { "-srgb" } else { "" });
        Ok(Info {
            format,
            width,
            height,
            levels: t.level_count(),
            layers: t.layer_count().max(1) * t.face_count(),
            faces: t.face_count(),
            block: if dest.is_block_based() {
                dest.block_dims().0
            } else {
                1
            },
            stride: dest.bytes_per_block_or_pixel() as u32,
        })
    }
    pub fn image(&self, bytes: &[u8], caps: u32, level: u32, layer: u32) -> Result<Vec<u8>> {
        let t = self.open(bytes)?;
        let (target, _) = self.format(&t, caps);
        let size = t.output_size(level, target).map_err(|e| anyhow!("{e:?}"))?;
        ensure!(size <= 256 << 20, "texture image too large");
        t.transcode_image(
            level,
            layer / t.face_count(),
            layer % t.face_count(),
            target,
            DecodeFlags::NONE,
        )
        .map_err(|e| anyhow!("transcode: {e:?}"))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn supported_formats() {
        for (kind, bc, other) in [
            (Kind::R, T::Bc4R, T::EacR11),
            (Kind::Rg, T::Bc5Rg, T::EacRg11),
            (Kind::Rgb, T::Bc1Rgb, T::Etc1Rgb),
            (Kind::Rgba, T::Bc7Rgba, T::Astc4x4Rgba),
            (Kind::Hdr, T::Bc6h, T::RgbaHalf),
        ] {
            let tex = Texture { kind, srgb: false };
            assert_eq!(tex.target(7).0, bc);
            assert_eq!(tex.target(6).0, other);
            assert!(!tex.target(0).0.is_block_based());
            assert!(tex.open(&[]).is_err());
        }
    }

    // One non-supercompressed 4x4 block. DFD and level directory precede the
    // aligned payload, just as in a stored KTX2 file.
    fn fixture(hdr: bool) -> Vec<u8> {
        let mut bytes = vec![0; 176];
        bytes[..12].copy_from_slice(b"\xabKTX 20\xbb\r\n\x1a\n");
        for (at, n) in [
            (12, if hdr { 1000066000u32 } else { 0 }),
            (16, 1),
            (20, 4),
            (24, 4),
            (36, 1),
            (40, 1),
            (48, 104),
            (52, 44),
            (80, 160),
            (88, 16),
            (96, 16),
            (104, 44),
            (112, 0x00280002),
            (116, 0x10100 + if hdr { 167 } else { 166 }),
            (120, 0x303),
            (124, 16),
            (132, 0x037f0000),
            (144, u32::MAX),
        ] {
            bytes[at..at + 4].copy_from_slice(&n.to_le_bytes());
        }
        if hdr {
            // FP16 void extent
            bytes[160..168].fill(255);
            bytes[160] = 0xfc;
            for offset in [168, 170, 172, 174] {
                bytes[offset + 1] = 0x3c;
            }
        } else {
            bytes[160] = 0x17; // UASTC solid color
        }
        bytes
    }
    #[cfg(feature = "tool")]
    #[test]
    fn normalized_mipmaps_have_one_layer_of_compression() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("source.ktx2");
        let plain = fixture(false);
        let frame = crate::zstd::encode(&plain[160..]);
        let mut source = plain[..160].to_vec();
        source[44] = 2;
        source[88..96].copy_from_slice(&(frame.len() as u64).to_le_bytes());
        source[124] = 0;
        source.extend(frame);
        std::fs::write(&path, &source)?;
        assert_eq!(crate::ktx::normalize(&path)?, plain);
        let tex = Texture { kind: Kind::Rgba, srgb: false };
        assert!(tex.open(&source).is_err());
        *source.last_mut().unwrap() ^= 1;
        std::fs::write(&path, &source)?;
        assert!(crate::ktx::normalize(&path).unwrap_err().to_string().contains("checksum"));
        Ok(())
    }

    #[test]
    fn transcode_all_families() {
        for kind in [Kind::R, Kind::Rg, Kind::Rgb, Kind::Rgba, Kind::Hdr] {
            let data = fixture(kind == Kind::Hdr);
            let tex = Texture { kind, srgb: false };
            for caps in [0, 1, 2, 4, 6] {
                let info = tex.info(&data, caps).unwrap();
                let bytes = tex
                    .image(&data, caps, 0, 0)
                    .unwrap_or_else(|e| panic!("{kind:?} {caps}: {e}"));
                assert_eq!(
                    bytes.len(),
                    (info.stride * (4 / info.block).pow(2)) as usize
                );
            }
            assert!(tex.image(&data, 0, 1, 0).is_err());
        }
    }
}
