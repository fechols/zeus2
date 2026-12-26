//! The GPU's memory as a cartridge has it. The console counts every buffer
//! and texture a cartridge makes and refuses one past its budget
//! (`Engine::set_vram_budget`) with WebGPU's out-of-memory error, so a
//! cartridge that asks without end is stopped at a number and not by the
//! host running out. The count is an estimate: what the driver adds for
//! itself is not in it.

/// The size of the GPU's memory as its driver says it, in bytes: the heaps
/// that are the device's own (all of them, on a GPU that names none so).
pub(crate) fn total(device: &wgpu::Device) -> Option<u64> {
    // SAFETY: only read.
    let hal = unsafe { device.as_hal::<wgpu::hal::api::Vulkan>() }?;
    // SAFETY: the device's own physical device.
    let memory = unsafe { hal.shared_instance().raw_instance().get_physical_device_memory_properties(hal.raw_physical_device()) };
    let heaps = &memory.memory_heaps[..memory.memory_heap_count as usize];
    // (VK_MEMORY_HEAP_DEVICE_LOCAL_BIT.)
    let own = heaps.iter().filter(|h| h.flags.as_raw() & 1 != 0).map(|h| h.size).sum::<u64>();
    Some(if own != 0 { own } else { heaps.iter().map(|h| h.size).sum() }).filter(|&size| size != 0)
}

/// The bytes a texture of this description takes: every level, layer and
/// sample of it.
pub(crate) fn texture_bytes(format: wgpu::TextureFormat, size: wgpu::Extent3d, dimension: wgpu::TextureDimension, levels: u32, samples: u32) -> u64 {
    use wgpu::TextureFormat as F;
    let (bw, bh) = format.block_dimensions();
    // A format of two aspects, or of a size its driver chooses, has no
    // one size to copy: what it takes on the hosts the console has.
    let block = format.block_copy_size(None).unwrap_or(match format {
        F::Depth32FloatStencil8 => 8,
        _ => 4,
    }) as u64;
    let mut bytes = 0u64;
    // (No texture has more levels than its size has bits: a count beyond
    // that is refused where the texture is made, and is not counted through.)
    for level in 0..levels.clamp(1, 32) {
        let (w, h) = ((size.width >> level).max(1) as u64, (size.height >> level).max(1) as u64);
        let layers = match dimension {
            wgpu::TextureDimension::D3 => (size.depth_or_array_layers >> level).max(1),
            _ => size.depth_or_array_layers.max(1),
        } as u64;
        let blocks = w.div_ceil(bw as u64).saturating_mul(h.div_ceil(bh as u64));
        bytes = bytes.saturating_add(blocks.saturating_mul(block).saturating_mul(layers));
    }
    bytes.saturating_mul(samples.max(1) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use wgpu::{Extent3d, TextureDimension as D, TextureFormat as F};

    fn size(width: u32, height: u32, depth_or_array_layers: u32) -> Extent3d {
        Extent3d { width, height, depth_or_array_layers }
    }

    #[test]
    fn a_texture_is_counted_with_its_levels_layers_and_samples() {
        assert_eq!(texture_bytes(F::Rgba8Unorm, size(256, 256, 1), D::D2, 1, 1), 256 * 256 * 4);
        // Every level down to one texel: a third more.
        assert_eq!(texture_bytes(F::Rgba8Unorm, size(4, 4, 1), D::D2, 3, 1), (16 + 4 + 1) * 4);
        // A cube's six faces, and four samples of each texel.
        assert_eq!(texture_bytes(F::Rgba16Float, size(64, 64, 6), D::D2, 1, 1), 64 * 64 * 8 * 6);
        assert_eq!(texture_bytes(F::Rgba8Unorm, size(1920, 1080, 1), D::D2, 1, 4), 1920 * 1080 * 4 * 4);
        // A volume's depth halves with each level; an array's layers do not.
        assert_eq!(texture_bytes(F::R8Unorm, size(8, 8, 8), D::D3, 2, 1), 512 + 64);
        assert_eq!(texture_bytes(F::R8Unorm, size(8, 8, 8), D::D2, 2, 1), (64 + 16) * 8);
        // Blocks of 4 by 4 texels in 16 bytes, a part of a block a whole one.
        assert_eq!(texture_bytes(F::Bc7RgbaUnorm, size(1024, 1024, 1), D::D2, 1, 1), 1024 * 1024);
        assert_eq!(texture_bytes(F::Bc7RgbaUnorm, size(5, 5, 1), D::D2, 1, 1), 4 * 16);
        // Depth with stencil, which has no one size to copy.
        assert_eq!(texture_bytes(F::Depth24PlusStencil8, size(1280, 720, 1), D::D2, 1, 1), 1280 * 720 * 4);
        assert_eq!(texture_bytes(F::Depth32FloatStencil8, size(16, 16, 1), D::D2, 1, 1), 16 * 16 * 8);
        // Nothing overflows, whatever is asked.
        assert_eq!(texture_bytes(F::Rgba32Float, size(u32::MAX, u32::MAX, u32::MAX), D::D2, 1, u32::MAX), u64::MAX);
    }
}
