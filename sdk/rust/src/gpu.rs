//! GPU handles own one reference. Descriptor pointers are used only while submitting.
use super::{Error, Promise, Result};
use crate::sys::*;
use std::{ffi::c_void, ptr::null};
macro_rules! handle {
    ($name:ident,$raw:ident,$release:ident) => {
        pub struct $name($raw);
        impl $name {
            #[allow(dead_code)]
            pub(crate) fn adopt(raw: $raw) -> Result<Self> {
                if raw.is_null() {
                    Err(Error(WEB_REFUSED))
                } else {
                    Ok(Self(raw))
                }
            }
            pub fn raw(&self) -> $raw {
                self.0
            }
        }
        impl Drop for $name {
            fn drop(&mut self) {
                unsafe { $release(self.0) }
            }
        }
    };
}
handle!(Adapter, WGPUAdapter, wgpuAdapterRelease);
handle!(BindGroup, WGPUBindGroup, wgpuBindGroupRelease);
handle!(
    BindGroupLayout,
    WGPUBindGroupLayout,
    wgpuBindGroupLayoutRelease
);
handle!(Buffer, WGPUBuffer, wgpuBufferRelease);
handle!(CommandBuffer, WGPUCommandBuffer, wgpuCommandBufferRelease);
handle!(
    CommandEncoder,
    WGPUCommandEncoder,
    wgpuCommandEncoderRelease
);
handle!(
    ComputePassEncoder,
    WGPUComputePassEncoder,
    wgpuComputePassEncoderRelease
);
handle!(
    ComputePipeline,
    WGPUComputePipeline,
    wgpuComputePipelineRelease
);
handle!(Device, WGPUDevice, wgpuDeviceRelease);
handle!(
    ExternalTexture,
    WGPUExternalTexture,
    wgpuExternalTextureRelease
);
handle!(Instance, WGPUInstance, wgpuInstanceRelease);
handle!(
    PipelineLayout,
    WGPUPipelineLayout,
    wgpuPipelineLayoutRelease
);
handle!(QuerySet, WGPUQuerySet, wgpuQuerySetRelease);
handle!(Queue, WGPUQueue, wgpuQueueRelease);
handle!(RenderBundle, WGPURenderBundle, wgpuRenderBundleRelease);
handle!(
    RenderBundleEncoder,
    WGPURenderBundleEncoder,
    wgpuRenderBundleEncoderRelease
);
handle!(
    RenderPassEncoder,
    WGPURenderPassEncoder,
    wgpuRenderPassEncoderRelease
);
handle!(
    RenderPipeline,
    WGPURenderPipeline,
    wgpuRenderPipelineRelease
);
handle!(Sampler, WGPUSampler, wgpuSamplerRelease);
handle!(ShaderModule, WGPUShaderModule, wgpuShaderModuleRelease);
handle!(Surface, WGPUSurface, wgpuSurfaceRelease);
handle!(Texture, WGPUTexture, wgpuTextureRelease);
handle!(TextureView, WGPUTextureView, wgpuTextureViewRelease);
fn submit<T>(start: impl FnOnce(*mut c_void) -> WGPUFuture) -> Promise<T> {
    let p = Promise::new();
    let raw = Box::into_raw(Box::new(Promise(p.0.clone())));
    if start(raw.cast()).id == 0 {
        unsafe { drop(Box::from_raw(raw)) };
        p.finish(Err(Error(WEB_BUSY)));
    }
    p
}
unsafe fn complete<T>(ctx: *mut c_void, r: Result<T>) {
    let handle = unsafe { Box::from_raw(ctx.cast::<Promise<T>>()) };
    handle.finish(r);
}
macro_rules! request {
    ($info:ident,$fn:ident,$obj:expr,$desc:expr,$ty:ident,$raw:ident) => {{
        unsafe extern "C" fn callback(
            status: u32,
            raw: $raw,
            _: WGPUStringView,
            p: *mut c_void,
            _: *mut c_void,
        ) {
            unsafe {
                complete(
                    p,
                    if status == 1 {
                        $ty::adopt(raw)
                    } else {
                        Err(Error(status))
                    },
                )
            }
        }
        submit(|p| unsafe {
            $fn(
                $obj,
                $desc,
                $info {
                    mode: WGPUCallbackMode_AllowProcessEvents,
                    callback: Some(callback),
                    userdata1: p,
                    ..Default::default()
                },
            )
        })
    }};
}
impl Instance {
    pub fn new() -> Result<Self> {
        Self::adopt(unsafe { wgpuCreateInstance(null()) })
    }
    pub fn adapter(&self) -> Promise<Adapter> {
        request!(
            WGPURequestAdapterCallbackInfo,
            wgpuInstanceRequestAdapter,
            self.0,
            null(),
            Adapter,
            WGPUAdapter
        )
    }
    pub fn surface(&self) -> Result<Surface> {
        Surface::adopt(unsafe { wgpuInstanceCreateSurface(self.0, &Default::default()) })
    }
}
impl Adapter {
    pub fn device(&self) -> Promise<Device> {
        request!(
            WGPURequestDeviceCallbackInfo,
            wgpuAdapterRequestDevice,
            self.0,
            null(),
            Device,
            WGPUDevice
        )
    }
}
impl Adapter {
    pub fn has_feature(&self, feature: WGPUFeatureName) -> bool {
        unsafe { wgpuAdapterHasFeature(self.0, feature) != 0 }
    }
    /// A device with these features, each of which the adapter has. What the
    /// device reports that nothing catches is written to standard error.
    pub fn device_with_features(&self, features: &[WGPUFeatureName]) -> Promise<Device> {
        unsafe extern "C" fn uncaptured(
            _: *const WGPUDevice,
            _: WGPUErrorType,
            message: WGPUStringView,
            _: *mut c_void,
            _: *mut c_void,
        ) {
            let text = unsafe { std::slice::from_raw_parts(message.data.cast::<u8>(), message.length) };
            eprintln!("WebGPU: {}", String::from_utf8_lossy(text));
        }
        let desc = WGPUDeviceDescriptor {
            requiredFeatureCount: features.len(),
            requiredFeatures: features.as_ptr(),
            uncapturedErrorCallbackInfo: WGPUUncapturedErrorCallbackInfo {
                callback: Some(uncaptured),
                ..Default::default()
            },
            ..Default::default()
        };
        request!(
            WGPURequestDeviceCallbackInfo,
            wgpuAdapterRequestDevice,
            self.0,
            &desc,
            Device,
            WGPUDevice
        )
    }
}
fn auto_entry() -> WGPUStringView {
    WGPUStringView {
        data: null(),
        length: usize::MAX,
    }
}
impl Device {
    pub fn lost(&self) -> Promise<WGPUDeviceLostReason> {
        Promise::wrap(unsafe { webDeviceLost(self.0) }, |p| {
            Ok(unsafe { webPromiseGetNumber(p) } as u32)
        })
    }
    pub fn destroy(&self) {
        unsafe { wgpuDeviceDestroy(self.0) }
    }

    pub fn push_error_scope(&self, filter: WGPUErrorFilter) {
        unsafe { wgpuDevicePushErrorScope(self.0, filter) }
    }
    pub fn texture(
        &self,
        width: u32,
        height: u32,
        format: WGPUTextureFormat,
        usage: WGPUTextureUsage,
    ) -> Result<Texture> {
        let desc = WGPUTextureDescriptor {
            size: WGPUExtent3D {
                width,
                height,
                depthOrArrayLayers: 1,
            },
            format,
            usage,
            dimension: WGPUTextureDimension_2D,
            mipLevelCount: 1,
            sampleCount: 1,
            ..Default::default()
        };
        Texture::adopt(unsafe { wgpuDeviceCreateTexture(self.0, &desc) })
    }

    pub fn queue(&self) -> Result<Queue> {
        Queue::adopt(unsafe { wgpuDeviceGetQueue(self.0) })
    }
    pub fn compute_pipeline(&self, module: &ShaderModule) -> Promise<ComputePipeline> {
        let desc = WGPUComputePipelineDescriptor {
            compute: WGPUComputeState {
                module: module.0,
                entryPoint: auto_entry(),
                ..Default::default()
            },
            ..Default::default()
        };
        request!(
            WGPUCreateComputePipelineAsyncCallbackInfo,
            wgpuDeviceCreateComputePipelineAsync,
            self.0,
            &desc,
            ComputePipeline,
            WGPUComputePipeline
        )
    }
    pub fn render_pipeline(
        &self,
        vertex: &ShaderModule,
        fragment: &ShaderModule,
        format: WGPUTextureFormat,
    ) -> Promise<RenderPipeline> {
        let target = WGPUColorTargetState {
            format,
            writeMask: 15,
            ..Default::default()
        };
        let fs = WGPUFragmentState {
            module: fragment.0,
            entryPoint: auto_entry(),
            targets: &target,
            targetCount: 1,
            ..Default::default()
        };
        let desc = WGPURenderPipelineDescriptor {
            vertex: WGPUVertexState {
                module: vertex.0,
                entryPoint: auto_entry(),
                ..Default::default()
            },
            fragment: &fs,
            primitive: WGPUPrimitiveState {
                topology: WGPUPrimitiveTopology_TriangleList,
                ..Default::default()
            },
            multisample: WGPUMultisampleState {
                count: 1,
                mask: u32::MAX,
                ..Default::default()
            },
            ..Default::default()
        };
        request!(
            WGPUCreateRenderPipelineAsyncCallbackInfo,
            wgpuDeviceCreateRenderPipelineAsync,
            self.0,
            &desc,
            RenderPipeline,
            WGPURenderPipeline
        )
    }
    pub fn shader(&self, code: &[u32]) -> Result<ShaderModule> {
        let mut spirv = WGPUShaderSourceSPIRV {
            code: code.as_ptr(),
            codeSize: code.len() as u32,
            ..Default::default()
        };
        spirv.chain.sType = WGPUSType_ShaderSourceSPIRV;
        let desc = WGPUShaderModuleDescriptor {
            nextInChain: &mut spirv.chain,
            ..Default::default()
        };
        ShaderModule::adopt(unsafe { wgpuDeviceCreateShaderModule(self.0, &desc) })
    }
    pub fn pop_error_scope(&self) -> Promise<u32> {
        unsafe extern "C" fn cb(
            status: u32,
            kind: u32,
            _: WGPUStringView,
            p: *mut c_void,
            _: *mut c_void,
        ) {
            unsafe {
                complete(
                    p,
                    if status == 1 {
                        Ok(kind)
                    } else {
                        Err(Error(status))
                    },
                )
            }
        }
        submit(|p| unsafe {
            wgpuDevicePopErrorScope(
                self.0,
                WGPUPopErrorScopeCallbackInfo {
                    mode: WGPUCallbackMode_AllowProcessEvents,
                    callback: Some(cb),
                    userdata1: p,
                    ..Default::default()
                },
            )
        })
    }
    pub fn buffer(&self, size: u64, usage: WGPUBufferUsage) -> Result<Buffer> {
        Buffer::adopt(unsafe {
            wgpuDeviceCreateBuffer(
                self.0,
                &WGPUBufferDescriptor {
                    size,
                    usage,
                    ..Default::default()
                },
            )
        })
    }
}
unsafe extern "C" fn status(s: u32, _: WGPUStringView, p: *mut c_void, _: *mut c_void) {
    unsafe { complete(p, if s == 1 { Ok(()) } else { Err(Error(s)) }) }
}
impl Surface {
    /// The configuration and its view formats are snapshotted on entry.
    pub fn configure_async(
        &self,
        device: &Device,
        mut config: WGPUSurfaceConfiguration,
        formats: &[WGPUTextureFormat],
    ) -> Promise<()> {
        config.device = device.raw();
        config.nextInChain = std::ptr::null_mut();
        config.viewFormatCount = formats.len();
        config.viewFormats = formats.as_ptr();
        super::unit(unsafe { webSurfaceConfigureAsync(self.0, &config) })
    }
}
impl Queue {
    pub fn write_buffer_async(
        &self,
        dest: &Buffer,
        offset: u64,
        source: &super::Buffer,
        start: usize,
        size: usize,
    ) -> Promise<()> {
        super::unit(unsafe {
            webQueueWriteBufferAsync(self.0, dest.0, offset, source.0.0, start, size)
        })
    }
    pub fn write_texture_async(
        &self,
        texture: &Texture,
        mut to: WGPUTexelCopyTextureInfo,
        source: &super::Buffer,
        layout: WGPUTexelCopyBufferLayout,
        extent: WGPUExtent3D,
    ) -> Promise<()> {
        to.texture = texture.0;
        super::unit(unsafe { webQueueWriteTextureAsync(self.0, &to, source.0.0, &layout, &extent) })
    }
    pub fn write(&self, buffer: &Buffer, offset: u64, bytes: &[u8]) {
        unsafe {
            wgpuQueueWriteBuffer(self.0, buffer.0, offset, bytes.as_ptr().cast(), bytes.len())
        }
    }
    pub fn submitted(&self) -> Promise<()> {
        submit(|p| unsafe {
            wgpuQueueOnSubmittedWorkDone(
                self.0,
                WGPUQueueWorkDoneCallbackInfo {
                    mode: WGPUCallbackMode_AllowProcessEvents,
                    callback: Some(status),
                    userdata1: p,
                    ..Default::default()
                },
            )
        })
    }
}
/// An exclusive mapping guard automatically unmaps the buffer on drop.
pub struct Mapping<'a>(&'a mut Buffer);
impl Drop for Mapping<'_> {
    fn drop(&mut self) {
        self.0.unmap()
    }
}
impl Mapping<'_> {
    pub fn read(&self, offset: usize, out: &mut [u8]) -> Result<()> {
        let result = unsafe {
            wgpuBufferReadMappedRange(self.0.0, offset, out.as_mut_ptr().cast(), out.len())
        };
        if result == WGPUStatus_Success {
            Ok(())
        } else {
            Err(Error(WEB_REFUSED))
        }
    }
    pub fn write(&mut self, offset: usize, data: &[u8]) -> Result<()> {
        let result = unsafe {
            wgpuBufferWriteMappedRange(self.0.0, offset, data.as_ptr().cast(), data.len())
        };
        if result == WGPUStatus_Success {
            Ok(())
        } else {
            Err(Error(WEB_REFUSED))
        }
    }
}
impl Buffer {
    pub async fn mapped(
        &mut self,
        mode: WGPUMapMode,
        offset: usize,
        len: usize,
    ) -> Result<Mapping<'_>> {
        // Construct the guard first so cancellation also unmaps a pending request.
        let guard = Mapping(self);
        guard.0.map(mode, offset, len).await?;
        Ok(guard)
    }
    pub fn map(&self, mode: WGPUMapMode, offset: usize, len: usize) -> Promise<()> {
        submit(|p| unsafe {
            wgpuBufferMapAsync(
                self.0,
                mode,
                offset,
                len,
                WGPUBufferMapCallbackInfo {
                    mode: WGPUCallbackMode_AllowProcessEvents,
                    callback: Some(status),
                    userdata1: p,
                    ..Default::default()
                },
            )
        })
    }
    pub fn unmap(&self) {
        unsafe { wgpuBufferUnmap(self.0) }
    }
}
impl ShaderModule {
    pub fn compilation_info(&self) -> Promise<usize> {
        unsafe extern "C" fn cb(
            s: u32,
            info: *const WGPUCompilationInfo,
            p: *mut c_void,
            _: *mut c_void,
        ) {
            unsafe {
                complete(
                    p,
                    if s == 1 && !info.is_null() {
                        Ok((*info).messageCount)
                    } else {
                        Err(Error(s))
                    },
                )
            }
        }
        submit(|p| unsafe {
            wgpuShaderModuleGetCompilationInfo(
                self.0,
                WGPUCompilationInfoCallbackInfo {
                    mode: WGPUCallbackMode_AllowProcessEvents,
                    callback: Some(cb),
                    userdata1: p,
                    ..Default::default()
                },
            )
        })
    }
}
/// Minimal surface for the game's requested picture size.
pub struct Screen {
    pub surface: Surface,
    pub queue: Queue,
    pub device: Device,
}
impl Screen {
    pub async fn new() -> Result<Self> {
        let instance = Instance::new()?;
        let adapter = instance.adapter().await?;
        let device = adapter.device().await?;
        let queue = device.queue()?;
        let surface = instance.surface()?;
        let screen = Self { surface, queue, device };
        screen.resize().await?;
        Ok(screen)
    }
    /// Reconfigure on EVENT_RESIZE. Rebuild any matching targets after success.
    pub async fn resize(&self) -> Result<()> {
        let (width, height) = super::picture_size();
        let config = WGPUSurfaceConfiguration {
            format: WGPUTextureFormat_RGBA8Unorm,
            usage: WGPUTextureUsage_RenderAttachment,
            width,
            height,
            presentMode: WGPUPresentMode_Fifo,
            ..Default::default()
        };
        self.surface.configure_async(&self.device, config, &[]).await
    }
    pub fn clear(&self, [r, g, b, a]: [f64; 4]) -> Result<()> {
        unsafe {
            let mut target = WGPUSurfaceTexture::default();
            wgpuSurfaceGetCurrentTexture(self.surface.0, &mut target);
            let texture = Texture::adopt(target.texture)?;
            let view = TextureView::adopt(wgpuTextureCreateView(texture.0, null()))?;
            let enc = CommandEncoder::adopt(wgpuDeviceCreateCommandEncoder(self.device.0, null()))?;
            let attachment = WGPURenderPassColorAttachment {
                view: view.0,
                depthSlice: u32::MAX,
                loadOp: WGPULoadOp_Clear,
                storeOp: WGPUStoreOp_Store,
                clearValue: WGPUColor { r, g, b, a },
                ..Default::default()
            };
            let desc = WGPURenderPassDescriptor {
                colorAttachmentCount: 1,
                colorAttachments: &attachment,
                ..Default::default()
            };
            let pass = RenderPassEncoder::adopt(wgpuCommandEncoderBeginRenderPass(enc.0, &desc))?;
            wgpuRenderPassEncoderEnd(pass.0);
            let commands = CommandBuffer::adopt(wgpuCommandEncoderFinish(enc.0, null()))?;
            wgpuQueueSubmit(self.queue.0, 1, &commands.0);
            if wgpuSurfacePresent(self.surface.0) != WGPUStatus_Success {
                return Err(Error(WEB_BUSY));
            }
            Ok(())
        }
    }
}
