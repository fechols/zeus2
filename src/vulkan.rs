//! The console's own Vulkan device, which SDL's renderer draws with, so
//! that a cartridge's pictures are drawn from the memory its process made
//! them in: none is copied between the processes (`zeus_gpu::share`).

use anyhow::{Context, Result, bail, ensure};
use ash::vk::{self, Handle};
use sdl3::sys::{properties::*, render::*, vulkan::*};
use std::ffi::c_void;
use zeus_runtime::ipc::Picture;

#[cfg(windows)]
const MEMORY: &std::ffi::CStr = ash::khr::external_memory_win32::NAME;
#[cfg(unix)]
const MEMORY: &std::ffi::CStr = ash::khr::external_memory_fd::NAME;
#[cfg(windows)]
const HANDLE: vk::ExternalMemoryHandleTypeFlags = vk::ExternalMemoryHandleTypeFlags::OPAQUE_WIN32;
#[cfg(unix)]
const HANDLE: vk::ExternalMemoryHandleTypeFlags = vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD;

pub struct Gpu {
    _entry: ash::Entry,
    instance: ash::Instance,
    physical: vk::PhysicalDevice,
    device: ash::Device,
    family: u32,
    /// Which GPU: a cartridge shares pictures only if it draws on the same.
    pub uuid: [u8; 16],
}

impl Drop for Gpu {
    fn drop(&mut self) {
        // SAFETY: the renderer and every picture are gone before this.
        unsafe {
            self.device.destroy_device(None);
            self.instance.destroy_instance(None);
        }
    }
}

impl Gpu {
    /// The best GPU that can show the window and open shared memory. A
    /// window made for Vulkan must exist (SDL has the loader then).
    pub fn new() -> Result<Gpu> {
        // SAFETY: the system's Vulkan loader, kept as long as its objects.
        let entry = unsafe { ash::Entry::load() }?;
        let mut count = 0;
        // SAFETY: SDL's own list, valid while its video is.
        let names = unsafe { SDL_Vulkan_GetInstanceExtensions(&mut count) };
        ensure!(!names.is_null(), "no Vulkan for a window");
        let app = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_3);
        let mut info = vk::InstanceCreateInfo::default().application_info(&app);
        (info.enabled_extension_count, info.pp_enabled_extension_names) = (count, names);
        // SAFETY: a complete description.
        let instance = unsafe { entry.create_instance(&info, None) }?;
        let chosen = (|| {
            let mut best = None;
            // SAFETY: the instance's own devices, only asked about.
            for physical in unsafe { instance.enumerate_physical_devices() }? {
                let has = |name| unsafe { instance.enumerate_device_extension_properties(physical) }.is_ok_and(|all| all.iter().any(|e| e.extension_name_as_c_str() == Ok(name)));
                if !has(ash::khr::swapchain::NAME) || !has(MEMORY) {
                    continue;
                }
                let families = unsafe { instance.get_physical_device_queue_family_properties(physical) };
                let Some(family) = (0..families.len() as u32).find(|&i| {
                    families[i as usize].queue_flags.contains(vk::QueueFlags::GRAPHICS) && unsafe { SDL_Vulkan_GetPresentationSupport(instance.handle().as_raw() as _, physical.as_raw() as _, i) }
                }) else {
                    continue;
                };
                let mut id = vk::PhysicalDeviceIDProperties::default();
                let mut props = vk::PhysicalDeviceProperties2::default().push_next(&mut id);
                unsafe { instance.get_physical_device_properties2(physical, &mut props) };
                if props.properties.api_version < vk::API_VERSION_1_3 {
                    continue;
                }
                // As the cartridge's WebGPU chooses: the fastest kind first.
                let rank = match props.properties.device_type {
                    vk::PhysicalDeviceType::DISCRETE_GPU => 0,
                    vk::PhysicalDeviceType::INTEGRATED_GPU => 1,
                    vk::PhysicalDeviceType::VIRTUAL_GPU => 2,
                    _ => 3,
                };
                if best.as_ref().is_none_or(|b: &(i32, _, _, _)| rank < b.0) {
                    best = Some((rank, physical, family, id.device_uuid))
                }
            }
            let (_, physical, family, uuid) = best.context("no GPU that shares pictures")?;
            let queues = [vk::DeviceQueueCreateInfo::default().queue_family_index(family).queue_priorities(&[1.])];
            let extensions = [ash::khr::swapchain::NAME.as_ptr(), MEMORY.as_ptr()];
            // SAFETY: a complete description of a device the GPU has.
            let device = unsafe { instance.create_device(physical, &vk::DeviceCreateInfo::default().queue_create_infos(&queues).enabled_extension_names(&extensions), None) }?;
            Ok::<_, anyhow::Error>((physical, device, family, uuid))
        })();
        match chosen {
            Ok((physical, device, family, uuid)) => Ok(Gpu { _entry: entry, instance, physical, device, family, uuid }),
            Err(e) => {
                // SAFETY: made above, used by nothing.
                unsafe { instance.destroy_instance(None) };
                Err(e)
            }
        }
    }

    /// SDL's renderer for the window, drawing with this device.
    pub fn renderer(&self, window: *mut sdl3::sys::video::SDL_Window) -> Result<*mut SDL_Renderer> {
        // SAFETY: SDL's own calls, with handles that outlive the renderer.
        unsafe {
            let props = SDL_CreateProperties();
            SDL_SetPointerProperty(props, SDL_PROP_RENDERER_CREATE_WINDOW_POINTER, window.cast());
            SDL_SetStringProperty(props, SDL_PROP_RENDERER_CREATE_NAME_STRING, c"vulkan".as_ptr());
            SDL_SetPointerProperty(props, SDL_PROP_RENDERER_CREATE_VULKAN_INSTANCE_POINTER, self.instance.handle().as_raw() as *mut c_void);
            SDL_SetPointerProperty(props, SDL_PROP_RENDERER_CREATE_VULKAN_PHYSICAL_DEVICE_POINTER, self.physical.as_raw() as *mut c_void);
            SDL_SetPointerProperty(props, SDL_PROP_RENDERER_CREATE_VULKAN_DEVICE_POINTER, self.device.handle().as_raw() as *mut c_void);
            SDL_SetNumberProperty(props, SDL_PROP_RENDERER_CREATE_VULKAN_GRAPHICS_QUEUE_FAMILY_INDEX_NUMBER, self.family.into());
            SDL_SetNumberProperty(props, SDL_PROP_RENDERER_CREATE_VULKAN_PRESENT_QUEUE_FAMILY_INDEX_NUMBER, self.family.into());
            let renderer = SDL_CreateRendererWithProperties(props);
            SDL_DestroyProperties(props);
            ensure!(!renderer.is_null(), "{}", sdl3::get_error());
            Ok(renderer)
        }
    }

    /// A cartridge's picture, opened: `handle` is this process's now, and
    /// is taken. What the cartridge says of the picture is not trusted
    /// beyond what the GPU's driver checks of it.
    pub fn open(&self, renderer: *mut SDL_Renderer, p: &Picture, handle: u64) -> Result<Shown> {
        let close = |handle: u64| {
            #[cfg(windows)]
            // SAFETY: a handle of this process's that nothing else closes.
            drop(unsafe { <std::os::windows::io::OwnedHandle as std::os::windows::io::FromRawHandle>::from_raw_handle(handle as _) });
            #[cfg(unix)]
            // SAFETY: as above.
            drop(unsafe { <std::os::fd::OwnedFd as std::os::fd::FromRawFd>::from_raw_fd(handle as i32) });
        };
        let dev = &self.device;
        let made = (|| {
            let sizes = 1..=zeus_gpu::share::LARGEST;
            ensure!(sizes.contains(&p.width) && sizes.contains(&p.height) && p.bytes <= 1 << 28, "a shared picture of no size the console shows");
            let mut external = vk::ExternalMemoryImageCreateInfo::default();
            // SAFETY: a complete description, the same the cartridge's side made its image by.
            let image = unsafe { dev.create_image(&zeus_gpu::share::image_info(p.width, p.height, p.mutable, &mut external), None) }?;
            let mut shown = Shown { image, memory: vk::DeviceMemory::null(), texture: std::ptr::null_mut(), device: dev.clone(), width: p.width, height: p.height };
            // SAFETY: the image and the device's physical device are this instance's.
            let (needs, types) = unsafe { (dev.get_image_memory_requirements(image), self.instance.get_physical_device_memory_properties(self.physical)) };
            // The same image on the same GPU needs the same memory: any
            // other size is not the allocation the cartridge's side made.
            ensure!(needs.size == p.bytes, "a shared picture needs {} bytes here and has {}", needs.size, p.bytes);
            let index = (0..types.memory_type_count)
                .find(|&i| needs.memory_type_bits & (1 << i) != 0 && types.memory_types[i as usize].property_flags.contains(vk::MemoryPropertyFlags::DEVICE_LOCAL))
                .context("no memory of the GPU's own for a shared picture")?;
            let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
            #[cfg(windows)]
            let mut from = vk::ImportMemoryWin32HandleInfoKHR::default().handle_type(HANDLE).handle(handle as _);
            #[cfg(unix)]
            let mut from = vk::ImportMemoryFdInfoKHR::default().handle_type(HANDLE).fd(handle as i32);
            let alloc = vk::MemoryAllocateInfo::default().allocation_size(p.bytes).memory_type_index(index).push_next(&mut dedicated).push_next(&mut from);
            // SAFETY: memory of the same image made the same way.
            shown.memory = unsafe { dev.allocate_memory(&alloc, None) }?;
            Ok(shown)
        })();
        // A file descriptor is the memory's once it is opened; an NT handle stays ours.
        if cfg!(windows) || made.is_err() {
            close(handle)
        }
        let mut shown = made?;
        // SAFETY: both are this device's; the texture is SDL's view of the image, which stays ours.
        unsafe {
            dev.bind_image_memory(shown.image, shown.memory, 0)?;
            let props = SDL_CreateProperties();
            SDL_SetNumberProperty(props, SDL_PROP_TEXTURE_CREATE_FORMAT_NUMBER, sdl3::sys::pixels::SDL_PIXELFORMAT_ABGR8888.0.into());
            SDL_SetNumberProperty(props, SDL_PROP_TEXTURE_CREATE_ACCESS_NUMBER, SDL_TEXTUREACCESS_STATIC.0.into());
            SDL_SetNumberProperty(props, SDL_PROP_TEXTURE_CREATE_WIDTH_NUMBER, p.width.into());
            SDL_SetNumberProperty(props, SDL_PROP_TEXTURE_CREATE_HEIGHT_NUMBER, p.height.into());
            SDL_SetNumberProperty(props, SDL_PROP_TEXTURE_CREATE_VULKAN_TEXTURE_NUMBER, shown.image.as_raw() as i64);
            shown.texture = SDL_CreateTextureWithProperties(renderer, props);
            SDL_DestroyProperties(props);
            if shown.texture.is_null() {
                bail!("{}", sdl3::get_error())
            }
            SDL_SetTextureBlendMode(shown.texture, sdl3::sys::blendmode::SDL_BLENDMODE_NONE);
        }
        Ok(shown)
    }
}

/// A cartridge's picture as the console draws it.
pub struct Shown {
    image: vk::Image,
    memory: vk::DeviceMemory,
    pub texture: *mut SDL_Texture,
    device: ash::Device,
    pub width: u32,
    pub height: u32,
}

impl Drop for Shown {
    fn drop(&mut self) {
        // SAFETY: SDL is done with a texture it destroys; the rest is ours.
        unsafe {
            if !self.texture.is_null() {
                SDL_DestroyTexture(self.texture)
            }
            self.device.destroy_image(self.image, None);
            self.device.free_memory(self.memory, None);
        }
    }
}
