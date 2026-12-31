//! Select a Vulkan 1.3 adapter and enable both ways SPIR-V 1.6 compilers
//! implement fragment discard. These two features have no wgpu feature bits.
use ash::vk;
use wgpu::hal::api::Vulkan;

// ash normally dlopens a bare library name. Resolve the Apple silicon
// Homebrew installation explicitly, also in the worker's clean environment.
#[cfg(target_os = "macos")]
pub(super) fn instance(desc: wgpu::InstanceDescriptor) -> Result<wgpu::Instance, String> {
    use wgpu::hal::vulkan::Instance;
    // SAFETY: trusted loader and the instance/extensions from that same loader.
    unsafe {
        let entry = ash::Entry::load_from(crate::share::loader())
            .map_err(|e| format!("Install vulkan-loader and molten-vk: {e}"))?;
        let version = entry.try_enumerate_instance_version().map_err(|e| e.to_string())?
            .unwrap_or(vk::API_VERSION_1_0);
        check_version(version, vk::API_VERSION_1_3)?;
        let flags = desc.flags;
        let extensions = Instance::desired_extensions(&entry, version, flags).map_err(|e| e.to_string())?;
        let names: Vec<_> = extensions.iter().map(|e| e.as_ptr()).collect();
        let app = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_3);
        let info = vk::InstanceCreateInfo::default().application_info(&app)
            .flags(vk::InstanceCreateFlags::ENUMERATE_PORTABILITY_KHR).enabled_extension_names(&names);
        let raw = entry.create_instance(&info, None).map_err(|e| e.to_string())?;
        let hal = Instance::from_raw(entry, raw, version, 0, None, extensions, flags,
            desc.memory_budget_thresholds, false, Default::default(), None, None)
            .map_err(|e| e.to_string())?;
        Ok(wgpu::Instance::from_hal::<Vulkan>(hal))
    }
}

fn check_version(loader: u32, device: u32) -> Result<(), String> {
    for (source, version) in [("loader", loader), ("device", device)] {
        if version < vk::API_VERSION_1_3 {
            return Err(format!(
                "{source} reports Vulkan {}.{}",
                vk::api_version_major(version),
                vk::api_version_minor(version)
            ));
        }
    }
    Ok(())
}

fn compatible(adapter: &wgpu::Adapter) -> Result<(), String> {
    // SAFETY: only query this adapter while wgpu owns both Vulkan handles.
    let hal = unsafe { adapter.as_hal::<Vulkan>() }.ok_or("no Vulkan adapter")?;
    let instance = hal.shared_instance();
    check_version(
        instance.instance_api_version(),
        hal.physical_device_capabilities().properties().api_version,
    )?;
    if !adapter.features().contains(wgpu::Features::PASSTHROUGH_SHADERS) {
        return Err("no SPIR-V passthrough".into());
    }
    let mut features = vk::PhysicalDeviceVulkan13Features::default();
    let mut info = vk::PhysicalDeviceFeatures2::default().push_next(&mut features);
    // SAFETY: the instance owns the physical device and supports the 1.3 query.
    unsafe {
        instance
            .raw_instance()
            .get_physical_device_features2(hal.raw_physical_device(), &mut info)
    };
    if features.shader_demote_to_helper_invocation != vk::TRUE {
        return Err("missing shaderDemoteToHelperInvocation".into());
    }
    if features.shader_terminate_invocation != vk::TRUE {
        return Err("missing shaderTerminateInvocation".into());
    }
    Ok(())
}

/// `software` allows a GPU that is a program (lavapipe, SwiftShader): there
/// a cartridge's shaders are this process's own code, with what a shader
/// does wrong done to this process's memory, so it is the player's to allow.
pub(super) fn adapter(instance: &wgpu::Instance, software: bool) -> Result<wgpu::Adapter, String> {
    let mut adapters = pollster::block_on(instance.enumerate_adapters(wgpu::Backends::VULKAN));
    adapters.sort_by_key(|a| match a.get_info().device_type {
        wgpu::DeviceType::DiscreteGpu => 0,
        wgpu::DeviceType::IntegratedGpu => 1,
        wgpu::DeviceType::VirtualGpu => 2,
        wgpu::DeviceType::Other => 3,
        wgpu::DeviceType::Cpu => 4,
    });
    let mut reasons = Vec::new();
    for adapter in adapters {
        if !software && adapter.get_info().device_type == wgpu::DeviceType::Cpu {
            reasons.push(format!("{}: a software GPU, which runs a game's shaders as the console's own code: start Zeus 2 with --software-gpu to allow it", adapter.get_info().name));
            continue;
        }
        match compatible(&adapter) {
            Ok(()) => return Ok(adapter),
            Err(reason) => reasons.push(format!("{}: {reason}", adapter.get_info().name)),
        }
    }
    if reasons.is_empty() {
        reasons.push("no Vulkan adapters found".into());
    }
    Err(format!(
        "Zeus 2 requires Vulkan 1.3 and SPIR-V 1.6 ({}). Update the Vulkan driver or use a compatible GPU",
        reasons.join(", ")
    ))
}

pub(super) fn open(
    adapter: &wgpu::Adapter,
    desc: &wgpu::DeviceDescriptor<'_>,
) -> Result<(wgpu::Device, wgpu::Queue), String> {
    // SAFETY: the selected adapter passed compatible(). Keep wgpu's own
    // feature chain intact and add just the two supported feature structs.
    // They live through vkCreateDevice, which runs inside open_with_callback.
    let hal = unsafe { adapter.as_hal::<Vulkan>() }.ok_or("no Vulkan adapter")?;
    let mut demote =
        vk::PhysicalDeviceShaderDemoteToHelperInvocationFeatures::default().shader_demote_to_helper_invocation(true);
    let mut terminate =
        vk::PhysicalDeviceShaderTerminateInvocationFeatures::default().shader_terminate_invocation(true);
    #[cfg(target_os = "macos")]
    let metal = unsafe {
        hal.shared_instance().raw_instance().enumerate_device_extension_properties(hal.raw_physical_device())
            .map_err(|e| e.to_string())?.iter().any(|p| p.extension_name_as_c_str() == Ok(ash::ext::metal_objects::NAME))
    };
    let opened = unsafe {
        hal.open_with_callback(
            desc.required_features,
            &desc.required_limits,
            &desc.memory_hints,
            Some(Box::new(|args| {
                #[cfg(target_os = "macos")]
                if metal && !args.extensions.contains(&ash::ext::metal_objects::NAME) {
                    args.extensions.push(ash::ext::metal_objects::NAME);
                }
                *args.create_info = args.create_info.push_next(&mut demote).push_next(&mut terminate);
            })),
        )
    }
    .map_err(|e| format!("cannot open Vulkan 1.3 device {}: {e}", adapter.get_info().name))?;
    drop(hal);
    // SAFETY: opened by this same adapter with the exact wgpu features in desc.
    unsafe { adapter.create_device_from_hal::<Vulkan>(opened, desc) }
        .map_err(|e| format!("cannot open WebGPU on {}: {e}", adapter.get_info().name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_loader_and_device_must_support_vulkan_1_3() {
        let old = vk::make_api_version(0, 1, 2, 999);
        let min = vk::API_VERSION_1_3;
        assert!(
            check_version(old, min)
                .unwrap_err()
                .contains("loader reports Vulkan 1.2")
        );
        assert!(
            check_version(min, old)
                .unwrap_err()
                .contains("device reports Vulkan 1.2")
        );
        check_version(min, min).unwrap();
        check_version(min, vk::make_api_version(0, 1, 4, 0)).unwrap();
    }
}
