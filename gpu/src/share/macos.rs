//! The right names a private IOSurface, never a global surface ID.
use ash::vk;
use std::{ffi::c_void, io};

#[link(name = "IOSurface", kind = "framework")]
unsafe extern "C" {
    fn IOSurfaceLookupFromMachPort(port: u32) -> vk::IOSurfaceRef;
    fn IOSurfaceGetWidth(surface: vk::IOSurfaceRef) -> usize;
    fn IOSurfaceGetHeight(surface: vk::IOSurfaceRef) -> usize;
    fn IOSurfaceGetBytesPerElement(surface: vk::IOSurfaceRef) -> usize;
    fn IOSurfaceGetBytesPerRow(surface: vk::IOSurfaceRef) -> usize;
    fn IOSurfaceGetAllocSize(surface: vk::IOSurfaceRef) -> usize;
    fn IOSurfaceGetPixelFormat(surface: vk::IOSurfaceRef) -> u32;
    fn IOSurfaceGetPlaneCount(surface: vk::IOSurfaceRef) -> usize;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(object: *const c_void);
    static mach_task_self_: u32;
    fn mach_port_deallocate(task: u32, port: u32) -> i32;
}

#[derive(Debug)]
pub struct Owned(u32);
impl Owned {
    /// # Safety
    /// The caller transfers one send right or a null port on failure.
    pub unsafe fn from_port(port: u32) -> io::Result<Self> {
        if port == 0 || port == u32::MAX {
            return Err(io::Error::other("invalid IOSurface port"));
        }
        Ok(Self(port))
    }

    pub fn port(&self) -> u32 {
        self.0
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: this object owns exactly one reference to the right.
        unsafe {
            mach_port_deallocate(mach_task_self_, self.0);
        }
    }
}

/// Make a local Vulkan view of the same storage in each process.
/// VK_EXT_metal_objects associates the memory during image creation.
///
/// # Safety
/// The device must have enabled VK_EXT_metal_objects and the caller owns
/// the returned image until destroyed on this same device.
pub unsafe fn surface_image(
    device: &ash::Device,
    width: u32,
    height: u32,
    mutable: bool,
    port: &Owned,
    budget: u64,
) -> Result<(vk::Image, u64), String> {
    // SAFETY: a successful lookup returns a retained IOSurface.
    unsafe {
        let surface = IOSurfaceLookupFromMachPort(port.0);
        if surface.is_null() {
            return Err("IOSurface import failed".into());
        }
        let bytes = IOSurfaceGetAllocSize(surface) as u64;
        let row = IOSurfaceGetBytesPerRow(surface) as u64;
        let result = if super::valid_size(width, height)
            && IOSurfaceGetWidth(surface) == width as usize
            && IOSurfaceGetHeight(surface) == height as usize
            && IOSurfaceGetBytesPerElement(surface) == 4
            && IOSurfaceGetPixelFormat(surface) == u32::from_be_bytes(*b"RGBA")
            && IOSurfaceGetPlaneCount(surface) == 0
            && row >= width as u64 * 4
            && row.saturating_mul(height as u64) <= bytes
            && bytes <= budget
        {
            let mut import = vk::ImportMetalIOSurfaceInfoEXT::default().io_surface(surface);
            let info = super::image_description(width, height, mutable).push_next(&mut import);
            device
                .create_image(&info, None)
                .map(|image| (image, bytes))
                .map_err(|e| e.to_string())
        } else {
            Err("incompatible IOSurface or image budget exceeded".into())
        };
        CFRelease(surface.cast());
        result
    }
}
