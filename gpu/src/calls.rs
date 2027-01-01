//! `webgpu.h`'s functions as a cartridge calls them: everything that reads
//! a structure of the header from the caller's memory, or writes one there.
//! A call's arguments are 64-bit words.

use super::layout::{self as abi, ChainedStruct, Ptr, STRLEN, StringView, enums};
use crate::*;

/// A structure's strings and chains, read from the caller's memory.
trait Structures {
    /// A string, or None where the header's "no string" is given.
    fn string(&self, s: StringView) -> R<Option<String>>;
    /// The structures chained from `next`: each one's type and address.
    fn chain(&self, next: impl Into<u64>) -> R<Vec<(u32, u64)>>;
}

impl Structures for Guest<'_> {
    fn string(&self, s: StringView) -> R<Option<String>> {
        self.text(s.data, (s.length != STRLEN).then_some(s.length))
    }

    fn chain(&self, next: impl Into<u64>) -> R<Vec<(u32, u64)>> {
        let mut next: u64 = next.into();
        let mut out = Vec::new();
        while next != 0 {
            if out.len() == CHAIN_LIMIT {
                return Err("a chain of structures without an end".into());
            }
            let c: ChainedStruct = self.get(next)?;
            out.push((c.s_type, next));
            next = c.next.into();
        }
        Ok(out)
    }
}

/// Where a pass writes the time it begins and ends: the set, and the two
/// queries of it (None for one not written).
type Stamps = Option<(wgpu::QuerySet, Option<u32>, Option<u32>)>;

/// The console's limits on this host, as the header has them.
fn limits_of(l: &wgpu::Limits) -> abi::Limits {
    abi::Limits {
        next_in_chain: 0,
        max_texture_dimension_1d: l.max_texture_dimension_1d,
        max_texture_dimension_2d: l.max_texture_dimension_2d,
        max_texture_dimension_3d: l.max_texture_dimension_3d,
        max_texture_array_layers: l.max_texture_array_layers,
        max_bind_groups: l.max_bind_groups,
        max_bind_groups_plus_vertex_buffers: l.max_bind_groups + l.max_vertex_buffers,
        max_bindings_per_bind_group: l.max_bindings_per_bind_group,
        max_dynamic_uniform_buffers_per_pipeline_layout: l.max_dynamic_uniform_buffers_per_pipeline_layout,
        max_dynamic_storage_buffers_per_pipeline_layout: l.max_dynamic_storage_buffers_per_pipeline_layout,
        max_sampled_textures_per_shader_stage: l.max_sampled_textures_per_shader_stage,
        max_samplers_per_shader_stage: l.max_samplers_per_shader_stage,
        max_storage_buffers_per_shader_stage: l.max_storage_buffers_per_shader_stage,
        max_storage_textures_per_shader_stage: l.max_storage_textures_per_shader_stage,
        max_uniform_buffers_per_shader_stage: l.max_uniform_buffers_per_shader_stage,
        max_uniform_buffer_binding_size: l.max_uniform_buffer_binding_size,
        max_storage_buffer_binding_size: l.max_storage_buffer_binding_size,
        min_uniform_buffer_offset_alignment: l.min_uniform_buffer_offset_alignment,
        min_storage_buffer_offset_alignment: l.min_storage_buffer_offset_alignment,
        max_vertex_buffers: l.max_vertex_buffers,
        max_buffer_size: l.max_buffer_size,
        max_vertex_attributes: l.max_vertex_attributes,
        max_vertex_buffer_array_stride: l.max_vertex_buffer_array_stride,
        max_inter_stage_shader_variables: l.max_inter_stage_shader_variables,
        max_color_attachments: l.max_color_attachments,
        max_color_attachment_bytes_per_sample: l.max_color_attachment_bytes_per_sample,
        max_compute_workgroup_storage_size: l.max_compute_workgroup_storage_size,
        max_compute_invocations_per_workgroup: l.max_compute_invocations_per_workgroup,
        max_compute_workgroup_size_x: l.max_compute_workgroup_size_x,
        max_compute_workgroup_size_y: l.max_compute_workgroup_size_y,
        max_compute_workgroup_size_z: l.max_compute_workgroup_size_z,
        max_compute_workgroups_per_dimension: l.max_compute_workgroups_per_dimension,
        max_immediate_size: l.max_immediate_size,
    }
}

/// The first limit of `wanted` that asks more than `have`, by name: a limit
/// left as the header's "undefined" (all ones) asks nothing, and the two
/// alignments ask more by being smaller.
fn beyond(wanted: &abi::Limits, have: &abi::Limits) -> Option<&'static str> {
    macro_rules! most {
        ($($field:ident),*) => {$(
            if wanted.$field != !0 && wanted.$field > have.$field {
                return Some(stringify!($field));
            }
        )*};
    }
    macro_rules! least {
        ($($field:ident),*) => {$(
            if wanted.$field != !0 && wanted.$field < have.$field {
                return Some(stringify!($field));
            }
        )*};
    }
    most!(
        max_texture_dimension_1d, max_texture_dimension_2d, max_texture_dimension_3d, max_texture_array_layers, max_bind_groups,
        max_bind_groups_plus_vertex_buffers, max_bindings_per_bind_group, max_dynamic_uniform_buffers_per_pipeline_layout,
        max_dynamic_storage_buffers_per_pipeline_layout, max_sampled_textures_per_shader_stage, max_samplers_per_shader_stage,
        max_storage_buffers_per_shader_stage, max_storage_textures_per_shader_stage, max_uniform_buffers_per_shader_stage,
        max_uniform_buffer_binding_size, max_storage_buffer_binding_size, max_vertex_buffers, max_buffer_size, max_vertex_attributes,
        max_vertex_buffer_array_stride, max_inter_stage_shader_variables, max_color_attachments, max_color_attachment_bytes_per_sample,
        max_compute_workgroup_storage_size, max_compute_invocations_per_workgroup, max_compute_workgroup_size_x,
        max_compute_workgroup_size_y, max_compute_workgroup_size_z, max_compute_workgroups_per_dimension, max_immediate_size
    );
    least!(min_uniform_buffer_offset_alignment, min_storage_buffer_offset_alignment);
    None
}

pub(crate) trait Calls {
    /// One function, with its arguments: what it returns, or why it is
    /// refused.
    fn dispatch(&mut self, g: &Guest, function: u32, args: &[u64]) -> R<u64>;
    /// A compute pipeline's description as the caller gave it, free of the
    /// caller (`recipe`), and its label.
    fn compute_recipe(&mut self, g: &Guest, at: u64) -> R<(recipe::Compute, Option<String>)>;
    /// A render pipeline's description as the caller gave it, free of the
    /// caller (`recipe`), and its label.
    fn render_recipe(&mut self, g: &Guest, at: u64) -> R<(Recipe, Option<String>)>;
    fn begin_render_pass(&mut self, g: &Guest, encoder: u64, at: u64) -> R<wgpu::RenderPass<'static>>;
    /// A pass's timestamp writes (`WGPUPassTimestampWrites` at `at`, or none).
    fn timestamp_writes(&mut self, g: &Guest, at: impl Into<u64>) -> R<Stamps>;
}

impl Calls for Engine {
    fn dispatch(&mut self, g: &Guest, function: u32, args: &[u64]) -> R<u64> {
        if args.len() > spec::MAX_ARGS as usize {
            return Err("too many arguments".into());
        }
        let a = |i: usize| args.get(i).copied().ok_or_else(|| format!("argument {i} is missing"));
        let a32 = |i: usize| a(i).map(|v| v as u32);
        let f32_of = |i: usize| a(i).map(|v| f32::from_bits(v as u32));

        // What every kind of object has: which of these a function is, by its name, found once
        // (a frame makes thousands of calls, nearly all of them none of these).
        static COMMON: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
        let common = COMMON.get_or_init(|| {
            let ends = |name: &str, with: &[&str]| with.iter().any(|w| name.ends_with(w));
            abi::CALLS
                .iter()
                .map(|name| match () {
                    _ if ends(name, &["AddRef"]) => 1,
                    _ if ends(name, &["Release"]) => 2,
                    _ if ends(name, &["SetLabel", "FreeMembers"]) => 3,
                    _ if ends(name, &["PushDebugGroup", "PopDebugGroup", "InsertDebugMarker"]) => 4,
                    _ => 0,
                })
                .collect()
        });
        match common.get(function as usize) {
            Some(1) => {
                self.slot(a(0)?)?.refs += 1;
                return Ok(0);
            }
            Some(2) => return self.release(a(0)?),
            Some(3) => return Ok(0),
            // A debugger's names for what is drawn: the console keeps none.
            Some(4) => {
                self.slot(a(0)?)?;
                return Ok(0);
            }
            _ => {}
        }

        match function {
            call::CREATE_INSTANCE => Ok(self.insert(Object::Instance)),

            call::INSTANCE_CREATE_SURFACE => {
                self.slot(a(0)?)?;
                Ok(self.insert(Object::Surface))
            }
            call::SURFACE_CONFIGURE => {
                self.surface(a(0)?)?;
                let config: abi::SurfaceConfiguration = g.get(a(1)?)?;
                self.device(config.device)?;
                if !self.valid_surface_size(config.width, config.height) {
                    return Err("invalid presentation dimensions".into());
                }
                let format = conv::format(config.format)?;
                if format.remove_srgb_suffix() != wgpu::TextureFormat::Rgba8Unorm {
                    return Err(format!("the surface's pictures are RGBA8, not {format:?}"));
                }
                let view_formats = g.array::<u32>(config.view_formats, config.view_format_count)?.into_iter().map(conv::format).collect::<R<Vec<_>>>()?;
                let usage = match config.usage {
                    0 => wgpu::TextureUsages::RENDER_ATTACHMENT,
                    usage => conv::texture_usage(usage)?,
                };
                self.cancel_resize_and_wait();
                // The surface's memory is the cartridge's too; what it had
                // is given back first.
                let old = std::mem::take(&mut self.surface_held);
                let released = self.surface.unconfigure(old);
                self.give(released);
                // Pictures the console can open, where it asked and the GPU can.
                // The shared image is made by Vulkan itself, which checks
                // nothing wgpu would: only a size the console opens and the
                // picture's own two formats go that way. Anything else is
                // copied, where wgpu validates it.
                let sharable = view_formats.iter().all(|f| f.remove_srgb_suffix() == wgpu::TextureFormat::Rgba8Unorm);
                let shared = self.surface.allocate.is_some()
                    && sharable
                    && format == wgpu::TextureFormat::Rgba8Unorm
                    && crate::share::USAGE.contains(usage);
                let mut held = crate::screen::Surface::bytes(config.width, config.height, shared);
                self.hold(held)?;
                if shared {
                    match screen::Prepared::configure_shared(self.surface.allocate.as_mut().unwrap(), &self.device, &self.queue, (config.width, config.height), &view_formats) {
                        Ok(p) => {
                            self.surface.install(p);
                            self.surface_held = held;
                            return Ok(0);
                        }
                        Err(e) => {
                            eprintln!("zeus2: switching to copied pictures: {e}");
                            self.surface.allocate = None;
                            self.give(held);
                            held = crate::screen::Surface::bytes(config.width, config.height, false);
                            self.hold(held)?;
                        }
                    }
                }
                let before = self.reported_so_far();
                let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("the surface"),
                    size: wgpu::Extent3d { width: config.width, height: config.height, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: usage | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &view_formats,
                    texture_binding_view_dimension: None,
                });
                self.surface_held = self.made(held, before);
                if self.surface_held != 0 {
                    self.surface.install(screen::Prepared::configure(&self.device, texture));
                }
                Ok(0)
            }
            call::SURFACE_UNCONFIGURE => {
                self.surface(a(0)?)?;
                self.cancel_resize();
                let old = std::mem::take(&mut self.surface_held);
                let released = self.surface.unconfigure(old);
                self.give(released);
                Ok(0)
            }
            call::SURFACE_GET_CURRENT_TEXTURE => {
                self.surface(a(0)?)?;
                let mut out: abi::SurfaceTexture = g.get(a(1)?)?;
                let (texture, status) = match self.surface.texture.clone() {
                    _ if self.surface.blocked() || (self.resize.is_some() && self.surface.texture.is_none()) => (0, enums::surface_get_current_texture_status::TIMEOUT),
                    Some(texture) => {
                        let handle = self.insert(Object::Texture(texture));
                        self.slot(handle)?.surface = true;
                        self.acquired = Some(handle);
                        (handle, enums::surface_get_current_texture_status::SUCCESS_OPTIMAL)
                    }
                    None => (0, enums::surface_get_current_texture_status::ERROR),
                };
                // (A handle is 32 bits wide at most: `slot`.)
                (out.texture, out.status) = (texture as Ptr, status);
                g.put(a(1)?, &out.bytes())?;
                Ok(0)
            }
            call::ADAPTER_GET_INFO | call::DEVICE_GET_ADAPTER_INFO => {
                match self.object(a(0)?)? {
                    Object::Adapter | Object::Device(_) => {}
                    other => return Err(format!("{} where an adapter or a device is needed", other.kind())),
                }
                let info = self.adapter.get_info();
                let mut out: abi::AdapterInfo = g.get(a(1)?)?;
                out = abi::AdapterInfo {
                    next_in_chain: out.next_in_chain,
                    backend_type: enums::backend_type::VULKAN,
                    adapter_type: match info.device_type {
                        wgpu::DeviceType::DiscreteGpu => enums::adapter_type::DISCRETE_GPU,
                        wgpu::DeviceType::IntegratedGpu => enums::adapter_type::INTEGRATED_GPU,
                        wgpu::DeviceType::Cpu => enums::adapter_type::CPU,
                        _ => enums::adapter_type::UNKNOWN,
                    },
                    // Whose GPU the host's is, and which, by their PCI
                    // numbers (0 where a host has none): a program that
                    // knows a GPU's faults finds it by them. Its strings
                    // are empty.
                    vendor_id: info.vendor,
                    device_id: info.device,
                    subgroup_min_size: if self.device.features().contains(wgpu::Features::SUBGROUP) { info.subgroup_min_size } else { 0 },
                    subgroup_max_size: if self.device.features().contains(wgpu::Features::SUBGROUP) { info.subgroup_max_size } else { 0 },
                    ..Default::default()
                };
                g.put(a(1)?, &out.bytes())?;
                Ok(STATUS_SUCCESS)
            }
            // Its strings are empty: nothing to free.
            call::ADAPTER_INFO_FREE_MEMBERS => Ok(0),
            call::SURFACE_PRESENT => {
                self.surface(a(0)?)?;
                if let Some(r) = self.passes.as_mut() {
                    r.present();
                }
                Ok(if self.surface.present(&self.device, &self.queue) { self.acquired = None; STATUS_SUCCESS } else { STATUS_ERROR })
            }
            spec::REQUEST_ADAPTER => {
                self.slot(a(0)?)?;
                Ok(self.insert(Object::Adapter))
            }
            spec::REQUEST_DEVICE => {
                self.slot(a(0)?)?;
                // Its limits and features are the console's on this host
                // (`wgpuAdapterGetLimits`, `wgpuAdapterHasFeature`): a device
                // asked to have more is not given.
                if let Some(desc) = g.opt::<abi::DeviceDescriptor>(a(1)?)? {
                    for name in g.array::<u32>(desc.required_features, desc.required_feature_count)? {
                        if !self.has_feature(name) {
                            return Err(format!("a device with feature {name} (WGPUFeatureName), which this console's GPU has not: ask first (wgpuAdapterHasFeature)"));
                        }
                    }
                    if let Some(wanted) = g.opt::<abi::Limits>(desc.required_limits)? {
                        if let Some(what) = beyond(&wanted, &limits_of(&self.device.limits())) {
                            return Err(format!("a device with a {what} beyond this console's GPU's: ask first (wgpuAdapterGetLimits)"));
                        }
                    }
                }
                let index = self.devices.len();
                let handle = self.insert(Object::Device(index));
                self.devices.push(DeviceState { lost: false, invalid: Arc::default(), owner: g.0.owner(), handle, scopes: Vec::new() });
                Ok(handle)
            }
            call::DEVICE_DESTROY => {
                let Object::Device(index) = *self.object(a(0)?)? else { return Err("expected device".into()) };
                self.lose_device(index, enums::device_lost_reason::DESTROYED, "device destroyed".into());
                Ok(0)
            }
            call::DEVICE_GET_QUEUE => {
                let d = self.device(a(0)?)?;
                Ok(self.insert(Object::Queue(d)))
            }
            call::DEVICE_PUSH_ERROR_SCOPE => {
                let d = self.device(a(0)?)?;
                self.devices[d].scopes.push((a32(1)?, None));
                Ok(0)
            }
            spec::POP_ERROR_SCOPE => {
                let d = self.device(a(0)?)?;
                // Errors of the calls before this one are sorted already.
                let (status, caught) = match self.devices[d].scopes.pop() {
                    Some((_, caught)) => (enums::pop_error_scope_status::SUCCESS, caught),
                    None => (enums::pop_error_scope_status::ERROR, None),
                };
                let (error, message) = caught.unwrap_or((enums::error_type::NO_ERROR, String::new()));
                let event = Event { future: 0, kind: 0, status, device: self.devices[d].handle, error, message };
                g.put(a(1)?, &event.record())?;
                Ok(1)
            }
            spec::EVENTS => self.events(g, a(0)?, a(1)?),
            spec::THREE => self.three_call(g, args, size_of::<Ptr>() == 8),
            spec::VECTOR_PARSE => self.vector_parse(g, a(0)?, a(1)?, a(2)?, a(3)?, a(4)?),
            spec::VECTOR_MESH => self.vector_mesh(g, a(0)?, a(1)?),
            spec::VECTOR_PART => self.vector_part(g, a(0)?, a(1)?, a(2)?),
            spec::VECTOR_RELEASE => self.vector_release(a(0)?),
            spec::VECTOR_ENCODE => self.vector_encode(g, a(0)?, a(1)?, a(2)?, a(3)?),
            spec::VECTOR_PREPARE => self.vector_prepare(a32(0)?, a(1).unwrap_or(0)),
            call::DEVICE_CREATE_SHADER_MODULE => {
                self.device(a(0)?)?;
                let desc: abi::ShaderModuleDescriptor = g.get(a(1)?)?;
                g.string(desc.label)?;
                let bytes = match g.chain(desc.next_in_chain)?.as_slice() {
                    [(enums::s_type::SHADER_SOURCE_SPIRV, at)] => {
                        let s: abi::ShaderSourceSPIRV = g.get(*at)?;
                        g.bytes(s.code, s.code_size as usize * 4)?
                    }
                    _ => return Err("expected SPIR-V 1.6 in one WGPUShaderSourceSPIRV in nextInChain. Compile shaders to SPIR-V before packaging".into()),
                };
                // One the cartridge carries was read before it started.
                let hash = source_hash(&bytes);
                if !self.shaders.get(&hash).is_some_and(|s| s.matches(&bytes)) {
                    zeus_gpu_abi::spirv::header_bytes(&bytes)?;
                    return Err("shader bytes do not match any declared manifest shader".into());
                }
                Ok(self.insert(Object::ShaderModule(hash)))
            }
            call::DEVICE_CREATE_BUFFER => {
                self.device(a(0)?)?;
                let desc: abi::BufferDescriptor = g.get(a(1)?)?;
                let label = g.string(desc.label)?;
                let usage = conv::buffer_usage(desc.usage)?;
                self.hold(desc.size)?;
                let before = self.reported_so_far();
                let buffer = self.device.create_buffer(&wgpu::BufferDescriptor { label: label.as_deref(), size: desc.size, usage, mapped_at_creation: desc.mapped_at_creation != 0 });
                let bytes = self.made(desc.size, before);
                Ok(self.insert_held(Object::Buffer(buffer), bytes))
            }
            call::BUFFER_GET_SIZE => Ok(self.buffer(a(0)?)?.size()),
            call::BUFFER_UNMAP => {
                self.buffer(a(0)?)?.unmap();
                Ok(0)
            }
            call::BUFFER_DESTROY => {
                self.buffer(a(0)?)?.destroy();
                self.let_go(a(0)?)?;
                Ok(0)
            }
            spec::MAP_ASYNC => {
                let buffer = self.buffer(a(0)?)?;
                let (mode, offset, size) = (a(1)?, a(2)?, a(3)?);
                let mode = match mode {
                    abi::flags::map_mode::READ => wgpu::MapMode::Read,
                    abi::flags::map_mode::WRITE => wgpu::MapMode::Write,
                    other => return Err(format!("{other:#x} is not a map mode")),
                };
                let future = self.future(g.0.owner());
                let events = self.events.clone();
                let done = move |status: u32, message: String| {
                    events.lock().unwrap().push_back(Event { future, kind: spec::EVENT_MAPPED, status, device: 0, error: 0, message });
                };
                // A range outside the buffer is an error told as the
                // mapping's answer.
                let end = if size == u64::MAX { Some(buffer.size()) } else { offset.checked_add(size) };
                match end {
                    Some(end) if offset <= end && end <= buffer.size() => {
                        buffer.map_async(mode, offset..end, move |result| {
                            match result {
                                Ok(()) => done(enums::map_async_status::SUCCESS, String::new()),
                                Err(e) => done(enums::map_async_status::ERROR, e.to_string()),
                            }
                        });
                    }
                    _ => done(enums::map_async_status::ERROR, "the range is not inside the buffer".into()),
                }
                Ok(future)
            }
            spec::MAPPED_READ => {
                let buffer = self.buffer(a(0)?)?;
                let (offset, size, to) = (a(1)?, a(2)?, a(3)?);
                let Some(end) = offset.checked_add(size).filter(|&end| end <= buffer.size()) else { return Ok(STATUS_ERROR) };
                if size == 0 {
                    return Ok(STATUS_SUCCESS);
                }
                // The host gives memory mapped to be written as write only:
                // it reads as zeros here.
                let bytes = match buffer.get_mapped_range(offset..end) {
                    Ok(view) => view.to_vec(),
                    Err(_) => match buffer.get_mapped_range_mut(offset..end) {
                        Ok(_) => vec![0; size as usize],
                        Err(_) => return Ok(STATUS_ERROR),
                    },
                };
                g.put(to, &bytes)?;
                Ok(STATUS_SUCCESS)
            }
            spec::MAPPED_WRITE => {
                let buffer = self.buffer(a(0)?)?;
                let (offset, size, from) = (a(1)?, a(2)?, a(3)?);
                let Some(end) = offset.checked_add(size).filter(|&end| end <= buffer.size()) else { return Ok(STATUS_ERROR) };
                if size == 0 {
                    return Ok(STATUS_SUCCESS);
                }
                g.check(from, size as usize)?;
                match buffer.get_mapped_range_mut(offset..end) {
                    Ok(mut view) => g.fill(from, view.slice(..))?,
                    Err(_) => return Ok(STATUS_ERROR),
                }
                Ok(STATUS_SUCCESS)
            }
            call::QUEUE_WRITE_BUFFER => {
                self.device(a(0)?)?;
                let buffer = self.buffer(a(1)?)?;
                let (offset, from, size) = (a(2)?, a(3)?, a(4)?);
                g.check(from, size as usize)?;
                match wgpu::BufferSize::new(size) {
                    // The game's bytes go straight to the memory the queue
                    // uploads from. A write that the queue refuses has
                    // raised its error and takes nothing.
                    Some(size) => {
                        if let Some(mut view) = self.queue.write_buffer_with(&buffer, offset, size) {
                            g.fill(from, view.slice(..))?
                        }
                    }
                    None => self.queue.write_buffer(&buffer, offset, &[]),
                }
                Ok(0)
            }
            call::QUEUE_SUBMIT => {
                self.device(a(0)?)?;
                let mut buffers = Vec::new();
                // An array of handles: a cartridge's pointers.
                let handles = g.array::<Ptr>(a(2)?, a(1)?)?;
                // All of them are looked at before any is taken: one that
                // is refused leaves the others to be submitted another time.
                for (i, &handle) in handles.iter().enumerate() {
                    match self.object(handle)? {
                        Object::CommandBuffer(Some(_)) if !handles[..i].contains(&handle) => {}
                        Object::CommandBuffer(_) => return Err("a command buffer submitted twice".into()),
                        other => return Err(format!("{} where a command buffer is needed", other.kind())),
                    }
                }
                for handle in handles {
                    if let Object::CommandBuffer(b) = self.object(handle)? {
                        buffers.extend(b.take());
                    }
                }
                self.submit_timed(buffers);
                Ok(0)
            }
            spec::WORK_DONE => {
                self.device(a(0)?)?;
                let future = self.future(g.0.owner());
                let events = self.events.clone();
                self.queue.on_submitted_work_done(move || {
                    events.lock().unwrap().push_back(Event {
                        future,
                        kind: spec::EVENT_WORK_DONE,
                        status: enums::queue_work_done_status::SUCCESS,
                        device: 0,
                        error: 0,
                        message: String::new(),
                    });
                });
                Ok(future)
            }

            call::DEVICE_CREATE_TEXTURE => {
                self.device(a(0)?)?;
                let desc: abi::TextureDescriptor = g.get(a(1)?)?;
                let label = g.string(desc.label)?;
                let view_formats = g.array::<u32>(desc.view_formats, desc.view_format_count)?.into_iter().map(conv::format).collect::<R<Vec<_>>>()?;
                let format = conv::format(desc.format)?;
                let usage = conv::texture_usage(desc.usage)?;
                conv::check_texture(format, usage, desc.sample_count, self.device.features())?;
                let size = wgpu::Extent3d { width: desc.size.width, height: desc.size.height, depth_or_array_layers: desc.size.depth_or_array_layers };
                let dimension = conv::dimension(desc.dimension)?;
                let bytes = crate::memory::texture_bytes(format, size, dimension, desc.mip_level_count, desc.sample_count);
                self.hold(bytes)?;
                let before = self.reported_so_far();
                let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                    label: label.as_deref(),
                    size,
                    mip_level_count: desc.mip_level_count,
                    sample_count: desc.sample_count,
                    dimension,
                    format,
                    usage,
                    view_formats: &view_formats,
                    texture_binding_view_dimension: None,
                });
                let bytes = self.made(bytes, before);
                Ok(self.insert_held(Object::Texture(texture), bytes))
            }
            call::TEXTURE_DESTROY => {
                // A shared image stays live until its presentation lease ends.
                let texture = self.texture(a(0)?)?;
                if !self.slot(a(0)?)?.surface {
                    texture.destroy();
                }
                self.let_go(a(0)?)?;
                Ok(0)
            }
            call::TEXTURE_CREATE_VIEW => {
                let texture = self.texture(a(0)?)?;
                let desc = g.opt::<abi::TextureViewDescriptor>(a(1)?)?;
                let view = match desc {
                    None => texture.create_view(&Default::default()),
                    Some(desc) => {
                        let label = g.string(desc.label)?;
                        let count = |v: u32| (v != u32::MAX).then_some(v);
                        texture.create_view(&wgpu::TextureViewDescriptor {
                            label: label.as_deref(),
                            format: conv::format_or_none(desc.format)?,
                            dimension: conv::view_dimension(desc.dimension)?,
                            usage: (desc.usage != 0).then(|| conv::texture_usage(desc.usage)).transpose()?,
                            aspect: conv::aspect(desc.aspect)?,
                            base_mip_level: desc.base_mip_level,
                            mip_level_count: count(desc.mip_level_count),
                            base_array_layer: desc.base_array_layer,
                            array_layer_count: count(desc.array_layer_count),
                            swizzle: Default::default(),
                        })
                    }
                };
                let mip = desc.map_or(0, |d| d.base_mip_level);
                let format = desc.map(|d| conv::format_or_none(d.format)).transpose()?.flatten().unwrap_or(texture.format());
                let handle = self.insert(Object::TextureView(view, format));
                if let Some(r) = self.passes.as_mut() {
                    r.view_made(handle, mip);
                }
                Ok(handle)
            }

            spec::RENDER_ASYNC => {
                let request =
                    self.device(a(0)?).and_then(|_| self.render_recipe(g, a(1)?)).map(|(r, label)| (r.to_bytes(), label));
                self.queue_pipeline(g.0.owner(), request)
            }
            call::DEVICE_CREATE_COMMAND_ENCODER => {
                self.device(a(0)?)?;
                let label = g.opt::<abi::CommandEncoderDescriptor>(a(1)?)?.map(|desc| g.string(desc.label)).transpose()?.flatten();
                let encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: label.as_deref() });
                Ok(self.insert(Object::CommandEncoder(Some(encoder))))
            }
            call::COMMAND_ENCODER_BEGIN_RENDER_PASS => {
                let pass = self.begin_render_pass(g, a(0)?, a(1)?)?;
                let handle = self.insert(Object::RenderPass(Some(pass)));
                if let Some(r) = self.passes.as_mut() {
                    r.begun(handle);
                }
                Ok(handle)
            }
            call::COMMAND_ENCODER_COPY_TEXTURE_TO_BUFFER => {
                let from: abi::TexelCopyTextureInfo = g.get(a(1)?)?;
                let to: abi::TexelCopyBufferInfo = g.get(a(2)?)?;
                let size: abi::Extent3D = g.get(a(3)?)?;
                let texture = self.texture(from.texture)?;
                let buffer = self.buffer(to.buffer)?;
                let stride = |v: u32| (v != u32::MAX).then_some(v);
                self.encoder(a(0)?)?.copy_texture_to_buffer(
                    wgpu::TexelCopyTextureInfo {
                        texture: &texture,
                        mip_level: from.mip_level,
                        origin: wgpu::Origin3d { x: from.origin.x, y: from.origin.y, z: from.origin.z },
                        aspect: conv::aspect(from.aspect)?,
                    },
                    wgpu::TexelCopyBufferInfo {
                        buffer: &buffer,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: to.layout.offset,
                            bytes_per_row: stride(to.layout.bytes_per_row),
                            rows_per_image: stride(to.layout.rows_per_image),
                        },
                    },
                    wgpu::Extent3d { width: size.width, height: size.height, depth_or_array_layers: size.depth_or_array_layers },
                );
                Ok(0)
            }
            call::COMMAND_ENCODER_COPY_TEXTURE_TO_TEXTURE => {
                let from: abi::TexelCopyTextureInfo = g.get(a(1)?)?;
                let to: abi::TexelCopyTextureInfo = g.get(a(2)?)?;
                let size: abi::Extent3D = g.get(a(3)?)?;
                let (source, target) = (self.texture(from.texture)?, self.texture(to.texture)?);
                self.encoder(a(0)?)?.copy_texture_to_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &source,
                        mip_level: from.mip_level,
                        origin: wgpu::Origin3d { x: from.origin.x, y: from.origin.y, z: from.origin.z },
                        aspect: conv::aspect(from.aspect)?,
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: &target,
                        mip_level: to.mip_level,
                        origin: wgpu::Origin3d { x: to.origin.x, y: to.origin.y, z: to.origin.z },
                        aspect: conv::aspect(to.aspect)?,
                    },
                    wgpu::Extent3d { width: size.width, height: size.height, depth_or_array_layers: size.depth_or_array_layers },
                );
                Ok(0)
            }
            call::COMMAND_ENCODER_COPY_BUFFER_TO_BUFFER => {
                let (from, to) = (self.buffer(a(1)?)?, self.buffer(a(3)?)?);
                let size = a(5)?;
                self.encoder(a(0)?)?.copy_buffer_to_buffer(&from, a(2)?, &to, a(4)?, (size != u64::MAX).then_some(size));
                Ok(0)
            }
            call::QUEUE_WRITE_TEXTURE => {
                self.device(a(0)?)?;
                let to: abi::TexelCopyTextureInfo = g.get(a(1)?)?;
                let bytes = g.bytes(a(2)?, a(3)? as usize)?;
                let layout: abi::TexelCopyBufferLayout = g.get(a(4)?)?;
                let size: abi::Extent3D = g.get(a(5)?)?;
                let texture = self.texture(to.texture)?;
                let stride = |v: u32| (v != u32::MAX).then_some(v);
                let extent = wgpu::Extent3d { width: size.width, height: size.height, depth_or_array_layers: size.depth_or_array_layers };
                let layout = wgpu::TexelCopyBufferLayout { offset: layout.offset, bytes_per_row: stride(layout.bytes_per_row), rows_per_image: stride(layout.rows_per_image) };
                self.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &texture,
                        mip_level: to.mip_level,
                        origin: wgpu::Origin3d { x: to.origin.x, y: to.origin.y, z: to.origin.z },
                        aspect: conv::aspect(to.aspect)?,
                    },
                    &bytes,
                    layout,
                    extent,
                );
                Ok(0)
            }
            call::DEVICE_CREATE_SAMPLER => {
                self.device(a(0)?)?;
                let d: abi::SamplerDescriptor = g.opt(a(1)?)?.unwrap_or(abi::SamplerDescriptor { lod_max_clamp: 32.0, ..Default::default() });
                let label = g.string(d.label)?;
                if !(d.lod_min_clamp.is_finite() && d.lod_max_clamp.is_finite()) {
                    return Err("a sampler whose levels of detail are not finite numbers".into());
                }
                let sampler = self.device.create_sampler(&wgpu::SamplerDescriptor {
                    label: label.as_deref(),
                    address_mode_u: conv::address_mode(d.address_mode_u)?,
                    address_mode_v: conv::address_mode(d.address_mode_v)?,
                    address_mode_w: conv::address_mode(d.address_mode_w)?,
                    mag_filter: conv::filter(d.mag_filter)?,
                    min_filter: conv::filter(d.min_filter)?,
                    mipmap_filter: conv::mipmap_filter(d.mipmap_filter)?,
                    lod_min_clamp: d.lod_min_clamp,
                    lod_max_clamp: d.lod_max_clamp,
                    compare: conv::compare(d.compare)?,
                    anisotropy_clamp: d.max_anisotropy.max(1),
                    border_color: None,
                });
                Ok(self.insert(Object::Sampler(sampler)))
            }
            spec::COMPUTE_ASYNC => {
                let request =
                    self.device(a(0)?).and_then(|_| self.compute_recipe(g, a(1)?)).map(|(r, label)| (r.to_bytes(), label));
                self.queue_pipeline(g.0.owner(), request)
            }
            call::COMPUTE_PIPELINE_GET_BIND_GROUP_LAYOUT | call::RENDER_PIPELINE_GET_BIND_GROUP_LAYOUT => {
                let index = a32(1)?;
                let layout = match self.object(a(0)?)? {
                    Object::ComputePipeline(p) if function == call::COMPUTE_PIPELINE_GET_BIND_GROUP_LAYOUT => p.get_bind_group_layout(index),
                    Object::RenderPipeline(p) if function == call::RENDER_PIPELINE_GET_BIND_GROUP_LAYOUT => p.get_bind_group_layout(index),
                    other => return Err(format!("{} where a pipeline is needed", other.kind())),
                };
                Ok(self.insert(Object::BindGroupLayout(layout, None)))
            }
            call::DEVICE_CREATE_BIND_GROUP_LAYOUT => {
                self.device(a(0)?)?;
                let desc: abi::BindGroupLayoutDescriptor = g.get(a(1)?)?;
                let label = g.string(desc.label)?;
                let mut bindings = Vec::new();
                for e in g.array::<abi::BindGroupLayoutEntry>(desc.entries, desc.entry_count)? {
                    if e.next_in_chain != 0 {
                        return Err("external textures: this console does not have them".into());
                    }
                    bindings.push(recipe::Binding {
                        binding: e.binding,
                        visibility: e.visibility,
                        array_size: e.binding_array_size,
                        buffer: [e.buffer.type_, e.buffer.has_dynamic_offset],
                        min_size: e.buffer.min_binding_size,
                        sampler: e.sampler.type_,
                        texture: [e.texture.sample_type, e.texture.view_dimension, e.texture.multisampled],
                        storage: [e.storage_texture.access, e.storage_texture.format, e.storage_texture.view_dimension],
                    });
                }
                let layout = self.builder().bind_group_layout(&bindings, label.as_deref())?;
                Ok(self.insert(Object::BindGroupLayout(layout, Some(Arc::new(bindings)))))
            }
            call::DEVICE_CREATE_PIPELINE_LAYOUT => {
                self.device(a(0)?)?;
                let desc: abi::PipelineLayoutDescriptor = g.get(a(1)?)?;
                let mut layout = recipe::Layout { groups: Vec::new(), immediate_size: desc.immediate_size };
                for handle in g.array::<Ptr>(desc.bind_group_layouts, desc.bind_group_layout_count)? {
                    layout.groups.push(match handle {
                        0 => None,
                        handle => match self.object(handle)? {
                            Object::BindGroupLayout(_, Some(bindings)) => Some(bindings.to_vec()),
                            Object::BindGroupLayout(_, None) => {
                                return Err("a pipeline layout of a layout got from a pipeline: make the layout with wgpuDeviceCreateBindGroupLayout".into());
                            }
                            other => return Err(format!("{} where a bind group layout is needed", other.kind())),
                        },
                    });
                }
                // Made once here, so that what is wrong with it is said now.
                self.builder().pipeline_layout(&layout)?;
                Ok(self.insert(Object::PipelineLayout(Arc::new(layout))))
            }
            call::DEVICE_CREATE_BIND_GROUP => {
                self.device(a(0)?)?;
                let desc: abi::BindGroupDescriptor = g.get(a(1)?)?;
                let label = g.string(desc.label)?;
                let layout = match self.object(desc.layout)? {
                    Object::BindGroupLayout(l, _) => l.clone(),
                    other => return Err(format!("{} where a bind group layout is needed", other.kind())),
                };
                // What each entry binds, then the entries that borrow them.
                enum Bound {
                    Buffer(wgpu::Buffer, u64, Option<std::num::NonZeroU64>),
                    Sampler(wgpu::Sampler),
                    View(wgpu::TextureView),
                }
                let mut bound = Vec::new();
                for e in g.array::<abi::BindGroupEntry>(desc.entries, desc.entry_count)? {
                    if e.next_in_chain != 0 {
                        return Err("external textures: this console does not have them".into());
                    }
                    let what = match (e.buffer, e.sampler, e.texture_view) {
                        (buffer, 0, 0) if buffer != 0 => {
                            let size = if e.size == u64::MAX { None } else { Some(std::num::NonZeroU64::new(e.size).ok_or("a binding of no bytes")?) };
                            Bound::Buffer(self.buffer(buffer)?, e.offset, size)
                        }
                        (0, sampler, 0) if sampler != 0 => match self.object(sampler)? {
                            Object::Sampler(s) => Bound::Sampler(s.clone()),
                            other => return Err(format!("{} where a sampler is needed", other.kind())),
                        },
                        (0, 0, view) if view != 0 => Bound::View(self.view(view)?),
                        _ => return Err(format!("binding {} needs one of a buffer, a sampler and a texture view", e.binding)),
                    };
                    bound.push((e.binding, what));
                }
                let entries: Vec<wgpu::BindGroupEntry> = bound
                    .iter()
                    .map(|(binding, what)| wgpu::BindGroupEntry {
                        binding: *binding,
                        resource: match what {
                            Bound::Buffer(buffer, offset, size) => wgpu::BindingResource::Buffer(wgpu::BufferBinding { buffer, offset: *offset, size: *size }),
                            Bound::Sampler(s) => wgpu::BindingResource::Sampler(s),
                            Bound::View(v) => wgpu::BindingResource::TextureView(v),
                        },
                    })
                    .collect();
                let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor { label: label.as_deref(), layout: &layout, entries: &entries });
                Ok(self.insert(Object::BindGroup(group)))
            }
            call::COMMAND_ENCODER_BEGIN_COMPUTE_PASS => {
                let desc: Option<abi::ComputePassDescriptor> = g.opt(a(1)?)?;
                let stamps = match desc {
                    Some(d) => self.timestamp_writes(g, d.timestamp_writes)?,
                    None => None,
                };
                let label = desc.map(|d| g.string(d.label)).transpose()?.flatten();
                let timestamp_writes = stamps.as_ref().map(|(set, begin, end)| wgpu::ComputePassTimestampWrites { query_set: set, beginning_of_pass_write_index: *begin, end_of_pass_write_index: *end });
                let pass = self.encoder(a(0)?)?.begin_compute_pass(&wgpu::ComputePassDescriptor { label: label.as_deref(), timestamp_writes }).forget_lifetime();
                Ok(self.insert(Object::ComputePass(Some(pass))))
            }
            call::COMPUTE_PASS_ENCODER_SET_PIPELINE => {
                let pipeline = match self.object(a(1)?)? {
                    Object::ComputePipeline(p) => p.clone(),
                    other => return Err(format!("{} where a compute pipeline is needed", other.kind())),
                };
                self.compute_pass(a(0)?)?.set_pipeline(&pipeline);
                Ok(0)
            }
            call::COMPUTE_PASS_ENCODER_SET_BIND_GROUP | call::RENDER_PASS_ENCODER_SET_BIND_GROUP => {
                let index = a32(1)?;
                let group = match a(2)? {
                    0 => None,
                    handle => match self.object(handle)? {
                        Object::BindGroup(b) => Some(b.clone()),
                        other => return Err(format!("{} where a bind group is needed", other.kind())),
                    },
                };
                let offsets = g.array::<u32>(a(4)?, a(3)?)?;
                if function == call::COMPUTE_PASS_ENCODER_SET_BIND_GROUP {
                    self.compute_pass(a(0)?)?.set_bind_group(index, group.as_ref(), &offsets);
                } else {
                    self.pass(a(0)?)?.set_bind_group(index, group.as_ref(), &offsets);
                }
                Ok(0)
            }
            call::COMPUTE_PASS_ENCODER_SET_IMMEDIATES | call::RENDER_PASS_ENCODER_SET_IMMEDIATES => {
                let (offset, size) = (a32(1)?, a(3)?);
                if size > IMMEDIATE_BYTES as u64 {
                    return Err(format!("{size} bytes of immediates: a pipeline has {IMMEDIATE_BYTES}"));
                }
                let bytes = g.bytes(a(2)?, size as usize)?;
                if function == call::COMPUTE_PASS_ENCODER_SET_IMMEDIATES {
                    self.compute_pass(a(0)?)?.set_immediates(offset, &bytes);
                } else {
                    self.pass(a(0)?)?.set_immediates(offset, &bytes);
                }
                Ok(0)
            }
            call::COMPUTE_PASS_ENCODER_DISPATCH_WORKGROUPS => {
                let (x, y, z) = (a32(1)?, a32(2)?, a32(3)?);
                self.compute_pass(a(0)?)?.dispatch_workgroups(x, y, z);
                Ok(0)
            }
            call::COMPUTE_PASS_ENCODER_END => match self.object(a(0)?)? {
                Object::ComputePass(pass) => {
                    pass.take().ok_or("a compute pass ended twice")?;
                    Ok(0)
                }
                other => Err(format!("{} where a compute pass is needed", other.kind())),
            },
            call::COMMAND_ENCODER_FINISH => {
                let encoder = match self.object(a(0)?)? {
                    Object::CommandEncoder(e) => e.take().ok_or("a command encoder finished twice")?,
                    other => return Err(format!("{} where a command encoder is needed", other.kind())),
                };
                Ok(self.insert(Object::CommandBuffer(Some(encoder.finish()))))
            }

            call::RENDER_PASS_ENCODER_SET_PIPELINE => {
                let pipeline = match self.object(a(1)?)? {
                    Object::RenderPipeline(p) => p.clone(),
                    other => return Err(format!("{} where a render pipeline is needed", other.kind())),
                };
                self.pass(a(0)?)?.set_pipeline(&pipeline);
                Ok(0)
            }
            call::RENDER_PASS_ENCODER_SET_VERTEX_BUFFER => {
                let (slot, offset, size) = (a32(1)?, a(3)?, a(4)?);
                let buffer = self.buffer(a(2)?)?;
                let end = whole(&buffer, offset, size)?;
                self.pass(a(0)?)?.set_vertex_buffer(slot, buffer.slice(offset..end));
                Ok(0)
            }
            call::RENDER_PASS_ENCODER_SET_INDEX_BUFFER => {
                let (format, offset, size) = (conv::index_format(a32(2)?)?, a(3)?, a(4)?);
                let buffer = self.buffer(a(1)?)?;
                let end = whole(&buffer, offset, size)?;
                self.pass(a(0)?)?.set_index_buffer(buffer.slice(offset..end), format);
                Ok(0)
            }
            call::RENDER_PASS_ENCODER_DRAW => {
                let (vertices, instances, first, first_instance) = (a32(1)?, a32(2)?, a32(3)?, a32(4)?);
                let end = |first: u32, count: u32| first.checked_add(count).ok_or("a draw's count is too large");
                self.pass(a(0)?)?.draw(first..end(first, vertices)?, first_instance..end(first_instance, instances)?);
                self.counted_draw(a(0)?);
                Ok(0)
            }
            call::RENDER_PASS_ENCODER_DRAW_INDEXED => {
                let (indices, instances, first, base, first_instance) = (a32(1)?, a32(2)?, a32(3)?, a32(4)? as i32, a32(5)?);
                let end = |first: u32, count: u32| first.checked_add(count).ok_or("a draw's count is too large");
                self.pass(a(0)?)?.draw_indexed(first..end(first, indices)?, base, first_instance..end(first_instance, instances)?);
                self.counted_draw(a(0)?);
                Ok(0)
            }
            call::RENDER_PASS_ENCODER_SET_VIEWPORT => {
                let v = [f32_of(1)?, f32_of(2)?, f32_of(3)?, f32_of(4)?, f32_of(5)?, f32_of(6)?];
                // A driver is not asked what it makes of what is no number.
                if v.iter().any(|f| !f.is_finite()) {
                    return Err("a viewport that is not of finite numbers".into());
                }
                self.pass(a(0)?)?.set_viewport(v[0], v[1], v[2], v[3], v[4], v[5]);
                Ok(0)
            }
            call::RENDER_PASS_ENCODER_SET_SCISSOR_RECT => {
                let r = [a32(1)?, a32(2)?, a32(3)?, a32(4)?];
                self.pass(a(0)?)?.set_scissor_rect(r[0], r[1], r[2], r[3]);
                Ok(0)
            }
            call::RENDER_PASS_ENCODER_SET_STENCIL_REFERENCE => {
                let reference = a32(1)?;
                self.pass(a(0)?)?.set_stencil_reference(reference);
                Ok(0)
            }
            call::RENDER_PASS_ENCODER_SET_BLEND_CONSTANT => {
                let c: abi::Color = g.get(a(1)?)?;
                self.pass(a(0)?)?.set_blend_constant(wgpu::Color { r: c.r, g: c.g, b: c.b, a: c.a });
                Ok(0)
            }
            call::RENDER_PASS_ENCODER_END => match self.object(a(0)?)? {
                Object::RenderPass(pass) => {
                    pass.take().ok_or("a render pass ended twice")?;
                    if let Some(r) = self.passes.as_mut() {
                        r.ended(a(0)?);
                    }
                    Ok(0)
                }
                other => Err(format!("{} where a render pass is needed", other.kind())),
            },

            call::ADAPTER_GET_LIMITS | call::DEVICE_GET_LIMITS => {
                match self.object(a(0)?)? {
                    Object::Adapter | Object::Device(_) => {}
                    other => return Err(format!("{} where an adapter or a device is needed", other.kind())),
                }
                let asked: abi::Limits = g.get(a(1)?)?;
                let out = abi::Limits { next_in_chain: asked.next_in_chain, ..limits_of(&self.device.limits()) };
                // Field by field over the cartridge's own bytes: the gaps
                // between fields keep what it had there, not this process's.
                let mut bytes = asked.bytes();
                macro_rules! fields {
                    ($($field:ident)*) => {$({
                        let (at, value) = (std::mem::offset_of!(abi::Limits, $field), out.$field.to_le_bytes());
                        bytes[at..at + value.len()].copy_from_slice(&value);
                    })*};
                }
                fields!(next_in_chain max_texture_dimension_1d max_texture_dimension_2d max_texture_dimension_3d max_texture_array_layers
                    max_bind_groups max_bind_groups_plus_vertex_buffers max_bindings_per_bind_group
                    max_dynamic_uniform_buffers_per_pipeline_layout max_dynamic_storage_buffers_per_pipeline_layout
                    max_sampled_textures_per_shader_stage max_samplers_per_shader_stage max_storage_buffers_per_shader_stage
                    max_storage_textures_per_shader_stage max_uniform_buffers_per_shader_stage max_uniform_buffer_binding_size
                    max_storage_buffer_binding_size min_uniform_buffer_offset_alignment min_storage_buffer_offset_alignment
                    max_vertex_buffers max_buffer_size max_vertex_attributes max_vertex_buffer_array_stride
                    max_inter_stage_shader_variables max_color_attachments max_color_attachment_bytes_per_sample
                    max_compute_workgroup_storage_size max_compute_invocations_per_workgroup max_compute_workgroup_size_x
                    max_compute_workgroup_size_y max_compute_workgroup_size_z max_compute_workgroups_per_dimension max_immediate_size);
                g.put(a(1)?, &bytes)?;
                Ok(STATUS_SUCCESS)
            }
            call::ADAPTER_HAS_FEATURE | call::DEVICE_HAS_FEATURE => {
                match self.object(a(0)?)? {
                    Object::Adapter | Object::Device(_) => {}
                    other => return Err(format!("{} where an adapter or a device is needed", other.kind())),
                }
                Ok(self.has_feature(a32(1)?) as u64)
            }

            call::TEXTURE_GET_WIDTH => Ok(self.texture(a(0)?)?.width() as u64),
            call::TEXTURE_GET_HEIGHT => Ok(self.texture(a(0)?)?.height() as u64),
            call::TEXTURE_GET_DEPTH_OR_ARRAY_LAYERS => Ok(self.texture(a(0)?)?.depth_or_array_layers() as u64),
            call::TEXTURE_GET_MIP_LEVEL_COUNT => Ok(self.texture(a(0)?)?.mip_level_count() as u64),
            call::TEXTURE_GET_SAMPLE_COUNT => Ok(self.texture(a(0)?)?.sample_count() as u64),
            // What the texture was made with, as WebGPU names it: the name
            // that this console reads as the same thing.
            call::TEXTURE_GET_FORMAT => {
                let format = self.texture(a(0)?)?.format();
                Ok((1..512u32).find(|&v| conv::format(v).is_ok_and(|f| f == format)).unwrap_or(0) as u64)
            }
            call::TEXTURE_GET_DIMENSION => {
                let dimension = self.texture(a(0)?)?.dimension();
                Ok((1..=3u32).find(|&v| conv::dimension(v).is_ok_and(|d| d == dimension)).unwrap_or(0) as u64)
            }
            call::TEXTURE_GET_USAGE => {
                let usage = self.texture(a(0)?)?.usage();
                Ok((0..32).map(|bit| 1u64 << bit).filter(|&v| conv::texture_usage(v).is_ok_and(|u| !u.is_empty() && usage.contains(u))).sum())
            }
            call::BUFFER_GET_USAGE => {
                let usage = self.buffer(a(0)?)?.usage();
                Ok((0..32).map(|bit| 1u64 << bit).filter(|&v| conv::buffer_usage(v).is_ok_and(|u| !u.is_empty() && usage.contains(u))).sum())
            }

            call::COMMAND_ENCODER_CLEAR_BUFFER => {
                let buffer = self.buffer(a(1)?)?;
                let (offset, size) = (a(2)?, a(3)?);
                whole(&buffer, offset, size)?;
                self.encoder(a(0)?)?.clear_buffer(&buffer, offset, (size != u64::MAX).then_some(size));
                Ok(0)
            }
            call::COMMAND_ENCODER_COPY_BUFFER_TO_TEXTURE => {
                let from: abi::TexelCopyBufferInfo = g.get(a(1)?)?;
                let to: abi::TexelCopyTextureInfo = g.get(a(2)?)?;
                let size: abi::Extent3D = g.get(a(3)?)?;
                let buffer = self.buffer(from.buffer)?;
                let texture = self.texture(to.texture)?;
                let stride = |v: u32| (v != u32::MAX).then_some(v);
                self.encoder(a(0)?)?.copy_buffer_to_texture(
                    wgpu::TexelCopyBufferInfo {
                        buffer: &buffer,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: from.layout.offset,
                            bytes_per_row: stride(from.layout.bytes_per_row),
                            rows_per_image: stride(from.layout.rows_per_image),
                        },
                    },
                    wgpu::TexelCopyTextureInfo {
                        texture: &texture,
                        mip_level: to.mip_level,
                        origin: wgpu::Origin3d { x: to.origin.x, y: to.origin.y, z: to.origin.z },
                        aspect: conv::aspect(to.aspect)?,
                    },
                    wgpu::Extent3d { width: size.width, height: size.height, depth_or_array_layers: size.depth_or_array_layers },
                );
                Ok(0)
            }

            // Draws and dispatches whose numbers are in a buffer.
            call::RENDER_PASS_ENCODER_DRAW_INDIRECT | call::RENDER_PASS_ENCODER_DRAW_INDEXED_INDIRECT => {
                let buffer = self.buffer(a(1)?)?;
                let offset = a(2)?;
                let pass = self.pass(a(0)?)?;
                if function == call::RENDER_PASS_ENCODER_DRAW_INDIRECT {
                    pass.draw_indirect(&buffer, offset);
                } else {
                    pass.draw_indexed_indirect(&buffer, offset);
                }
                self.counted_draw(a(0)?);
                Ok(0)
            }
            call::COMPUTE_PASS_ENCODER_DISPATCH_WORKGROUPS_INDIRECT => {
                let buffer = self.buffer(a(1)?)?;
                let offset = a(2)?;
                self.compute_pass(a(0)?)?.dispatch_workgroups_indirect(&buffer, offset);
                Ok(0)
            }

            // Queries.
            call::DEVICE_CREATE_QUERY_SET => {
                self.device(a(0)?)?;
                let desc: abi::QuerySetDescriptor = g.get(a(1)?)?;
                let label = g.string(desc.label)?;
                let ty = match desc.type_ {
                    enums::query_type::OCCLUSION => wgpu::QueryType::Occlusion,
                    enums::query_type::TIMESTAMP if self.has_feature(enums::feature_name::TIMESTAMP_QUERY) => wgpu::QueryType::Timestamp,
                    enums::query_type::TIMESTAMP => return Err("timestamp queries, which this console's GPU has not here: ask first (wgpuDeviceHasFeature)".into()),
                    other => return Err(format!("{other} is not a kind of query")),
                };
                let set = self.device.create_query_set(&wgpu::QuerySetDescriptor { label: label.as_deref(), ty, count: desc.count });
                Ok(self.insert(Object::QuerySet(set, desc.type_, desc.count)))
            }
            call::QUERY_SET_DESTROY => {
                self.query_set(a(0)?)?;
                Ok(0)
            }
            call::QUERY_SET_GET_TYPE | call::QUERY_SET_GET_COUNT => match self.object(a(0)?)? {
                Object::QuerySet(_, ty, count) => Ok(if function == call::QUERY_SET_GET_TYPE { *ty } else { *count } as u64),
                other => Err(format!("{} where a query set is needed", other.kind())),
            },
            call::COMMAND_ENCODER_RESOLVE_QUERY_SET => {
                let set = self.query_set(a(1)?)?;
                let (first, count) = (a32(2)?, a32(3)?);
                let buffer = self.buffer(a(4)?)?;
                let end = first.checked_add(count).ok_or("more queries than a set holds")?;
                self.encoder(a(0)?)?.resolve_query_set(&set, first..end, &buffer, a(5)?);
                Ok(0)
            }
            call::COMMAND_ENCODER_WRITE_TIMESTAMP => {
                let set = self.query_set(a(1)?)?;
                let index = a32(2)?;
                self.encoder(a(0)?)?.write_timestamp(&set, index);
                Ok(0)
            }
            call::RENDER_PASS_ENCODER_BEGIN_OCCLUSION_QUERY => {
                let index = a32(1)?;
                self.pass(a(0)?)?.begin_occlusion_query(index);
                Ok(0)
            }
            call::RENDER_PASS_ENCODER_END_OCCLUSION_QUERY => {
                self.pass(a(0)?)?.end_occlusion_query();
                Ok(0)
            }

            // Render bundles: commands kept, and drawn where a pass asks.
            call::DEVICE_CREATE_RENDER_BUNDLE_ENCODER => {
                self.device(a(0)?)?;
                let desc: abi::RenderBundleEncoderDescriptor = g.get(a(1)?)?;
                let label = g.string(desc.label)?;
                let color_formats = g.array::<u32>(desc.color_formats, desc.color_format_count)?.into_iter().map(conv::format_or_none).collect::<R<Vec<_>>>()?;
                let depth_stencil = conv::format_or_none(desc.depth_stencil_format)?.map(|format| wgpu::RenderBundleDepthStencil {
                    format,
                    depth_read_only: desc.depth_read_only != 0,
                    stencil_read_only: desc.stencil_read_only != 0,
                });
                let sample_count = desc.sample_count.max(1);
                for format in color_formats.iter().flatten().copied().chain(depth_stencil.iter().map(|ds| ds.format)) {
                    self.builder().check_attachment(format, sample_count)?;
                }
                let bundle = Bundle { label, color_formats, depth_stencil, sample_count, commands: Vec::new() };
                Ok(self.insert(Object::BundleEncoder(Some(bundle))))
            }
            call::RENDER_BUNDLE_ENCODER_SET_PIPELINE => {
                let pipeline = match self.object(a(1)?)? {
                    Object::RenderPipeline(p) => p.clone(),
                    other => return Err(format!("{} where a render pipeline is needed", other.kind())),
                };
                self.bundle(a(0)?)?.commands.push(BundleCommand::Pipeline(pipeline));
                Ok(0)
            }
            call::RENDER_BUNDLE_ENCODER_SET_BIND_GROUP => {
                let index = a32(1)?;
                let group = match a(2)? {
                    0 => None,
                    handle => match self.object(handle)? {
                        Object::BindGroup(b) => Some(b.clone()),
                        other => return Err(format!("{} where a bind group is needed", other.kind())),
                    },
                };
                let offsets = g.array::<u32>(a(4)?, a(3)?)?;
                self.bundle(a(0)?)?.commands.push(BundleCommand::BindGroup(index, group, offsets));
                Ok(0)
            }
            call::RENDER_BUNDLE_ENCODER_SET_VERTEX_BUFFER => {
                let (slot, offset, size) = (a32(1)?, a(3)?, a(4)?);
                let buffer = self.buffer(a(2)?)?;
                let end = whole(&buffer, offset, size)?;
                self.bundle(a(0)?)?.commands.push(BundleCommand::VertexBuffer(slot, buffer, offset, end));
                Ok(0)
            }
            call::RENDER_BUNDLE_ENCODER_SET_INDEX_BUFFER => {
                let (format, offset, size) = (conv::index_format(a32(2)?)?, a(3)?, a(4)?);
                let buffer = self.buffer(a(1)?)?;
                let end = whole(&buffer, offset, size)?;
                self.bundle(a(0)?)?.commands.push(BundleCommand::IndexBuffer(buffer, format, offset, end));
                Ok(0)
            }
            call::RENDER_BUNDLE_ENCODER_DRAW => {
                let (vertices, instances, first, first_instance) = (a32(1)?, a32(2)?, a32(3)?, a32(4)?);
                let end = |first: u32, count: u32| first.checked_add(count).ok_or("a draw's count is too large");
                let command = BundleCommand::Draw(first..end(first, vertices)?, first_instance..end(first_instance, instances)?);
                self.bundle(a(0)?)?.commands.push(command);
                Ok(0)
            }
            call::RENDER_BUNDLE_ENCODER_DRAW_INDEXED => {
                let (indices, instances, first, base, first_instance) = (a32(1)?, a32(2)?, a32(3)?, a32(4)? as i32, a32(5)?);
                let end = |first: u32, count: u32| first.checked_add(count).ok_or("a draw's count is too large");
                let command = BundleCommand::DrawIndexed(first..end(first, indices)?, base, first_instance..end(first_instance, instances)?);
                self.bundle(a(0)?)?.commands.push(command);
                Ok(0)
            }
            call::RENDER_BUNDLE_ENCODER_DRAW_INDIRECT | call::RENDER_BUNDLE_ENCODER_DRAW_INDEXED_INDIRECT => {
                let buffer = self.buffer(a(1)?)?;
                let offset = a(2)?;
                let command = if function == call::RENDER_BUNDLE_ENCODER_DRAW_INDIRECT { BundleCommand::DrawIndirect(buffer, offset) } else { BundleCommand::DrawIndexedIndirect(buffer, offset) };
                self.bundle(a(0)?)?.commands.push(command);
                Ok(0)
            }
            call::RENDER_BUNDLE_ENCODER_FINISH => {
                let label = g.opt::<abi::RenderBundleDescriptor>(a(1)?)?.map(|desc| g.string(desc.label)).transpose()?.flatten();
                let bundle = match self.object(a(0)?)? {
                    Object::BundleEncoder(b) => b.take().ok_or("a render bundle encoder finished twice")?,
                    other => return Err(format!("{} where a render bundle encoder is needed", other.kind())),
                };
                let draws = bundle.commands.iter().filter(|c| matches!(c, BundleCommand::Draw(..) | BundleCommand::DrawIndexed(..) | BundleCommand::DrawIndirect(..) | BundleCommand::DrawIndexedIndirect(..))).count() as u64;
                let made = bundle.finish(&self.device, label.as_deref());
                let handle = self.insert(Object::RenderBundle(made));
                if let Some(r) = self.passes.as_mut() {
                    r.bundle_made(handle, draws);
                }
                Ok(handle)
            }
            call::RENDER_PASS_ENCODER_EXECUTE_BUNDLES => {
                let mut bundles = Vec::new();
                for handle in g.array::<Ptr>(a(2)?, a(1)?)? {
                    if let Some(r) = self.passes.as_mut() {
                        r.bundle_run(a(0)?, handle);
                    }
                    match self.object(handle)? {
                        Object::RenderBundle(b) => bundles.push(b.clone()),
                        other => return Err(format!("{} where a render bundle is needed", other.kind())),
                    }
                }
                self.pass(a(0)?)?.execute_bundles(bundles.iter());
                Ok(0)
            }

            _ => Err("this console does not have it yet".into()),
        }
    }

    fn timestamp_writes(&mut self, g: &Guest, at: impl Into<u64>) -> R<Stamps> {
        let Some(writes) = g.opt::<abi::PassTimestampWrites>(at)? else { return Ok(None) };
        if !self.has_feature(enums::feature_name::TIMESTAMP_QUERY) {
            return Err("timestamp queries, which this console's GPU has not here: ask first (wgpuDeviceHasFeature)".into());
        }
        let index = |v: u32| (v != u32::MAX).then_some(v);
        Ok(Some((self.query_set(writes.query_set)?, index(writes.beginning_of_pass_write_index), index(writes.end_of_pass_write_index))))
    }

    fn compute_recipe(&mut self, g: &Guest, at: u64) -> R<(recipe::Compute, Option<String>)> {
        let desc: abi::ComputePipelineDescriptor = g.get(at)?;
        let layout = self.layout_of(desc.layout)?;
        if desc.compute.constant_count != 0 {
            return Err("pipeline constants: this console does not have them yet".into());
        }
        let label = g.string(desc.label)?;
        let recipe = recipe::Compute { layout, module: self.module_hash(desc.compute.module)?, entry: g.string(desc.compute.entry_point)? };
        Ok((recipe, label))
    }

    fn render_recipe(&mut self, g: &Guest, at: u64) -> R<(Recipe, Option<String>)> {
        let desc: abi::RenderPipelineDescriptor = g.get(at)?;
        // As of a compute pipeline's: ignored, they would leave the shader its defaults.
        if desc.vertex.constant_count != 0 || g.opt::<abi::FragmentState>(desc.fragment)?.is_some_and(|f| f.constant_count != 0) {
            return Err("pipeline constants: this console does not have them yet".into());
        }
        let label = g.string(desc.label)?;
        let mut r = Recipe { layout: self.layout_of(desc.layout)?, vertex: self.module_hash(desc.vertex.module)?, vertex_entry: g.string(desc.vertex.entry_point)?, ..Default::default() };
        for l in g.array::<abi::VertexBufferLayout>(desc.vertex.buffers, desc.vertex.buffer_count)? {
            let attributes =
                g.array::<abi::VertexAttribute>(l.attributes, l.attribute_count)?.iter().map(|a| (a.format, a.offset, a.shader_location)).collect();
            r.buffers.push(recipe::Buffer { step_mode: l.step_mode, stride: l.array_stride, attributes });
        }
        let p = desc.primitive;
        r.primitive = [p.topology, p.strip_index_format, p.front_face, p.cull_mode, (p.unclipped_depth != 0) as u32];
        r.depth_stencil = g.opt::<abi::DepthStencilState>(desc.depth_stencil)?.map(|s| {
            let face = |f: abi::StencilFaceState| [f.compare, f.fail_op, f.depth_fail_op, f.pass_op];
            recipe::DepthStencil {
                format: s.format,
                depth_write: s.depth_write_enabled,
                depth_compare: s.depth_compare,
                faces: [face(s.stencil_front), face(s.stencil_back)],
                read_mask: s.stencil_read_mask,
                write_mask: s.stencil_write_mask,
                bias: s.depth_bias,
                slope_scale: s.depth_bias_slope_scale,
                clamp: s.depth_bias_clamp,
            }
        });
        let m = desc.multisample;
        r.multisample = [m.count.max(1), m.mask, (m.alpha_to_coverage_enabled != 0) as u32];
        if let Some(f) = g.opt::<abi::FragmentState>(desc.fragment)? {
            let mut fragment = recipe::Fragment { module: self.module_hash(f.module)?, entry: g.string(f.entry_point)?, targets: Vec::new() };
            for t in g.array::<abi::ColorTargetState>(f.targets, f.target_count)? {
                let part = |c: abi::BlendComponent| [c.operation, c.src_factor, c.dst_factor];
                let blend = g.opt::<abi::BlendState>(t.blend)?.map(|b| [part(b.color), part(b.alpha)]);
                fragment.targets.push(recipe::Target { format: t.format, blend, write_mask: t.write_mask });
            }
            r.fragment = Some(fragment);
        }
        Ok((r, label))
    }

    fn begin_render_pass(&mut self, g: &Guest, encoder: u64, at: u64) -> R<wgpu::RenderPass<'static>> {
        let desc: abi::RenderPassDescriptor = g.get(at)?;
        let occlusion = if desc.occlusion_query_set == 0 { None } else { Some(self.query_set(desc.occlusion_query_set)?) };
        let stamps = self.timestamp_writes(g, desc.timestamp_writes)?;
        let label = g.string(desc.label)?;
        let colors: Vec<abi::RenderPassColorAttachment> = g.array(desc.color_attachments, desc.color_attachment_count)?;
        // The views first, then the attachments that borrow them.
        let mut views = Vec::new();
        for c in &colors {
            let view = if c.view == 0 { None } else { Some(self.view(c.view)?) };
            let resolve = if c.resolve_target == 0 {
                None
            } else {
                let (target, format) = self.view_with_format(c.resolve_target)?;
                let caps = self.builder().check_attachment(format, 1)?;
                if !caps.flags.contains(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE) {
                    return Err(format!("{format:?} is not a resolve target on the console"));
                }
                Some(target)
            };
            views.push((view, resolve));
        }
        let mut attachments = Vec::new();
        for (c, (view, resolve)) in colors.iter().zip(&views) {
            attachments.push(match view {
                None => None,
                Some(view) => Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: (c.depth_slice != u32::MAX).then_some(c.depth_slice),
                    resolve_target: resolve.as_ref(),
                    ops: wgpu::Operations {
                        load: conv::load(c.load_op, wgpu::Color { r: c.clear_value.r, g: c.clear_value.g, b: c.clear_value.b, a: c.clear_value.a })?,
                        store: conv::store(c.store_op)?,
                    },
                }),
            });
        }
        let depth = g.opt::<abi::RenderPassDepthStencilAttachment>(desc.depth_stencil_attachment)?;
        let depth_view = depth.map(|d| self.view(d.view)).transpose()?;
        if let Some(r) = self.passes.as_mut() {
            r.begin(label.as_deref());
            for (i, (c, (view, resolve))) in colors.iter().zip(&views).enumerate() {
                if let Some(view) = view {
                    r.attachment(format!("c{i}"), c.view, view, None, c.load_op, c.store_op, false);
                }
                if let Some(resolve) = resolve {
                    r.attachment(format!("r{i}"), c.resolve_target, resolve, None, 0, 0, true);
                }
            }
            if let (Some(d), Some(view)) = (&depth, &depth_view) {
                let format = view.texture().format();
                if format.has_depth_aspect() {
                    r.attachment("d".into(), d.view, view, Some(wgpu::TextureAspect::DepthOnly), d.depth_load_op, d.depth_store_op, false);
                }
                if format.has_stencil_aspect() {
                    r.attachment("s".into(), d.view, view, Some(wgpu::TextureAspect::StencilOnly), d.stencil_load_op, d.stencil_store_op, false);
                }
            }
        }
        let depth_attachment = match (&depth, &depth_view) {
            (Some(d), Some(view)) => Some(wgpu::RenderPassDepthStencilAttachment {
                view,
                // Neither operation given: that part is not used, or is read only.
                depth_ops: if d.depth_load_op == 0 && d.depth_store_op == 0 {
                    None
                } else {
                    Some(wgpu::Operations { load: conv::load(d.depth_load_op, d.depth_clear_value)?, store: conv::store(d.depth_store_op)? })
                },
                stencil_ops: if d.stencil_load_op == 0 && d.stencil_store_op == 0 {
                    None
                } else {
                    Some(wgpu::Operations { load: conv::load(d.stencil_load_op, d.stencil_clear_value)?, store: conv::store(d.stencil_store_op)? })
                },
            }),
            _ => None,
        };
        let pass = self.encoder(encoder)?.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: label.as_deref(),
            color_attachments: &attachments,
            depth_stencil_attachment: depth_attachment,
            timestamp_writes: stamps.as_ref().map(|(set, begin, end)| wgpu::RenderPassTimestampWrites { query_set: set, beginning_of_pass_write_index: *begin, end_of_pass_write_index: *end }),
            occlusion_query_set: occlusion.as_ref(),
            multiview_mask: None,
        });
        Ok(pass.forget_lifetime())
    }
}
