//! Only the console allocates and exports display memory. The worker imports
//! the ring and returns just a generation and a slot.

use ash::vk;
use wgpu::hal;

#[cfg(target_os = "macos")]
pub fn loader() -> std::path::PathBuf {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent().and_then(std::path::Path::parent)
        && dir.ends_with("Contents")
    {
        return dir.join("Frameworks/libvulkan.dylib");
    }
    // Standalone Cargo test binaries have no app resources.
    "/opt/homebrew/opt/vulkan-loader/lib/libvulkan.dylib".into()
}

#[cfg(windows)]
const HANDLE: vk::ExternalMemoryHandleTypeFlags = vk::ExternalMemoryHandleTypeFlags::OPAQUE_WIN32;
#[cfg(target_os = "linux")]
const HANDLE: vk::ExternalMemoryHandleTypeFlags = vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD;

/// The state a picture is handed over in: to be sampled.
pub(crate) const HANDED: wgpu::TextureUses = wgpu::TextureUses::RESOURCE;

/// What a cartridge may do with a shared picture, whatever it asked for:
/// both processes make the image for exactly these.
pub(crate) const USAGE: wgpu::TextureUsages =
    wgpu::TextureUsages::COPY_SRC.union(wgpu::TextureUsages::COPY_DST).union(wgpu::TextureUsages::TEXTURE_BINDING).union(wgpu::TextureUsages::RENDER_ATTACHMENT);

/// Accommodate 32:9 at 2160p without increasing the old 4096² RGBA budget.
pub const MAX_WIDTH: u32 = 7680;
pub const MAX_HEIGHT: u32 = 4096;

pub fn valid_size(width: u32, height: u32) -> bool {
    (1..=MAX_WIDTH).contains(&width)
        && (1..=MAX_HEIGHT).contains(&height)
        && u64::from(width) * u64::from(height) <= 4096 * 4096
}

#[test]
fn picture_budget() {
    for (w, h) in [(4096, 4096), (5120, 1440), (7680, 2160), (1, 1)] {
        assert!(valid_size(w, h));
    }
    for (w, h) in [(0, 1), (1, 0), (1, 4097), (7681, 1), (7680, 2185), (u32::MAX, u32::MAX)] {
        assert!(!valid_size(w, h));
    }
}

pub const SLOTS: usize = 4;
#[cfg(windows)]
pub type Owned = std::os::windows::io::OwnedHandle;
#[cfg(target_os = "linux")]
pub type Owned = std::os::fd::OwnedFd;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::{Owned, surface_image};

pub struct Grant {
    pub generation: u64,
    pub bytes: u64,
    pub memory_type: u32,
    pub handles: [Owned; SLOTS],
}

pub type Allocate = Box<dyn FnMut(u32, u32, bool) -> Result<Grant, String> + Send>;

/// How both processes make a shared picture's image.
#[cfg(not(target_os = "macos"))]
pub fn image_info<'a>(width: u32, height: u32, mutable: bool, external: &'a mut vk::ExternalMemoryImageCreateInfo<'a>) -> vk::ImageCreateInfo<'a> {
    *external = external.handle_types(HANDLE);
    image_description(width, height, mutable).push_next(external)
}

fn image_description<'a>(width: u32, height: u32, mutable: bool) -> vk::ImageCreateInfo<'a> {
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
}

/// The physical GPU a device is on: the other process must be on it too.
pub(crate) fn device_uuid(device: &wgpu::Device) -> Option<([u8; 16], [u8; 16])> {
    // SAFETY: only read.
    let hal_device = unsafe { device.as_hal::<hal::api::Vulkan>() }?;
    let instance = hal_device.shared_instance().raw_instance();
    let mut id = vk::PhysicalDeviceIDProperties::default();
    let mut props = vk::PhysicalDeviceProperties2::default().push_next(&mut id);
    // SAFETY: the device's own physical device.
    unsafe { instance.get_physical_device_properties2(hal_device.raw_physical_device(), &mut props) };
    #[cfg(windows)]
    let extension = ash::khr::external_memory_win32::NAME;
    #[cfg(target_os = "linux")]
    let extension = ash::khr::external_memory_fd::NAME;
    #[cfg(target_os = "macos")]
    let extension = ash::ext::metal_objects::NAME;
    hal_device.enabled_device_extensions().contains(&extension).then_some((id.device_uuid, id.driver_uuid))
}

/// Check support for the complete external image description.
///
/// # Safety
/// The instance must support Vulkan 1.3 and own this live physical device.
#[cfg(not(target_os = "macos"))]
pub unsafe fn supported(instance: &ash::Instance, physical: vk::PhysicalDevice, width: u32, height: u32, mutable: bool) -> bool {
    let mut external = vk::ExternalMemoryImageCreateInfo::default();
    let info = image_info(width, height, mutable, &mut external);
    let mut ext = vk::PhysicalDeviceExternalImageFormatInfo::default().handle_type(HANDLE);
    let query = vk::PhysicalDeviceImageFormatInfo2::default()
        .format(info.format).ty(info.image_type).tiling(info.tiling).usage(info.usage).flags(info.flags).push_next(&mut ext);
    let mut props = vk::ExternalImageFormatProperties::default();
    let mut out = vk::ImageFormatProperties2::default().push_next(&mut props);
    // SAFETY: a Vulkan 1.3 instance, its physical device and live output structures.
    if unsafe { instance.get_physical_device_image_format_properties2(physical, &query, &mut out) }.is_err() {
        return false;
    }
    let max = out.image_format_properties.max_extent;
    width <= max.width && height <= max.height && props.external_memory_properties.external_memory_features
        .contains(vk::ExternalMemoryFeatureFlags::IMPORTABLE | vk::ExternalMemoryFeatureFlags::EXPORTABLE)
}

/// # Safety
/// The instance must own this physical device and support Vulkan 1.3.
#[cfg(target_os = "macos")]
pub unsafe fn supported(instance: &ash::Instance, physical: vk::PhysicalDevice, width: u32, height: u32, mutable: bool) -> bool {
    let info = image_description(width, height, mutable);
    let props = unsafe { instance.get_physical_device_image_format_properties(
        physical, info.format, info.image_type, info.tiling, info.usage, info.flags) };
    props.is_ok_and(|p| width <= p.max_extent.width && height <= p.max_extent.height)
}

/// The sender finishes its submission before sending a picture or releasing a slot.
///
/// # Safety
/// The image must be live on this device, and cmd must be recording outside a pass.
pub unsafe fn ownership(dev: &ash::Device, cmd: vk::CommandBuffer, image: vk::Image, family: u32, acquire: bool) {
    // MoltenVK wraps the same IOSurface in two local images. No Vulkan
    // external memory changes queue family. Retain the access barriers
    // and the completion-before-handoff protocol on both devices.
    #[cfg(target_os = "macos")]
    let (src, dst) = (vk::QUEUE_FAMILY_IGNORED, vk::QUEUE_FAMILY_IGNORED);
    #[cfg(target_os = "macos")]
    let _ = family;
    #[cfg(not(target_os = "macos"))]
    let (src, dst) = if acquire { (vk::QUEUE_FAMILY_EXTERNAL, family) } else { (family, vk::QUEUE_FAMILY_EXTERNAL) };
    let access = vk::AccessFlags::MEMORY_READ | vk::AccessFlags::MEMORY_WRITE;
    let barrier = vk::ImageMemoryBarrier::default()
        .image(image).subresource_range(range())
        .old_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL).new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
        .src_queue_family_index(src).dst_queue_family_index(dst)
        .src_access_mask(if acquire { vk::AccessFlags::empty() } else { access })
        .dst_access_mask(if acquire { access } else { vk::AccessFlags::empty() });
    let all = vk::PipelineStageFlags::ALL_COMMANDS;
    unsafe { dev.cmd_pipeline_barrier(cmd, all, all, vk::DependencyFlags::empty(), &[], &[], &[barrier]) };
}

pub fn range() -> vk::ImageSubresourceRange {
    vk::ImageSubresourceRange::default().aspect_mask(vk::ImageAspectFlags::COLOR).level_count(1).layer_count(1)
}

pub(crate) fn transfer(device: &wgpu::Device, encoder: &mut wgpu::CommandEncoder, texture: &wgpu::Texture, acquire: bool) -> Result<(), String> {
    // SAFETY: the queue and image belong to this Vulkan device, and wgpu
    // tracks the texture in its handed-off layout across the raw barrier.
    unsafe {
        let hal = device.as_hal::<hal::api::Vulkan>().ok_or("no Vulkan device")?;
        let image = texture.as_hal::<hal::api::Vulkan>().ok_or("no shared image")?;
        encoder.as_hal_mut::<hal::api::Vulkan, _, _>(|encoder| {
            let cmd = encoder.ok_or("no Vulkan encoder")?.raw_handle();
            ownership(hal.raw_device(), cmd, image.raw_handle(), hal.queue_family_index(), acquire);
            Ok(())
        })
    }
}

pub(crate) fn import(device: &wgpu::Device, queue: &wgpu::Queue, (width, height): (u32, u32),
    view_formats: &[wgpu::TextureFormat], handle: Owned, bytes: u64, index: u32) -> Result<wgpu::Texture, String> {
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let mutable = view_formats.iter().any(|f| *f != format);
    // SAFETY: the device remains alive until wgpu drops the imported texture.
    let hal_device = unsafe { device.as_hal::<hal::api::Vulkan>() }.ok_or("a shared picture needs Vulkan")?;
    let dev = hal_device.raw_device().clone();
    // SAFETY: both handles come from the same live HAL device.
    if !unsafe { supported(hal_device.shared_instance().raw_instance(), hal_device.raw_physical_device(), width, height, mutable) } {
        return Err("incompatible external image".into());
    }
    #[cfg(target_os = "macos")]
    let image = {
        if index != 0 { return Err("invalid IOSurface memory type".into()); }
        // SAFETY: the parent passed a dedicated IOSurface to this worker.
        let (image, actual) = unsafe { surface_image(&dev, width, height, mutable, &handle, bytes) }?;
        if actual != bytes {
            unsafe { dev.destroy_image(image, None) };
            return Err("inconsistent IOSurface size".into());
        }
        image
    };
    #[cfg(not(target_os = "macos"))]
    let (image, memory) = {
        let mut external = vk::ExternalMemoryImageCreateInfo::default();
        let image = unsafe { dev.create_image(&image_info(width, height, mutable, &mut external), None) }.map_err(|e| e.to_string())?;
        let needs = unsafe { dev.get_image_memory_requirements(image) };
        if needs.size != bytes || index >= 32 || needs.memory_type_bits & (1 << index) == 0 {
            unsafe { dev.destroy_image(image, None) };
            return Err("incompatible shared allocation".into());
        }
        let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
        #[cfg(windows)]
        let mut from = vk::ImportMemoryWin32HandleInfoKHR::default().handle_type(HANDLE)
            .handle(std::os::windows::io::AsRawHandle::as_raw_handle(&handle) as _);
        #[cfg(target_os = "linux")]
        let mut from = vk::ImportMemoryFdInfoKHR::default().handle_type(HANDLE).fd(std::os::fd::AsRawFd::as_raw_fd(&handle));
        let alloc = vk::MemoryAllocateInfo::default().allocation_size(bytes).memory_type_index(index)
            .push_next(&mut dedicated).push_next(&mut from);
        // SAFETY: the broker exported dedicated memory for this exact image.
        let memory = match unsafe { dev.allocate_memory(&alloc, None) } {
            Ok(memory) => memory,
            Err(e) => {
                unsafe { dev.destroy_image(image, None) };
                return Err(e.to_string());
            }
        };
        // Only a successful POSIX import consumes the handle.
        #[cfg(target_os = "linux")]
        let _ = std::os::fd::IntoRawFd::into_raw_fd(handle);
        if let Err(e) = unsafe { dev.bind_image_memory(image, memory, 0) } {
            unsafe { dev.destroy_image(image, None); dev.free_memory(memory, None); }
            return Err(e.to_string());
        }
        (image, memory)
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
    // memory and its external reference go.
    let owner = dev.clone();
    let dropped = Box::new(move || {
        // SAFETY: wgpu calls this once, when nothing uses the image.
        unsafe {
            owner.destroy_image(image, None);
            #[cfg(not(target_os = "macos"))]
            owner.free_memory(memory, None);
        }
    });
    // SAFETY: the image is this device's, made for `hal_desc`.
    let raw = unsafe { hal_device.texture_from_raw(image, &hal_desc, Some(dropped), hal::vulkan::TextureMemory::External) };
    drop(hal_device);
    let desc = wgpu::TextureDescriptor { label: hal_desc.label, size, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format, usage: USAGE, view_formats, texture_binding_view_dimension: None };
    // SAFETY: the parent cleared every pixel and released this exact layout.
    let texture = unsafe { device.create_texture_from_hal::<hal::api::Vulkan>(raw, &desc, HANDED, true) };
    acquire(device, queue, &texture)?;
    Ok(texture)
}

pub(crate) fn acquire(device: &wgpu::Device, queue: &wgpu::Queue, texture: &wgpu::Texture) -> Result<(), String> {
    let mut encoder = device.create_command_encoder(&Default::default());
    transfer(device, &mut encoder, texture, true)?;
    // wgpu 31 requires separate raw and tracked command buffers.
    let barrier = encoder.finish();
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.transition_resources(std::iter::empty(), std::iter::once(wgpu::TextureTransition { texture, selector: None, state: HANDED }));
    queue.submit([barrier, encoder.finish()]).ok_or("cannot acquire shared image")?;
    Ok(())
}
