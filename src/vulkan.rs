//! The presenter allocates private, dedicated images. Nothing returned by
//! the game is ever passed to a platform handle or Vulkan import API.

use anyhow::{Context, Result, bail, ensure};
use ash::vk::{self, Handle};
use sdl3::sys::{properties::*, render::*, vulkan::*};
use std::ffi::c_void;
use zeus_runtime::ipc::{Picture, Surface};
use zeus_gpu::share::{self, Owned, SLOTS};

#[cfg(windows)]
const MEMORY: &std::ffi::CStr = ash::khr::external_memory_win32::NAME;
#[cfg(target_os = "linux")]
const MEMORY: &std::ffi::CStr = ash::khr::external_memory_fd::NAME;
#[cfg(windows)]
const HANDLE: vk::ExternalMemoryHandleTypeFlags = vk::ExternalMemoryHandleTypeFlags::OPAQUE_WIN32;
#[cfg(target_os = "linux")]
const HANDLE: vk::ExternalMemoryHandleTypeFlags = vk::ExternalMemoryHandleTypeFlags::OPAQUE_FD;

#[cfg(target_os = "macos")]
const MEMORY: &std::ffi::CStr = ash::ext::metal_objects::NAME;

pub struct Gpu {
    _entry: ash::Entry,
    instance: ash::Instance,
    physical: vk::PhysicalDevice,
    device: ash::Device,
    family: u32,
    /// Which GPU: a cartridge shares pictures only if it draws on the same.
    pub uuid: ([u8; 16], [u8; 16]),
    pool: vk::CommandPool,
}

impl Drop for Gpu {
    fn drop(&mut self) {
        // SAFETY: the renderer and every picture are gone before this.
        unsafe {
            self.device.destroy_command_pool(self.pool, None);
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
        #[cfg(not(target_os = "macos"))]
        let entry = unsafe { ash::Entry::load() }?;
        #[cfg(target_os = "macos")]
        let entry = unsafe { ash::Entry::load_from(share::loader()) }?;
        let mut count = 0;
        // SAFETY: SDL's own list, valid while its video is.
        let names = unsafe { SDL_Vulkan_GetInstanceExtensions(&mut count) };
        ensure!(!names.is_null(), "no Vulkan for a window");
        let app = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_3);
        let mut info = vk::InstanceCreateInfo::default().application_info(&app);
        (info.enabled_extension_count, info.pp_enabled_extension_names) = (count, names);
        #[cfg(not(target_os = "macos"))]
        // SAFETY: a complete description.
        let instance = unsafe { entry.create_instance(&info, None) }?;
        #[cfg(target_os = "macos")]
        let instance = {
            // Metal can wait for a drawable for a whole refresh period. Submit
            // on MoltenVK's queue so the SDL thread can service 120 Hz input
            // while Zeus_SDLReady polls the previous frame's fence.
            let asynchronous = vk::FALSE;
            let settings = [vk::LayerSettingEXT {
                value_count: 1,
                p_values: (&raw const asynchronous).cast(),
                ..vk::LayerSettingEXT::default().layer_name(c"MoltenVK")
                    .setting_name(c"MVK_CONFIG_SYNCHRONOUS_QUEUE_SUBMITS")
                    .ty(vk::LayerSettingTypeEXT::BOOL32)
            }];
            let mut layer = vk::LayerSettingsCreateInfoEXT::default().settings(&settings);
            // SAFETY: SDL owns the list through instance creation.
            let mut extensions = unsafe { std::slice::from_raw_parts(names, count as usize) }.to_vec();
            extensions.extend([ash::khr::portability_enumeration::NAME.as_ptr(),
                               ash::ext::layer_settings::NAME.as_ptr()]);
            info = info.enabled_extension_names(&extensions).push_next(&mut layer)
                .flags(vk::InstanceCreateFlags::ENUMERATE_PORTABILITY_KHR);
            // SAFETY: all pointers, including the setting value, are live.
            unsafe { entry.create_instance(&info, None) }?
        };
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
                    best = Some((rank, physical, family, (id.device_uuid, id.driver_uuid)))
                }
            }
            let (_, physical, family, uuid) = best.context("no GPU that shares pictures")?;
            let queues = [vk::DeviceQueueCreateInfo::default().queue_family_index(family).queue_priorities(&[1.])];
            let extensions = [
                ash::khr::swapchain::NAME.as_ptr(), MEMORY.as_ptr(),
                #[cfg(target_os = "macos")]
                ash::khr::portability_subset::NAME.as_ptr(),
            ];
            // SAFETY: a complete description of a device the GPU has.
            let device = unsafe { instance.create_device(physical, &vk::DeviceCreateInfo::default().queue_create_infos(&queues).enabled_extension_names(&extensions), None) }?;
            let pool = match unsafe { device.create_command_pool(&vk::CommandPoolCreateInfo::default()
                .queue_family_index(family).flags(vk::CommandPoolCreateFlags::TRANSIENT), None) } {
                Ok(pool) => pool,
                Err(e) => { unsafe { device.destroy_device(None) }; return Err(e.into()); }
            };
            Ok::<_, anyhow::Error>((physical, device, family, uuid, pool))
        })();
        match chosen {
            Ok((physical, device, family, uuid, pool)) => Ok(Gpu { _entry: entry, instance, physical, device, family, uuid, pool }),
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

    fn allocate(&self, renderer: *mut SDL_Renderer, p: Surface, id: Picture, budget: u64) -> Result<(Shown, Owned, u64, u32)> {
        let dev = &self.device;
        #[cfg(target_os = "macos")]
        let (mut shown, handle, bytes, index) = {
            unsafe extern "C" {
                fn zeus_surface(width: u32, height: u32) -> u32;
            }
            ensure!(u64::from(p.width) * u64::from(p.height) * 4 <= budget, "shared image budget exceeded");
            // SAFETY: the console creates a fresh private IOSurface. The
            // importer checks the actual padded allocation against the budget.
            let handle = unsafe { Owned::from_port(zeus_surface(p.width, p.height)) }?;
            let (image, bytes) = unsafe {
                share::surface_image(dev, p.width, p.height, p.mutable, &handle, budget)
            }.map_err(anyhow::Error::msg)?;
            (Shown { id, image, memory: vk::DeviceMemory::null(), texture: std::ptr::null_mut(),
                device: dev.clone(), width: p.width, height: p.height }, handle, bytes, 0)
        };
        #[cfg(not(target_os = "macos"))]
        let (mut shown, handle, bytes, index) = {
            let mut external = vk::ExternalMemoryImageCreateInfo::default();
            // SAFETY: all parameters except bounded dimensions and the sRGB view
            // flag are fixed by the console. No worker-owned memory is imported.
            let image = unsafe { dev.create_image(&share::image_info(p.width, p.height, p.mutable, &mut external), None) }?;
            let mut shown = Shown { id, image, memory: vk::DeviceMemory::null(), texture: std::ptr::null_mut(),
                device: dev.clone(), width: p.width, height: p.height };
            let (needs, types) = unsafe { (dev.get_image_memory_requirements(image), self.instance.get_physical_device_memory_properties(self.physical)) };
            ensure!(needs.size > 0 && needs.size <= budget, "shared image budget exceeded");
            let index = (0..types.memory_type_count)
                .find(|&i| needs.memory_type_bits & (1 << i) != 0 && types.memory_types[i as usize].property_flags.contains(vk::MemoryPropertyFlags::DEVICE_LOCAL))
                .context("no device-local image memory")?;
            let mut dedicated = vk::MemoryDedicatedAllocateInfo::default().image(image);
            let mut export = vk::ExportMemoryAllocateInfo::default().handle_types(HANDLE);
            let alloc = vk::MemoryAllocateInfo::default().allocation_size(needs.size).memory_type_index(index)
                .push_next(&mut dedicated).push_next(&mut export);
            // SAFETY: one allocation per image, never suballocated with console data.
            let handle = unsafe {
                shown.memory = dev.allocate_memory(&alloc, None)?;
                dev.bind_image_memory(image, shown.memory, 0)?;
                #[cfg(windows)]
                {
                    use std::os::windows::io::FromRawHandle;
                    let raw = ash::khr::external_memory_win32::Device::new(&self.instance, dev).get_memory_win32_handle(
                        &vk::MemoryGetWin32HandleInfoKHR::default().memory(shown.memory).handle_type(HANDLE))?;
                    Owned::from_raw_handle(raw as _)
                }
                #[cfg(target_os = "linux")]
                {
                    use std::os::fd::FromRawFd;
                    let raw = ash::khr::external_memory_fd::Device::new(&self.instance, dev).get_memory_fd(
                        &vk::MemoryGetFdInfoKHR::default().memory(shown.memory).handle_type(HANDLE))?;
                    Owned::from_raw_fd(raw)
                }
            };
            (shown, handle, needs.size, index)
        };
        // SAFETY: SDL wraps only the console-created image. The renderer
        // and device outlive Shown.
        unsafe {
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
        Ok((shown, handle, bytes, index))
    }

    /// Called only on the SDL thread. Submissions contain no waits on game
    /// objects. Completion of our own queue precedes the release ack.
    fn submit(&self, record: impl FnOnce(vk::CommandBuffer)) -> Result<()> {
        let dev = &self.device;
        // SAFETY: serialized with SDL on its graphics queue. Each command
        // buffer stays live through completion on that queue.
        unsafe {
            let queue = dev.get_device_queue(self.family, 0);
            let info = vk::CommandBufferAllocateInfo::default().command_pool(self.pool)
                .level(vk::CommandBufferLevel::PRIMARY).command_buffer_count(1);
            let cmds = dev.allocate_command_buffers(&info)?;
            let result = (|| -> Result<()> {
                dev.begin_command_buffer(cmds[0], &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT))?;
                record(cmds[0]);
                dev.end_command_buffer(cmds[0])?;
                dev.queue_submit(queue, &[vk::SubmitInfo::default().command_buffers(&cmds)], vk::Fence::null())?;
                dev.queue_wait_idle(queue)?;
                Ok(())
            })();
            dev.free_command_buffers(self.pool, &cmds);
            result
        }
    }

    pub fn handoff(&self, old: Option<&Shown>, next: Option<&Shown>) -> Result<()> {
        if old.is_none() && next.is_none() { return Ok(()); }
        ensure!(old.zip(next).is_none_or(|(a, b)| a.id != b.id), "picture slot still on display");
        // SAFETY: SDL's previous submission has completed. Only the next
        // image is acquired, and the previous one is released exactly once.
        self.submit(|cmd| unsafe {
            if let Some(p) = old { share::ownership(&self.device, cmd, p.image, self.family, false); }
            if let Some(p) = next { share::ownership(&self.device, cmd, p.image, self.family, true); }
        })
    }

    /// # Safety
    /// The SDL renderer must use this device and outlive all returned textures.
    pub unsafe fn ring(&self, renderer: *mut SDL_Renderer, desc: Surface, generation: u64, budget: u64) -> Result<(Vec<Shown>, share::Grant)> {
        // SAFETY: both handles belong to this live device.
        ensure!(desc.valid() && unsafe { share::supported(&self.instance, self.physical, desc.width, desc.height, desc.mutable) },
            "unsupported shared surface");
        let mut images = Vec::with_capacity(SLOTS);
        let mut handles = Vec::with_capacity(SLOTS);
        let mut allocation = None;
        for slot in 0..SLOTS {
            let id = Picture { generation, slot: slot as u32 };
            let (image, handle, bytes, kind) = self.allocate(renderer, desc, id, budget / SLOTS as u64)?;
            ensure!(*allocation.get_or_insert((bytes, kind)) == (bytes, kind), "inconsistent ring");
            images.push(image);
            handles.push(handle);
        }
        // Clear on the parent queue *before* any handle is sent to the worker.
        self.submit(|cmd| unsafe {
            let dev = &self.device;
            let all = vk::PipelineStageFlags::ALL_COMMANDS;
            for p in &images {
                let mut barrier = vk::ImageMemoryBarrier::default().image(p.image).subresource_range(share::range())
                    .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED).dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
                    .old_layout(vk::ImageLayout::UNDEFINED).new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                    .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE);
                dev.cmd_pipeline_barrier(cmd, all, all, vk::DependencyFlags::empty(), &[], &[], &[barrier]);
                dev.cmd_clear_color_image(cmd, p.image, vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                    &vk::ClearColorValue { float32: [0., 0., 0., 1.] }, &[share::range()]);
                barrier = barrier.old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL).new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                    .src_access_mask(vk::AccessFlags::TRANSFER_WRITE).dst_access_mask(vk::AccessFlags::SHADER_READ);
                dev.cmd_pipeline_barrier(cmd, all, all, vk::DependencyFlags::empty(), &[], &[], &[barrier]);
                share::ownership(dev, cmd, p.image, self.family, false);
            }
        })?;
        let (bytes, memory_type) = allocation.context("empty ring")?;
        Ok((images, share::Grant { generation, bytes, memory_type, handles: handles.try_into().unwrap() }))
    }
}

/// A cartridge's picture as the console draws it.
pub struct Shown {
    pub id: Picture,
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
            if self.memory != vk::DeviceMemory::null() {
                self.device.free_memory(self.memory, None);
            }
        }
    }
}
