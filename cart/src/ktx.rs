//! Packer only. Turn authoring KTX2 into ordinary UASTC, so the cartridge
//! protects the metadata and texels together without compressing mipmaps twice.
use anyhow::{Context, Result, ensure};
use basisu::ktx2::{BasisFormat, Ktx2Header};
use std::{fs::File, io::Read, path::Path};

struct Source {
    data: memmap2::Mmap,
    header: Ktx2Header,
    start: usize,
    size: usize,
}
fn open(path: &Path) -> Result<Source> {
    let file = File::open(path)?;
    // SAFETY: as with cart validation the packer reads a completed local build.
    let data = unsafe { memmap2::Mmap::map(&file)? };
    let header = Ktx2Header::parse(&data).context("expected KTX2")?;
    ensure!(
        matches!(header.format, BasisFormat::Uastc | BasisFormat::UastcHdr4x4)
            && matches!(header.supercompression, 0 | 2)
            && header.width <= 16384
            && header.height <= 16384
            && header.layer_count <= 2048
            && header.level_count <= header.width.max(header.height).ilog2() + 1,
        "expected UASTC 4x4"
    );
    let start = header
        .levels
        .iter()
        .map(|l| l.byte_offset as usize)
        .min()
        .context("missing mipmaps")?;
    let dfd = u32::from_le_bytes(data[48..52].try_into()?) as usize;
    let dfd_len = u32::from_le_bytes(data[52..56].try_into()?) as usize;
    ensure!(
        dfd >= 80 + header.levels.len() * 24
            && dfd + dfd_len <= start
            && header.kvd_byte_offset as usize + header.kvd_byte_length as usize <= start
            && header.sgd_byte_length == 0,
        "invalid texture metadata"
    );
    let mut size = start.next_multiple_of(16);
    let mut end = start;
    for (i, l) in header.levels.iter().enumerate().rev() {
        let w = (header.width >> i).max(1).div_ceil(4) as u64;
        let h = (header.height >> i).max(1).div_ceil(4) as u64;
        let len = w * h * 16 * u64::from(header.layer_count.max(1)) * u64::from(header.face_count);
        ensure!(
            l.byte_offset as usize >= end
                && l.uncompressed_byte_length == len
                && (header.supercompression == 2 || l.byte_length == len),
            "invalid mip level {i}"
        );
        end = (l.byte_offset + l.byte_length) as usize;
        size = size
            .checked_add(usize::try_from(len)?)
            .context("texture overflow")?;
    }
    if header.supercompression == 0 {
        size = data.len();
    }
    ensure!(size <= crate::CODE_LIMIT, "texture exceeds 1 GiB");
    Ok(Source {
        data,
        header,
        start,
        size,
    })
}
pub fn packed_size(path: &Path) -> Result<u64> {
    Ok(open(path)?.size as u64)
}
pub fn normalize(path: &Path) -> Result<Vec<u8>> {
    let Source {
        data,
        header,
        start,
        size,
    } = open(path)?;
    if header.supercompression == 0 {
        return Ok(data.to_vec());
    }
    let mut out = data[..start].to_vec();
    out[44..48].fill(0);
    let dfd = u32::from_le_bytes(out[48..52].try_into()?) as usize;
    out[dfd + 20] = 16; // bytesPlane0 was zero in older supercompressed descriptors.
    out.resize(start.next_multiple_of(16), 0);
    for (i, l) in header.levels.iter().enumerate().rev() {
        let input = &data[l.byte_offset as usize..(l.byte_offset + l.byte_length) as usize];
        let at = 80 + 24 * i;
        let offset = out.len() as u64;
        out[at..at + 8].copy_from_slice(&offset.to_le_bytes());
        out[at + 8..at + 16].copy_from_slice(&l.uncompressed_byte_length.to_le_bytes());
        // Authoring tools may omit the optional checksum. Verify it whenever supplied.
        // Only the normalized bytes enter the always-checked v3 storage path.
        let mut d = ruzstd::decoding::StreamingDecoder::new(input)?;
        let n = d
            .by_ref()
            .take(l.uncompressed_byte_length + 1)
            .read_to_end(&mut out)?;
        ensure!(
            n as u64 == l.uncompressed_byte_length && d.get_ref().is_empty(),
            "bad mip length at level {i}"
        );
        if let Some(expected) = d.decoder.get_checksum_from_data() {
            ensure!(
                d.decoder.get_calculated_checksum() == Some(expected),
                "Zstd checksum mismatch at mip level {i}"
            );
        }
    }
    ensure!(out.len() == size, "invalid texture size");
    Ok(out)
}
