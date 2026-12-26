//! The surface's pictures shared with the console's own process, with no
//! copy: each is a Vulkan image whose memory has a handle another process
//! can open (an NT handle on Windows, a file descriptor on Linux). The
//! console makes the same image on that memory and draws it.

use ash::vk;
use wgpu::hal;

#[cfg(windows)]
const HANDLE: vk::ExternalMemoryHandleTypeFlags = vk::ExternalMemoryHandleTypeFlags::OPAQUE_WIN32;
#[cfg(unix)]
const HANDLE: vk::ExternalMemoryHandleTypeFlags = vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD;

/// The state a picture is handed over in: to be sampled.
pub(crate) const HANDED: wgpu::TextureUses = wgpu::TextureUses::RESOURCE;

/// What a cartridge may do with a shared picture, whatever it asked for:
/// both processes make the image for exactly these.
pub(crate) const USAGE: wgpu::TextureUsages =
    wgpu::TextureUsages::COPY_SRC.union(wgpu::TextureUsages::COPY_DST).union(wgpu::TextureUsages::TEXTURE_BINDING).union(wgpu::TextureUsages::RENDER_ATTACHMENT);

/// The widest and tallest picture that is shared: the console opens no
/// larger one, and a larger surface has its pictures copied instead.
pub const LARGEST: u32 = 4096;

/// A shared picture, for the process that is to open it. Its image is
/// RGBA8, 2D, one level, optimal tiling, used as `image_info` says.
#[derive(Clone, Copy, Debug)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// Views of it may have another format (its sRGB one).
    pub mutable: bool,
    /// The size of its memory.
    pub bytes: u64,
    /// The memory's handle in the process that made it.
    pub handle: u64,
}

/// How both processes make a shared picture's image.
pub fn image_info<'a>(width: u32, height: u32, mutable: bool, external: &'a mut vk::ExternalMemoryImageCreateInfo<'a>) -> vk::ImageCreateInfo<'a> {
    *external = external.handle_types(HANDLE);
    vk::ImageCreateInfo::default()
        .flags(if mutable { vk::ImageCreateFlags::MUTABLE_FORMAT } else { vk::ImageCreateFlags::empty() })
        .image_type(vk::ImageType::TYPE_2D)
        .format(vk::Format::R8G8B8A8_UNORM)
        .extent(vk::Extent3D { width, height, depth: 1 })
        .mip_levels(1)
        .array_layers(1)
        .samples(vk::SampleCountFlags::TYPE_1)
        .tiling(vk::ImageTiling::OPTIMAL)
        .usage(vk::ImageUsageFlags::TRANSFER_SRC | vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::COLOR_ATTACHMENT)
        .sharing_mode(vk::SharingMode::EXCLUSIVE)
        .initial_layout(vk::ImageLayout::UNDEFINED)
        .push_next(external)
}

/// The physical GPU a device is on: the other process must be on it too.
pub(crate) fn device_uuid(device: &wgpu::Device) -> Option<[u8; 16]> {
    // SAFETY: only read.
    let hal_device = unsafe { device.as_hal::<hal::api::Vulkan>() }?;
    let instance = hal_device.shared_instance().raw_instance();
    let mut id = vk::PhysicalDeviceIDProperties::default();
    let mut props = vk::PhysicalDeviceProperties2::default().push_next(&mut id);
    // SAFETY: the device's own physical device.
    unsafe { instance.get_physical_device_properties2(hal_device.raw_physical_device(), &mut props) };
    Some(id.device_uuid)
}

fn close(handle: u64) {
    #[cfg(windows)]
    {
        use std::os::windows::io::{FromRawHandle, OwnedHandle};
        // SAFETY: the handle is this process's and nobody else closes it.
        drop(unsafe { OwnedHandle::from_raw_handle(handle as _) });
    }
    #[cfg(unix)]
    {
        use std::os::fd::{FromRawFd, OwnedFd};
        // SAFETY: as above.
        drop(unsafe { OwnedFd::from_raw_fd(handle as i32) });
    }
}

/// A picture of the surface whose memory another process can open.
pub(crate) fn export(device: &wgpu::Device, queue: &wgpu::Queue, (width, height): (u32, u32), view_formats: &[wgpu::TextureFormat]) -> Result<(wgpu::Texture, Picture), String> {
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let mutable = view_formats.iter().any(|f| *f != format);
    // SAFETY: only read; the Vulkan objects made here are this device's.
    let hal_device = unsafe { device.as_hal::<hal::api::Vulkan>() }.ok_or("a shared picture needs Vulkan")?;
    let dev = hal_device.raw_device().clone();
    let instance = hal_device.shared_instance().raw_instance();
    let mut external = vk::ExternalMemoryImageCreateInfo::default();
    // SAFETY: a valid device and a complete description.
    let image = unsafe { dev.create_image(&image_info(width, height, mutable, &mut external), None) }.map_err(|e| format!("a shared picture: {e}"))?;
    // SAFETY: the image was just made on this device.
    let needs = unsafe { dev.get_image_memory_requirements(image) };
    let made = (|| {
        // SAFETY: the device's own physical device.
        let props = unsafe { instance.get_physical_device_memory_properties(hal_device.raw_physical_device()) };
        let index = (0..props.memory_type_count)
            .find(|&i| needs.memory_type_bits & (1 << i) != 0 && props.memory_types[i as usize].property_flags.contains(vk::MemoryPropertyFlags::DEVICE_LOCAL))
            .ok_or("no memory of the GPU's own for a shared picture")?;
        let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
        let mut export = vk::ExportMemoryAllocateInfo::default().handle_types(HANDLE);
        let alloc = vk::MemoryAllocateInfo::default().allocation_size(needs.size).memory_type_index(index).push_next(&mut dedicated).push_next(&mut export);
        // SAFETY: a complete allocation for the image above.
        let memory = unsafe { dev.allocate_memory(&alloc, None) }.map_err(|e| format!("a shared picture's memory: {e}"))?;
        // SAFETY: both are this device's, and the memory is the image's size.
        let handle = unsafe { dev.bind_image_memory(image, memory, 0) }.map_err(|e| e.to_string()).and_then(|()| {
            #[cfg(windows)]
            // SAFETY: the memory was made to be exported this way.
            let handle = unsafe {
                ash::khr::external_memory_win32::Device::new(instance, &dev).get_memory_win32_handle(&vk::MemoryGetWin32HandleInfoKHR::default().memory(memory).handle_type(HANDLE))
            }
            .map(|h| h as u64);
            #[cfg(unix)]
            // SAFETY: as above.
            let handle =
                unsafe { ash::khr::external_memory_fd::Device::new(instance, &dev).get_memory_fd(&vk::MemoryGetFdInfoKHR::default().memory(memory).handle_type(HANDLE)) }.map(|h| h as u64);
            handle.map_err(|e| format!("a shared picture's handle: {e}"))
        });
        match handle {
            Ok(handle) => Ok::<_, String>((memory, handle)),
            Err(e) => {
                // SAFETY: made above, used by nothing.
                unsafe { dev.free_memory(memory, None) };
                Err(e)
            }
        }
    })();
    let (memory, handle) = match made {
        Ok(made) => made,
        Err(e) => {
            // SAFETY: made above, used by nothing.
            unsafe { dev.destroy_image(image, None) };
            return Err(e);
        }
    };
    let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
    let uses = wgpu::TextureUses::COPY_SRC | wgpu::TextureUses::COPY_DST | wgpu::TextureUses::RESOURCE | wgpu::TextureUses::COLOR_TARGET;
    let hal_desc = hal::TextureDescriptor {
        label: Some("the surface, shared"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: uses,
        memory_flags: hal::MemoryFlags::empty(),
        texture_binding_view_dimension: None,
        view_formats: view_formats.to_vec(),
    };
    // When wgpu and the GPU are done with the texture, the image, its
    // memory and the handle go.
    let owner = dev.clone();
    let dropped = Box::new(move || {
        // SAFETY: wgpu calls this once, when nothing uses the image.
        unsafe {
            owner.destroy_image(image, None);
            owner.free_memory(memory, None);
        }
        close(handle);
    });
    // SAFETY: the image is this device's, made for `hal_desc`.
    let raw = unsafe { hal_device.texture_from_raw(image, &hal_desc, Some(dropped), hal::vulkan::TextureMemory::External) };
    drop(hal_device);
    let desc = wgpu::TextureDescriptor { label: hal_desc.label, size, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format, usage: USAGE, view_formats, texture_binding_view_dimension: None };
    // SAFETY: as above; its contents are undefined, which wgpu is told.
    let texture = unsafe { device.create_texture_from_hal::<hal::api::Vulkan>(raw, &desc, wgpu::TextureUses::UNINITIALIZED, false) };
    // A picture never drawn is black, not what the memory held.
    let view = texture.create_view(&wgpu::TextureViewDescriptor { format: Some(format), ..Default::default() });
    let mut encoder = device.create_command_encoder(&Default::default());
    drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &view, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
        ..Default::default()
    }));
    encoder.transition_resources(std::iter::empty(), std::iter::once(wgpu::TextureTransition { texture: &texture, selector: None, state: HANDED }));
    queue.submit([encoder.finish()]);
    Ok((texture, Picture { width, height, mutable, bytes: needs.size, handle }))
}
