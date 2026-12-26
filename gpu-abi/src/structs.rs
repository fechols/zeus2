//! Generated from `webgpu.h`: the header's structures that hold a pointer, a
//! `size_t` or an object, as a cartridge lays them out (`Ptr` and `Size` are its own).

use super::{CallbackInfo, ChainedStruct, ImmediateCallbackInfo, Ptr, Size, StringView};
use crate::Plain;
use crate::abi::*;

/// `WGPUAdapterInfo`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct AdapterInfo {
    pub next_in_chain: Ptr,
    pub vendor: StringView,
    pub architecture: StringView,
    pub device: StringView,
    pub description: StringView,
    pub backend_type: u32,
    pub adapter_type: u32,
    pub vendor_id: u32,
    pub device_id: u32,
    pub subgroup_min_size: u32,
    pub subgroup_max_size: u32,
}
unsafe impl Plain for AdapterInfo {}
impl AdapterInfo {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        vendor: StringView::INIT,
        architecture: StringView::INIT,
        device: StringView::INIT,
        description: StringView::INIT,
        backend_type: 0x0,
        adapter_type: 0,
        vendor_id: 0,
        device_id: 0,
        subgroup_min_size: 0,
        subgroup_max_size: 0,
    };
}

/// `WGPUBindGroupDescriptor`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct BindGroupDescriptor {
    pub next_in_chain: Ptr,
    pub label: StringView,
    pub layout: Ptr,
    pub entry_count: Size,
    pub entries: Ptr,
}
unsafe impl Plain for BindGroupDescriptor {}
impl BindGroupDescriptor {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        label: StringView::INIT,
        layout: 0,
        entry_count: 0,
        entries: 0,
    };
}

/// `WGPUBindGroupEntry`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct BindGroupEntry {
    pub next_in_chain: Ptr,
    pub binding: u32,
    pub buffer: Ptr,
    pub offset: u64,
    pub size: u64,
    pub sampler: Ptr,
    pub texture_view: Ptr,
}
unsafe impl Plain for BindGroupEntry {}
impl BindGroupEntry {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        binding: 0,
        buffer: 0,
        offset: 0,
        size: u64::MAX,
        sampler: 0,
        texture_view: 0,
    };
}

/// `WGPUBindGroupLayoutDescriptor`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct BindGroupLayoutDescriptor {
    pub next_in_chain: Ptr,
    pub label: StringView,
    pub entry_count: Size,
    pub entries: Ptr,
}
unsafe impl Plain for BindGroupLayoutDescriptor {}
impl BindGroupLayoutDescriptor {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        label: StringView::INIT,
        entry_count: 0,
        entries: 0,
    };
}

/// `WGPUBindGroupLayoutEntry`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct BindGroupLayoutEntry {
    pub next_in_chain: Ptr,
    pub binding: u32,
    pub visibility: u64,
    pub binding_array_size: u32,
    pub buffer: BufferBindingLayout,
    pub sampler: SamplerBindingLayout,
    pub texture: TextureBindingLayout,
    pub storage_texture: StorageTextureBindingLayout,
}
unsafe impl Plain for BindGroupLayoutEntry {}
impl BindGroupLayoutEntry {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        binding: 0,
        visibility: 0x0,
        binding_array_size: 0,
        buffer: unsafe { core::mem::zeroed() },
        sampler: unsafe { core::mem::zeroed() },
        texture: unsafe { core::mem::zeroed() },
        storage_texture: unsafe { core::mem::zeroed() },
    };
}

/// `WGPUBufferBindingLayout`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct BufferBindingLayout {
    pub next_in_chain: Ptr,
    pub type_: u32,
    pub has_dynamic_offset: u32,
    pub min_binding_size: u64,
}
unsafe impl Plain for BufferBindingLayout {}
impl BufferBindingLayout {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        type_: 0x1,
        has_dynamic_offset: 0,
        min_binding_size: 0,
    };
}

/// `WGPUBufferDescriptor`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct BufferDescriptor {
    pub next_in_chain: Ptr,
    pub label: StringView,
    pub usage: u64,
    pub size: u64,
    pub mapped_at_creation: u32,
}
unsafe impl Plain for BufferDescriptor {}
impl BufferDescriptor {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        label: StringView::INIT,
        usage: 0x0,
        size: 0,
        mapped_at_creation: 0,
    };
}

/// `WGPUColorTargetState`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ColorTargetState {
    pub next_in_chain: Ptr,
    pub format: u32,
    pub blend: Ptr,
    pub write_mask: u64,
}
unsafe impl Plain for ColorTargetState {}
impl ColorTargetState {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        format: 0x0,
        blend: 0,
        write_mask: 0xf,
    };
}

/// `WGPUCommandBufferDescriptor`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct CommandBufferDescriptor {
    pub next_in_chain: Ptr,
    pub label: StringView,
}
unsafe impl Plain for CommandBufferDescriptor {}
impl CommandBufferDescriptor {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        label: StringView::INIT,
    };
}

/// `WGPUCommandEncoderDescriptor`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct CommandEncoderDescriptor {
    pub next_in_chain: Ptr,
    pub label: StringView,
}
unsafe impl Plain for CommandEncoderDescriptor {}
impl CommandEncoderDescriptor {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        label: StringView::INIT,
    };
}

/// `WGPUCompatibilityModeLimits`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct CompatibilityModeLimits {
    pub chain: ChainedStruct,
    pub max_storage_buffers_in_vertex_stage: u32,
    pub max_storage_textures_in_vertex_stage: u32,
    pub max_storage_buffers_in_fragment_stage: u32,
    pub max_storage_textures_in_fragment_stage: u32,
}
unsafe impl Plain for CompatibilityModeLimits {}
impl CompatibilityModeLimits {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        chain: ChainedStruct { next: 0, s_type: 15 },
        max_storage_buffers_in_vertex_stage: u32::MAX,
        max_storage_textures_in_vertex_stage: u32::MAX,
        max_storage_buffers_in_fragment_stage: u32::MAX,
        max_storage_textures_in_fragment_stage: u32::MAX,
    };
}

/// `WGPUCompilationInfo`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct CompilationInfo {
    pub next_in_chain: Ptr,
    pub message_count: Size,
    pub messages: Ptr,
}
unsafe impl Plain for CompilationInfo {}
impl CompilationInfo {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        message_count: 0,
        messages: 0,
    };
}

/// `WGPUCompilationMessage`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct CompilationMessage {
    pub next_in_chain: Ptr,
    pub message: StringView,
    pub type_: u32,
    pub line_num: u64,
    pub line_pos: u64,
    pub offset: u64,
    pub length: u64,
}
unsafe impl Plain for CompilationMessage {}
impl CompilationMessage {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        message: StringView::INIT,
        type_: 0,
        line_num: 0,
        line_pos: 0,
        offset: 0,
        length: 0,
    };
}

/// `WGPUComputePassDescriptor`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ComputePassDescriptor {
    pub next_in_chain: Ptr,
    pub label: StringView,
    pub timestamp_writes: Ptr,
}
unsafe impl Plain for ComputePassDescriptor {}
impl ComputePassDescriptor {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        label: StringView::INIT,
        timestamp_writes: 0,
    };
}

/// `WGPUComputePipelineDescriptor`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ComputePipelineDescriptor {
    pub next_in_chain: Ptr,
    pub label: StringView,
    pub layout: Ptr,
    pub compute: ComputeState,
}
unsafe impl Plain for ComputePipelineDescriptor {}
impl ComputePipelineDescriptor {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        label: StringView::INIT,
        layout: 0,
        compute: ComputeState::INIT,
    };
}

/// `WGPUComputeState`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ComputeState {
    pub next_in_chain: Ptr,
    pub module: Ptr,
    pub entry_point: StringView,
    pub constant_count: Size,
    pub constants: Ptr,
}
unsafe impl Plain for ComputeState {}
impl ComputeState {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        module: 0,
        entry_point: StringView::INIT,
        constant_count: 0,
        constants: 0,
    };
}

/// `WGPUConstantEntry`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ConstantEntry {
    pub next_in_chain: Ptr,
    pub key: StringView,
    pub value: f64,
}
unsafe impl Plain for ConstantEntry {}
impl ConstantEntry {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        key: StringView::INIT,
        value: 0.0,
    };
}

/// `WGPUDepthStencilState`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct DepthStencilState {
    pub next_in_chain: Ptr,
    pub format: u32,
    pub depth_write_enabled: u32,
    pub depth_compare: u32,
    pub stencil_front: StencilFaceState,
    pub stencil_back: StencilFaceState,
    pub stencil_read_mask: u32,
    pub stencil_write_mask: u32,
    pub depth_bias: i32,
    pub depth_bias_slope_scale: f32,
    pub depth_bias_clamp: f32,
}
unsafe impl Plain for DepthStencilState {}
impl DepthStencilState {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        format: 0x0,
        depth_write_enabled: 0x2,
        depth_compare: 0x0,
        stencil_front: StencilFaceState::INIT,
        stencil_back: StencilFaceState::INIT,
        stencil_read_mask: 0xFFFFFFFF,
        stencil_write_mask: 0xFFFFFFFF,
        depth_bias: 0,
        depth_bias_slope_scale: 0.0,
        depth_bias_clamp: 0.0,
    };
}

/// `WGPUDeviceDescriptor`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct DeviceDescriptor {
    pub next_in_chain: Ptr,
    pub label: StringView,
    pub required_feature_count: Size,
    pub required_features: Ptr,
    pub required_limits: Ptr,
    pub default_queue: QueueDescriptor,
    pub device_lost_callback_info: CallbackInfo,
    pub uncaptured_error_callback_info: ImmediateCallbackInfo,
}
unsafe impl Plain for DeviceDescriptor {}
impl DeviceDescriptor {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        label: StringView::INIT,
        required_feature_count: 0,
        required_features: 0,
        required_limits: 0,
        default_queue: QueueDescriptor::INIT,
        device_lost_callback_info: CallbackInfo::INIT,
        uncaptured_error_callback_info: ImmediateCallbackInfo::INIT,
    };
}

/// `WGPUExternalTextureBindingEntry`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ExternalTextureBindingEntry {
    pub chain: ChainedStruct,
    pub external_texture: Ptr,
}
unsafe impl Plain for ExternalTextureBindingEntry {}
impl ExternalTextureBindingEntry {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        chain: ChainedStruct { next: 0, s_type: 14 },
        external_texture: 0,
    };
}

/// `WGPUExternalTextureBindingLayout`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ExternalTextureBindingLayout {
    pub chain: ChainedStruct,
}
unsafe impl Plain for ExternalTextureBindingLayout {}
impl ExternalTextureBindingLayout {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        chain: ChainedStruct { next: 0, s_type: 13 },
    };
}

/// `WGPUFragmentState`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FragmentState {
    pub next_in_chain: Ptr,
    pub module: Ptr,
    pub entry_point: StringView,
    pub constant_count: Size,
    pub constants: Ptr,
    pub target_count: Size,
    pub targets: Ptr,
}
unsafe impl Plain for FragmentState {}
impl FragmentState {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        module: 0,
        entry_point: StringView::INIT,
        constant_count: 0,
        constants: 0,
        target_count: 0,
        targets: 0,
    };
}

/// `WGPUInstanceDescriptor`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct InstanceDescriptor {
    pub next_in_chain: Ptr,
    pub required_feature_count: Size,
    pub required_features: Ptr,
    pub required_limits: Ptr,
}
unsafe impl Plain for InstanceDescriptor {}
impl InstanceDescriptor {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        required_feature_count: 0,
        required_features: 0,
        required_limits: 0,
    };
}

/// `WGPUInstanceLimits`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct InstanceLimits {
    pub next_in_chain: Ptr,
    pub timed_wait_any_max_count: Size,
}
unsafe impl Plain for InstanceLimits {}
impl InstanceLimits {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        timed_wait_any_max_count: 0,
    };
}

/// `WGPULimits`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Limits {
    pub next_in_chain: Ptr,
    pub max_texture_dimension_1d: u32,
    pub max_texture_dimension_2d: u32,
    pub max_texture_dimension_3d: u32,
    pub max_texture_array_layers: u32,
    pub max_bind_groups: u32,
    pub max_bind_groups_plus_vertex_buffers: u32,
    pub max_bindings_per_bind_group: u32,
    pub max_dynamic_uniform_buffers_per_pipeline_layout: u32,
    pub max_dynamic_storage_buffers_per_pipeline_layout: u32,
    pub max_sampled_textures_per_shader_stage: u32,
    pub max_samplers_per_shader_stage: u32,
    pub max_storage_buffers_per_shader_stage: u32,
    pub max_storage_textures_per_shader_stage: u32,
    pub max_uniform_buffers_per_shader_stage: u32,
    pub max_uniform_buffer_binding_size: u64,
    pub max_storage_buffer_binding_size: u64,
    pub min_uniform_buffer_offset_alignment: u32,
    pub min_storage_buffer_offset_alignment: u32,
    pub max_vertex_buffers: u32,
    pub max_buffer_size: u64,
    pub max_vertex_attributes: u32,
    pub max_vertex_buffer_array_stride: u32,
    pub max_inter_stage_shader_variables: u32,
    pub max_color_attachments: u32,
    pub max_color_attachment_bytes_per_sample: u32,
    pub max_compute_workgroup_storage_size: u32,
    pub max_compute_invocations_per_workgroup: u32,
    pub max_compute_workgroup_size_x: u32,
    pub max_compute_workgroup_size_y: u32,
    pub max_compute_workgroup_size_z: u32,
    pub max_compute_workgroups_per_dimension: u32,
    pub max_immediate_size: u32,
}
unsafe impl Plain for Limits {}
impl Limits {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        max_texture_dimension_1d: u32::MAX,
        max_texture_dimension_2d: u32::MAX,
        max_texture_dimension_3d: u32::MAX,
        max_texture_array_layers: u32::MAX,
        max_bind_groups: u32::MAX,
        max_bind_groups_plus_vertex_buffers: u32::MAX,
        max_bindings_per_bind_group: u32::MAX,
        max_dynamic_uniform_buffers_per_pipeline_layout: u32::MAX,
        max_dynamic_storage_buffers_per_pipeline_layout: u32::MAX,
        max_sampled_textures_per_shader_stage: u32::MAX,
        max_samplers_per_shader_stage: u32::MAX,
        max_storage_buffers_per_shader_stage: u32::MAX,
        max_storage_textures_per_shader_stage: u32::MAX,
        max_uniform_buffers_per_shader_stage: u32::MAX,
        max_uniform_buffer_binding_size: u64::MAX,
        max_storage_buffer_binding_size: u64::MAX,
        min_uniform_buffer_offset_alignment: u32::MAX,
        min_storage_buffer_offset_alignment: u32::MAX,
        max_vertex_buffers: u32::MAX,
        max_buffer_size: u64::MAX,
        max_vertex_attributes: u32::MAX,
        max_vertex_buffer_array_stride: u32::MAX,
        max_inter_stage_shader_variables: u32::MAX,
        max_color_attachments: u32::MAX,
        max_color_attachment_bytes_per_sample: u32::MAX,
        max_compute_workgroup_storage_size: u32::MAX,
        max_compute_invocations_per_workgroup: u32::MAX,
        max_compute_workgroup_size_x: u32::MAX,
        max_compute_workgroup_size_y: u32::MAX,
        max_compute_workgroup_size_z: u32::MAX,
        max_compute_workgroups_per_dimension: u32::MAX,
        max_immediate_size: u32::MAX,
    };
}

/// `WGPUMultisampleState`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct MultisampleState {
    pub next_in_chain: Ptr,
    pub count: u32,
    pub mask: u32,
    pub alpha_to_coverage_enabled: u32,
}
unsafe impl Plain for MultisampleState {}
impl MultisampleState {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        count: 1,
        mask: 0xFFFFFFFF,
        alpha_to_coverage_enabled: 0,
    };
}

/// `WGPUPassTimestampWrites`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct PassTimestampWrites {
    pub next_in_chain: Ptr,
    pub query_set: Ptr,
    pub beginning_of_pass_write_index: u32,
    pub end_of_pass_write_index: u32,
}
unsafe impl Plain for PassTimestampWrites {}
impl PassTimestampWrites {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        query_set: 0,
        beginning_of_pass_write_index: u32::MAX,
        end_of_pass_write_index: u32::MAX,
    };
}

/// `WGPUPipelineLayoutDescriptor`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct PipelineLayoutDescriptor {
    pub next_in_chain: Ptr,
    pub label: StringView,
    pub bind_group_layout_count: Size,
    pub bind_group_layouts: Ptr,
    pub immediate_size: u32,
}
unsafe impl Plain for PipelineLayoutDescriptor {}
impl PipelineLayoutDescriptor {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        label: StringView::INIT,
        bind_group_layout_count: 0,
        bind_group_layouts: 0,
        immediate_size: 0,
    };
}

/// `WGPUPrimitiveState`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct PrimitiveState {
    pub next_in_chain: Ptr,
    pub topology: u32,
    pub strip_index_format: u32,
    pub front_face: u32,
    pub cull_mode: u32,
    pub unclipped_depth: u32,
}
unsafe impl Plain for PrimitiveState {}
impl PrimitiveState {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        topology: 0x0,
        strip_index_format: 0x0,
        front_face: 0x0,
        cull_mode: 0x0,
        unclipped_depth: 0,
    };
}

/// `WGPUQuerySetDescriptor`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct QuerySetDescriptor {
    pub next_in_chain: Ptr,
    pub label: StringView,
    pub type_: u32,
    pub count: u32,
}
unsafe impl Plain for QuerySetDescriptor {}
impl QuerySetDescriptor {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        label: StringView::INIT,
        type_: 0,
        count: 0,
    };
}

/// `WGPUQueueDescriptor`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct QueueDescriptor {
    pub next_in_chain: Ptr,
    pub label: StringView,
}
unsafe impl Plain for QueueDescriptor {}
impl QueueDescriptor {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        label: StringView::INIT,
    };
}

/// `WGPURenderBundleDescriptor`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RenderBundleDescriptor {
    pub next_in_chain: Ptr,
    pub label: StringView,
}
unsafe impl Plain for RenderBundleDescriptor {}
impl RenderBundleDescriptor {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        label: StringView::INIT,
    };
}

/// `WGPURenderBundleEncoderDescriptor`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RenderBundleEncoderDescriptor {
    pub next_in_chain: Ptr,
    pub label: StringView,
    pub color_format_count: Size,
    pub color_formats: Ptr,
    pub depth_stencil_format: u32,
    pub sample_count: u32,
    pub depth_read_only: u32,
    pub stencil_read_only: u32,
}
unsafe impl Plain for RenderBundleEncoderDescriptor {}
impl RenderBundleEncoderDescriptor {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        label: StringView::INIT,
        color_format_count: 0,
        color_formats: 0,
        depth_stencil_format: 0x0,
        sample_count: 1,
        depth_read_only: 0,
        stencil_read_only: 0,
    };
}

/// `WGPURenderPassColorAttachment`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RenderPassColorAttachment {
    pub next_in_chain: Ptr,
    pub view: Ptr,
    pub depth_slice: u32,
    pub resolve_target: Ptr,
    pub load_op: u32,
    pub store_op: u32,
    pub clear_value: Color,
}
unsafe impl Plain for RenderPassColorAttachment {}
impl RenderPassColorAttachment {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        view: 0,
        depth_slice: u32::MAX,
        resolve_target: 0,
        load_op: 0x0,
        store_op: 0x0,
        clear_value: Color::INIT,
    };
}

/// `WGPURenderPassDepthStencilAttachment`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RenderPassDepthStencilAttachment {
    pub next_in_chain: Ptr,
    pub view: Ptr,
    pub depth_load_op: u32,
    pub depth_store_op: u32,
    pub depth_clear_value: f32,
    pub depth_read_only: u32,
    pub stencil_load_op: u32,
    pub stencil_store_op: u32,
    pub stencil_clear_value: u32,
    pub stencil_read_only: u32,
}
unsafe impl Plain for RenderPassDepthStencilAttachment {}
impl RenderPassDepthStencilAttachment {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        view: 0,
        depth_load_op: 0x0,
        depth_store_op: 0x0,
        depth_clear_value: f32::NAN,
        depth_read_only: 0,
        stencil_load_op: 0x0,
        stencil_store_op: 0x0,
        stencil_clear_value: 0,
        stencil_read_only: 0,
    };
}

/// `WGPURenderPassDescriptor`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RenderPassDescriptor {
    pub next_in_chain: Ptr,
    pub label: StringView,
    pub color_attachment_count: Size,
    pub color_attachments: Ptr,
    pub depth_stencil_attachment: Ptr,
    pub occlusion_query_set: Ptr,
    pub timestamp_writes: Ptr,
}
unsafe impl Plain for RenderPassDescriptor {}
impl RenderPassDescriptor {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        label: StringView::INIT,
        color_attachment_count: 0,
        color_attachments: 0,
        depth_stencil_attachment: 0,
        occlusion_query_set: 0,
        timestamp_writes: 0,
    };
}

/// `WGPURenderPassMaxDrawCount`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RenderPassMaxDrawCount {
    pub chain: ChainedStruct,
    pub max_draw_count: u64,
}
unsafe impl Plain for RenderPassMaxDrawCount {}
impl RenderPassMaxDrawCount {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        chain: ChainedStruct { next: 0, s_type: 3 },
        max_draw_count: 50000000,
    };
}

/// `WGPURenderPipelineDescriptor`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RenderPipelineDescriptor {
    pub next_in_chain: Ptr,
    pub label: StringView,
    pub layout: Ptr,
    pub vertex: VertexState,
    pub primitive: PrimitiveState,
    pub depth_stencil: Ptr,
    pub multisample: MultisampleState,
    pub fragment: Ptr,
}
unsafe impl Plain for RenderPipelineDescriptor {}
impl RenderPipelineDescriptor {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        label: StringView::INIT,
        layout: 0,
        vertex: VertexState::INIT,
        primitive: PrimitiveState::INIT,
        depth_stencil: 0,
        multisample: MultisampleState::INIT,
        fragment: 0,
    };
}

/// `WGPURequestAdapterOptions`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RequestAdapterOptions {
    pub next_in_chain: Ptr,
    pub feature_level: u32,
    pub power_preference: u32,
    pub force_fallback_adapter: u32,
    pub backend_type: u32,
    pub compatible_surface: Ptr,
}
unsafe impl Plain for RequestAdapterOptions {}
impl RequestAdapterOptions {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        feature_level: 0x0,
        power_preference: 0x0,
        force_fallback_adapter: 0,
        backend_type: 0x0,
        compatible_surface: 0,
    };
}

/// `WGPURequestAdapterWebXROptions`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RequestAdapterWebXROptions {
    pub chain: ChainedStruct,
    pub xr_compatible: u32,
}
unsafe impl Plain for RequestAdapterWebXROptions {}
impl RequestAdapterWebXROptions {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        chain: ChainedStruct { next: 0, s_type: 11 },
        xr_compatible: 0,
    };
}

/// `WGPUSamplerBindingLayout`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SamplerBindingLayout {
    pub next_in_chain: Ptr,
    pub type_: u32,
}
unsafe impl Plain for SamplerBindingLayout {}
impl SamplerBindingLayout {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        type_: 0x1,
    };
}

/// `WGPUSamplerDescriptor`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SamplerDescriptor {
    pub next_in_chain: Ptr,
    pub label: StringView,
    pub address_mode_u: u32,
    pub address_mode_v: u32,
    pub address_mode_w: u32,
    pub mag_filter: u32,
    pub min_filter: u32,
    pub mipmap_filter: u32,
    pub lod_min_clamp: f32,
    pub lod_max_clamp: f32,
    pub compare: u32,
    pub max_anisotropy: u16,
}
unsafe impl Plain for SamplerDescriptor {}
impl SamplerDescriptor {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        label: StringView::INIT,
        address_mode_u: 0x0,
        address_mode_v: 0x0,
        address_mode_w: 0x0,
        mag_filter: 0x0,
        min_filter: 0x0,
        mipmap_filter: 0x0,
        lod_min_clamp: 0.0,
        lod_max_clamp: 32.0,
        compare: 0x0,
        max_anisotropy: 1,
    };
}

/// `WGPUShaderModuleDescriptor`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ShaderModuleDescriptor {
    pub next_in_chain: Ptr,
    pub label: StringView,
}
unsafe impl Plain for ShaderModuleDescriptor {}
impl ShaderModuleDescriptor {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        label: StringView::INIT,
    };
}

/// `WGPUShaderSourceSPIRV`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ShaderSourceSPIRV {
    pub chain: ChainedStruct,
    pub code_size: u32,
    pub code: Ptr,
}
unsafe impl Plain for ShaderSourceSPIRV {}
impl ShaderSourceSPIRV {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        chain: ChainedStruct { next: 0, s_type: 1 },
        code_size: 0,
        code: 0,
    };
}

/// `WGPUShaderSourceWGSL`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ShaderSourceWGSL {
    pub chain: ChainedStruct,
    pub code: StringView,
}
unsafe impl Plain for ShaderSourceWGSL {}
impl ShaderSourceWGSL {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        chain: ChainedStruct { next: 0, s_type: 2 },
        code: StringView::INIT,
    };
}

/// `WGPUStorageTextureBindingLayout`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct StorageTextureBindingLayout {
    pub next_in_chain: Ptr,
    pub access: u32,
    pub format: u32,
    pub view_dimension: u32,
}
unsafe impl Plain for StorageTextureBindingLayout {}
impl StorageTextureBindingLayout {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        access: 0x1,
        format: 0x0,
        view_dimension: 0x0,
    };
}

/// `WGPUSupportedFeatures`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SupportedFeatures {
    pub feature_count: Size,
    pub features: Ptr,
}
unsafe impl Plain for SupportedFeatures {}
impl SupportedFeatures {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        feature_count: 0,
        features: 0,
    };
}

/// `WGPUSupportedInstanceFeatures`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SupportedInstanceFeatures {
    pub feature_count: Size,
    pub features: Ptr,
}
unsafe impl Plain for SupportedInstanceFeatures {}
impl SupportedInstanceFeatures {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        feature_count: 0,
        features: 0,
    };
}

/// `WGPUSupportedWGSLLanguageFeatures`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SupportedWGSLLanguageFeatures {
    pub feature_count: Size,
    pub features: Ptr,
}
unsafe impl Plain for SupportedWGSLLanguageFeatures {}
impl SupportedWGSLLanguageFeatures {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        feature_count: 0,
        features: 0,
    };
}

/// `WGPUSurfaceCapabilities`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SurfaceCapabilities {
    pub next_in_chain: Ptr,
    pub usages: u64,
    pub format_count: Size,
    pub formats: Ptr,
    pub present_mode_count: Size,
    pub present_modes: Ptr,
    pub alpha_mode_count: Size,
    pub alpha_modes: Ptr,
}
unsafe impl Plain for SurfaceCapabilities {}
impl SurfaceCapabilities {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        usages: 0x0,
        format_count: 0,
        formats: 0,
        present_mode_count: 0,
        present_modes: 0,
        alpha_mode_count: 0,
        alpha_modes: 0,
    };
}

/// `WGPUSurfaceColorManagement`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SurfaceColorManagement {
    pub chain: ChainedStruct,
    pub color_space: u32,
    pub tone_mapping_mode: u32,
}
unsafe impl Plain for SurfaceColorManagement {}
impl SurfaceColorManagement {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        chain: ChainedStruct { next: 0, s_type: 10 },
        color_space: 0,
        tone_mapping_mode: 0,
    };
}

/// `WGPUSurfaceConfiguration`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SurfaceConfiguration {
    pub next_in_chain: Ptr,
    pub device: Ptr,
    pub format: u32,
    pub usage: u64,
    pub width: u32,
    pub height: u32,
    pub view_format_count: Size,
    pub view_formats: Ptr,
    pub alpha_mode: u32,
    pub present_mode: u32,
}
unsafe impl Plain for SurfaceConfiguration {}
impl SurfaceConfiguration {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        device: 0,
        format: 0x0,
        usage: 0x10,
        width: 0,
        height: 0,
        view_format_count: 0,
        view_formats: 0,
        alpha_mode: 0x0,
        present_mode: 0x0,
    };
}

/// `WGPUSurfaceDescriptor`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SurfaceDescriptor {
    pub next_in_chain: Ptr,
    pub label: StringView,
}
unsafe impl Plain for SurfaceDescriptor {}
impl SurfaceDescriptor {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        label: StringView::INIT,
    };
}

/// `WGPUSurfaceSourceAndroidNativeWindow`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SurfaceSourceAndroidNativeWindow {
    pub chain: ChainedStruct,
    pub window: Ptr,
}
unsafe impl Plain for SurfaceSourceAndroidNativeWindow {}
impl SurfaceSourceAndroidNativeWindow {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        chain: ChainedStruct { next: 0, s_type: 8 },
        window: 0,
    };
}

/// `WGPUSurfaceSourceMetalLayer`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SurfaceSourceMetalLayer {
    pub chain: ChainedStruct,
    pub layer: Ptr,
}
unsafe impl Plain for SurfaceSourceMetalLayer {}
impl SurfaceSourceMetalLayer {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        chain: ChainedStruct { next: 0, s_type: 4 },
        layer: 0,
    };
}

/// `WGPUSurfaceSourceWaylandSurface`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SurfaceSourceWaylandSurface {
    pub chain: ChainedStruct,
    pub display: Ptr,
    pub surface: Ptr,
}
unsafe impl Plain for SurfaceSourceWaylandSurface {}
impl SurfaceSourceWaylandSurface {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        chain: ChainedStruct { next: 0, s_type: 7 },
        display: 0,
        surface: 0,
    };
}

/// `WGPUSurfaceSourceWindowsHWND`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SurfaceSourceWindowsHWND {
    pub chain: ChainedStruct,
    pub hinstance: Ptr,
    pub hwnd: Ptr,
}
unsafe impl Plain for SurfaceSourceWindowsHWND {}
impl SurfaceSourceWindowsHWND {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        chain: ChainedStruct { next: 0, s_type: 5 },
        hinstance: 0,
        hwnd: 0,
    };
}

/// `WGPUSurfaceSourceXCBWindow`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SurfaceSourceXCBWindow {
    pub chain: ChainedStruct,
    pub connection: Ptr,
    pub window: u32,
}
unsafe impl Plain for SurfaceSourceXCBWindow {}
impl SurfaceSourceXCBWindow {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        chain: ChainedStruct { next: 0, s_type: 9 },
        connection: 0,
        window: 0,
    };
}

/// `WGPUSurfaceSourceXlibWindow`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SurfaceSourceXlibWindow {
    pub chain: ChainedStruct,
    pub display: Ptr,
    pub window: u64,
}
unsafe impl Plain for SurfaceSourceXlibWindow {}
impl SurfaceSourceXlibWindow {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        chain: ChainedStruct { next: 0, s_type: 6 },
        display: 0,
        window: 0,
    };
}

/// `WGPUSurfaceTexture`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SurfaceTexture {
    pub next_in_chain: Ptr,
    pub texture: Ptr,
    pub status: u32,
}
unsafe impl Plain for SurfaceTexture {}
impl SurfaceTexture {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        texture: 0,
        status: 0,
    };
}

/// `WGPUTexelCopyBufferInfo`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TexelCopyBufferInfo {
    pub layout: TexelCopyBufferLayout,
    pub buffer: Ptr,
}
unsafe impl Plain for TexelCopyBufferInfo {}
impl TexelCopyBufferInfo {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        layout: TexelCopyBufferLayout::INIT,
        buffer: 0,
    };
}

/// `WGPUTexelCopyTextureInfo`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TexelCopyTextureInfo {
    pub texture: Ptr,
    pub mip_level: u32,
    pub origin: Origin3D,
    pub aspect: u32,
}
unsafe impl Plain for TexelCopyTextureInfo {}
impl TexelCopyTextureInfo {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        texture: 0,
        mip_level: 0,
        origin: Origin3D::INIT,
        aspect: 0x0,
    };
}

/// `WGPUTextureBindingLayout`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TextureBindingLayout {
    pub next_in_chain: Ptr,
    pub sample_type: u32,
    pub view_dimension: u32,
    pub multisampled: u32,
}
unsafe impl Plain for TextureBindingLayout {}
impl TextureBindingLayout {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        sample_type: 0x1,
        view_dimension: 0x0,
        multisampled: 0,
    };
}

/// `WGPUTextureBindingViewDimension`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TextureBindingViewDimension {
    pub chain: ChainedStruct,
    pub texture_binding_view_dimension: u32,
}
unsafe impl Plain for TextureBindingViewDimension {}
impl TextureBindingViewDimension {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        chain: ChainedStruct { next: 0, s_type: 16 },
        texture_binding_view_dimension: 0x0,
    };
}

/// `WGPUTextureComponentSwizzleDescriptor`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TextureComponentSwizzleDescriptor {
    pub chain: ChainedStruct,
    pub swizzle: TextureComponentSwizzle,
}
unsafe impl Plain for TextureComponentSwizzleDescriptor {}
impl TextureComponentSwizzleDescriptor {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        chain: ChainedStruct { next: 0, s_type: 12 },
        swizzle: TextureComponentSwizzle::INIT,
    };
}

/// `WGPUTextureDescriptor`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TextureDescriptor {
    pub next_in_chain: Ptr,
    pub label: StringView,
    pub usage: u64,
    pub dimension: u32,
    pub size: Extent3D,
    pub format: u32,
    pub mip_level_count: u32,
    pub sample_count: u32,
    pub view_format_count: Size,
    pub view_formats: Ptr,
}
unsafe impl Plain for TextureDescriptor {}
impl TextureDescriptor {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        label: StringView::INIT,
        usage: 0x0,
        dimension: 0x0,
        size: Extent3D::INIT,
        format: 0x0,
        mip_level_count: 1,
        sample_count: 1,
        view_format_count: 0,
        view_formats: 0,
    };
}

/// `WGPUTextureViewDescriptor`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TextureViewDescriptor {
    pub next_in_chain: Ptr,
    pub label: StringView,
    pub format: u32,
    pub dimension: u32,
    pub base_mip_level: u32,
    pub mip_level_count: u32,
    pub base_array_layer: u32,
    pub array_layer_count: u32,
    pub aspect: u32,
    pub usage: u64,
}
unsafe impl Plain for TextureViewDescriptor {}
impl TextureViewDescriptor {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        label: StringView::INIT,
        format: 0x0,
        dimension: 0x0,
        base_mip_level: 0,
        mip_level_count: u32::MAX,
        base_array_layer: 0,
        array_layer_count: u32::MAX,
        aspect: 0x0,
        usage: 0x0,
    };
}

/// `WGPUVertexAttribute`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct VertexAttribute {
    pub next_in_chain: Ptr,
    pub format: u32,
    pub offset: u64,
    pub shader_location: u32,
}
unsafe impl Plain for VertexAttribute {}
impl VertexAttribute {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        format: 0,
        offset: 0,
        shader_location: 0,
    };
}

/// `WGPUVertexBufferLayout`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct VertexBufferLayout {
    pub next_in_chain: Ptr,
    pub step_mode: u32,
    pub array_stride: u64,
    pub attribute_count: Size,
    pub attributes: Ptr,
}
unsafe impl Plain for VertexBufferLayout {}
impl VertexBufferLayout {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        step_mode: 0x0,
        array_stride: 0,
        attribute_count: 0,
        attributes: 0,
    };
}

/// `WGPUVertexState`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct VertexState {
    pub next_in_chain: Ptr,
    pub module: Ptr,
    pub entry_point: StringView,
    pub constant_count: Size,
    pub constants: Ptr,
    pub buffer_count: Size,
    pub buffers: Ptr,
}
unsafe impl Plain for VertexState {}
impl VertexState {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        next_in_chain: 0,
        module: 0,
        entry_point: StringView::INIT,
        constant_count: 0,
        constants: 0,
        buffer_count: 0,
        buffers: 0,
    };
}
