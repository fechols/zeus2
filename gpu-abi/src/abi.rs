//! Generated from `webgpu.h`: the functions' numbers, the enumerations, the
//! flags, and the structures with no pointer or size in them.

use crate::Plain;

/// The header's functions by number.
pub const CALLS: [&str; 202] = [
    "wgpuCreateInstance",
    "wgpuGetInstanceFeatures",
    "wgpuGetInstanceLimits",
    "wgpuHasInstanceFeature",
    "wgpuGetProcAddress",
    "wgpuAdapterGetFeatures",
    "wgpuAdapterGetInfo",
    "wgpuAdapterGetLimits",
    "wgpuAdapterHasFeature",
    "wgpuAdapterRequestDevice",
    "wgpuAdapterAddRef",
    "wgpuAdapterRelease",
    "wgpuAdapterInfoFreeMembers",
    "wgpuBindGroupSetLabel",
    "wgpuBindGroupAddRef",
    "wgpuBindGroupRelease",
    "wgpuBindGroupLayoutSetLabel",
    "wgpuBindGroupLayoutAddRef",
    "wgpuBindGroupLayoutRelease",
    "wgpuBufferDestroy",
    "wgpuBufferGetConstMappedRange",
    "wgpuBufferGetMappedRange",
    "wgpuBufferGetMapState",
    "wgpuBufferGetSize",
    "wgpuBufferGetUsage",
    "wgpuBufferMapAsync",
    "wgpuBufferReadMappedRange",
    "wgpuBufferSetLabel",
    "wgpuBufferUnmap",
    "wgpuBufferWriteMappedRange",
    "wgpuBufferAddRef",
    "wgpuBufferRelease",
    "wgpuCommandBufferSetLabel",
    "wgpuCommandBufferAddRef",
    "wgpuCommandBufferRelease",
    "wgpuCommandEncoderBeginComputePass",
    "wgpuCommandEncoderBeginRenderPass",
    "wgpuCommandEncoderClearBuffer",
    "wgpuCommandEncoderCopyBufferToBuffer",
    "wgpuCommandEncoderCopyBufferToTexture",
    "wgpuCommandEncoderCopyTextureToBuffer",
    "wgpuCommandEncoderCopyTextureToTexture",
    "wgpuCommandEncoderFinish",
    "wgpuCommandEncoderInsertDebugMarker",
    "wgpuCommandEncoderPopDebugGroup",
    "wgpuCommandEncoderPushDebugGroup",
    "wgpuCommandEncoderResolveQuerySet",
    "wgpuCommandEncoderSetLabel",
    "wgpuCommandEncoderWriteTimestamp",
    "wgpuCommandEncoderAddRef",
    "wgpuCommandEncoderRelease",
    "wgpuComputePassEncoderDispatchWorkgroups",
    "wgpuComputePassEncoderDispatchWorkgroupsIndirect",
    "wgpuComputePassEncoderEnd",
    "wgpuComputePassEncoderInsertDebugMarker",
    "wgpuComputePassEncoderPopDebugGroup",
    "wgpuComputePassEncoderPushDebugGroup",
    "wgpuComputePassEncoderSetBindGroup",
    "wgpuComputePassEncoderSetImmediates",
    "wgpuComputePassEncoderSetLabel",
    "wgpuComputePassEncoderSetPipeline",
    "wgpuComputePassEncoderAddRef",
    "wgpuComputePassEncoderRelease",
    "wgpuComputePipelineGetBindGroupLayout",
    "wgpuComputePipelineSetLabel",
    "wgpuComputePipelineAddRef",
    "wgpuComputePipelineRelease",
    "wgpuDeviceCreateBindGroup",
    "wgpuDeviceCreateBindGroupLayout",
    "wgpuDeviceCreateBuffer",
    "wgpuDeviceCreateCommandEncoder",
    "wgpuDeviceCreateComputePipeline",
    "wgpuDeviceCreateComputePipelineAsync",
    "wgpuDeviceCreatePipelineLayout",
    "wgpuDeviceCreateQuerySet",
    "wgpuDeviceCreateRenderBundleEncoder",
    "wgpuDeviceCreateRenderPipeline",
    "wgpuDeviceCreateRenderPipelineAsync",
    "wgpuDeviceCreateSampler",
    "wgpuDeviceCreateShaderModule",
    "wgpuDeviceCreateTexture",
    "wgpuDeviceDestroy",
    "wgpuDeviceGetAdapterInfo",
    "wgpuDeviceGetFeatures",
    "wgpuDeviceGetLimits",
    "wgpuDeviceGetLostFuture",
    "wgpuDeviceGetQueue",
    "wgpuDeviceHasFeature",
    "wgpuDevicePopErrorScope",
    "wgpuDevicePushErrorScope",
    "wgpuDeviceSetLabel",
    "wgpuDeviceAddRef",
    "wgpuDeviceRelease",
    "wgpuExternalTextureSetLabel",
    "wgpuExternalTextureAddRef",
    "wgpuExternalTextureRelease",
    "wgpuInstanceCreateSurface",
    "wgpuInstanceGetWGSLLanguageFeatures",
    "wgpuInstanceHasWGSLLanguageFeature",
    "wgpuInstanceProcessEvents",
    "wgpuInstanceRequestAdapter",
    "wgpuInstanceWaitAny",
    "wgpuInstanceAddRef",
    "wgpuInstanceRelease",
    "wgpuPipelineLayoutSetLabel",
    "wgpuPipelineLayoutAddRef",
    "wgpuPipelineLayoutRelease",
    "wgpuQuerySetDestroy",
    "wgpuQuerySetGetCount",
    "wgpuQuerySetGetType",
    "wgpuQuerySetSetLabel",
    "wgpuQuerySetAddRef",
    "wgpuQuerySetRelease",
    "wgpuQueueOnSubmittedWorkDone",
    "wgpuQueueSetLabel",
    "wgpuQueueSubmit",
    "wgpuQueueWriteBuffer",
    "wgpuQueueWriteTexture",
    "wgpuQueueAddRef",
    "wgpuQueueRelease",
    "wgpuRenderBundleSetLabel",
    "wgpuRenderBundleAddRef",
    "wgpuRenderBundleRelease",
    "wgpuRenderBundleEncoderDraw",
    "wgpuRenderBundleEncoderDrawIndexed",
    "wgpuRenderBundleEncoderDrawIndexedIndirect",
    "wgpuRenderBundleEncoderDrawIndirect",
    "wgpuRenderBundleEncoderFinish",
    "wgpuRenderBundleEncoderInsertDebugMarker",
    "wgpuRenderBundleEncoderPopDebugGroup",
    "wgpuRenderBundleEncoderPushDebugGroup",
    "wgpuRenderBundleEncoderSetBindGroup",
    "wgpuRenderBundleEncoderSetImmediates",
    "wgpuRenderBundleEncoderSetIndexBuffer",
    "wgpuRenderBundleEncoderSetLabel",
    "wgpuRenderBundleEncoderSetPipeline",
    "wgpuRenderBundleEncoderSetVertexBuffer",
    "wgpuRenderBundleEncoderAddRef",
    "wgpuRenderBundleEncoderRelease",
    "wgpuRenderPassEncoderBeginOcclusionQuery",
    "wgpuRenderPassEncoderDraw",
    "wgpuRenderPassEncoderDrawIndexed",
    "wgpuRenderPassEncoderDrawIndexedIndirect",
    "wgpuRenderPassEncoderDrawIndirect",
    "wgpuRenderPassEncoderEnd",
    "wgpuRenderPassEncoderEndOcclusionQuery",
    "wgpuRenderPassEncoderExecuteBundles",
    "wgpuRenderPassEncoderInsertDebugMarker",
    "wgpuRenderPassEncoderPopDebugGroup",
    "wgpuRenderPassEncoderPushDebugGroup",
    "wgpuRenderPassEncoderSetBindGroup",
    "wgpuRenderPassEncoderSetBlendConstant",
    "wgpuRenderPassEncoderSetImmediates",
    "wgpuRenderPassEncoderSetIndexBuffer",
    "wgpuRenderPassEncoderSetLabel",
    "wgpuRenderPassEncoderSetPipeline",
    "wgpuRenderPassEncoderSetScissorRect",
    "wgpuRenderPassEncoderSetStencilReference",
    "wgpuRenderPassEncoderSetVertexBuffer",
    "wgpuRenderPassEncoderSetViewport",
    "wgpuRenderPassEncoderAddRef",
    "wgpuRenderPassEncoderRelease",
    "wgpuRenderPipelineGetBindGroupLayout",
    "wgpuRenderPipelineSetLabel",
    "wgpuRenderPipelineAddRef",
    "wgpuRenderPipelineRelease",
    "wgpuSamplerSetLabel",
    "wgpuSamplerAddRef",
    "wgpuSamplerRelease",
    "wgpuShaderModuleGetCompilationInfo",
    "wgpuShaderModuleSetLabel",
    "wgpuShaderModuleAddRef",
    "wgpuShaderModuleRelease",
    "wgpuSupportedFeaturesFreeMembers",
    "wgpuSupportedInstanceFeaturesFreeMembers",
    "wgpuSupportedWGSLLanguageFeaturesFreeMembers",
    "wgpuSurfaceConfigure",
    "wgpuSurfaceGetCapabilities",
    "wgpuSurfaceGetCurrentTexture",
    "wgpuSurfacePresent",
    "wgpuSurfaceSetLabel",
    "wgpuSurfaceUnconfigure",
    "wgpuSurfaceAddRef",
    "wgpuSurfaceRelease",
    "wgpuSurfaceCapabilitiesFreeMembers",
    "wgpuTextureCreateView",
    "wgpuTextureDestroy",
    "wgpuTextureGetDepthOrArrayLayers",
    "wgpuTextureGetDimension",
    "wgpuTextureGetFormat",
    "wgpuTextureGetHeight",
    "wgpuTextureGetMipLevelCount",
    "wgpuTextureGetSampleCount",
    "wgpuTextureGetTextureBindingViewDimension",
    "wgpuTextureGetUsage",
    "wgpuTextureGetWidth",
    "wgpuTextureSetLabel",
    "wgpuTextureAddRef",
    "wgpuTextureRelease",
    "wgpuTextureViewSetLabel",
    "wgpuTextureViewAddRef",
    "wgpuTextureViewRelease",
];

/// Each function's number: its place in the header.
pub mod call {
    pub const CREATE_INSTANCE: u32 = 0;
    pub const GET_INSTANCE_FEATURES: u32 = 1;
    pub const GET_INSTANCE_LIMITS: u32 = 2;
    pub const HAS_INSTANCE_FEATURE: u32 = 3;
    pub const GET_PROC_ADDRESS: u32 = 4;
    pub const ADAPTER_GET_FEATURES: u32 = 5;
    pub const ADAPTER_GET_INFO: u32 = 6;
    pub const ADAPTER_GET_LIMITS: u32 = 7;
    pub const ADAPTER_HAS_FEATURE: u32 = 8;
    pub const ADAPTER_REQUEST_DEVICE: u32 = 9;
    pub const ADAPTER_ADD_REF: u32 = 10;
    pub const ADAPTER_RELEASE: u32 = 11;
    pub const ADAPTER_INFO_FREE_MEMBERS: u32 = 12;
    pub const BIND_GROUP_SET_LABEL: u32 = 13;
    pub const BIND_GROUP_ADD_REF: u32 = 14;
    pub const BIND_GROUP_RELEASE: u32 = 15;
    pub const BIND_GROUP_LAYOUT_SET_LABEL: u32 = 16;
    pub const BIND_GROUP_LAYOUT_ADD_REF: u32 = 17;
    pub const BIND_GROUP_LAYOUT_RELEASE: u32 = 18;
    pub const BUFFER_DESTROY: u32 = 19;
    pub const BUFFER_GET_CONST_MAPPED_RANGE: u32 = 20;
    pub const BUFFER_GET_MAPPED_RANGE: u32 = 21;
    pub const BUFFER_GET_MAP_STATE: u32 = 22;
    pub const BUFFER_GET_SIZE: u32 = 23;
    pub const BUFFER_GET_USAGE: u32 = 24;
    pub const BUFFER_MAP_ASYNC: u32 = 25;
    pub const BUFFER_READ_MAPPED_RANGE: u32 = 26;
    pub const BUFFER_SET_LABEL: u32 = 27;
    pub const BUFFER_UNMAP: u32 = 28;
    pub const BUFFER_WRITE_MAPPED_RANGE: u32 = 29;
    pub const BUFFER_ADD_REF: u32 = 30;
    pub const BUFFER_RELEASE: u32 = 31;
    pub const COMMAND_BUFFER_SET_LABEL: u32 = 32;
    pub const COMMAND_BUFFER_ADD_REF: u32 = 33;
    pub const COMMAND_BUFFER_RELEASE: u32 = 34;
    pub const COMMAND_ENCODER_BEGIN_COMPUTE_PASS: u32 = 35;
    pub const COMMAND_ENCODER_BEGIN_RENDER_PASS: u32 = 36;
    pub const COMMAND_ENCODER_CLEAR_BUFFER: u32 = 37;
    pub const COMMAND_ENCODER_COPY_BUFFER_TO_BUFFER: u32 = 38;
    pub const COMMAND_ENCODER_COPY_BUFFER_TO_TEXTURE: u32 = 39;
    pub const COMMAND_ENCODER_COPY_TEXTURE_TO_BUFFER: u32 = 40;
    pub const COMMAND_ENCODER_COPY_TEXTURE_TO_TEXTURE: u32 = 41;
    pub const COMMAND_ENCODER_FINISH: u32 = 42;
    pub const COMMAND_ENCODER_INSERT_DEBUG_MARKER: u32 = 43;
    pub const COMMAND_ENCODER_POP_DEBUG_GROUP: u32 = 44;
    pub const COMMAND_ENCODER_PUSH_DEBUG_GROUP: u32 = 45;
    pub const COMMAND_ENCODER_RESOLVE_QUERY_SET: u32 = 46;
    pub const COMMAND_ENCODER_SET_LABEL: u32 = 47;
    pub const COMMAND_ENCODER_WRITE_TIMESTAMP: u32 = 48;
    pub const COMMAND_ENCODER_ADD_REF: u32 = 49;
    pub const COMMAND_ENCODER_RELEASE: u32 = 50;
    pub const COMPUTE_PASS_ENCODER_DISPATCH_WORKGROUPS: u32 = 51;
    pub const COMPUTE_PASS_ENCODER_DISPATCH_WORKGROUPS_INDIRECT: u32 = 52;
    pub const COMPUTE_PASS_ENCODER_END: u32 = 53;
    pub const COMPUTE_PASS_ENCODER_INSERT_DEBUG_MARKER: u32 = 54;
    pub const COMPUTE_PASS_ENCODER_POP_DEBUG_GROUP: u32 = 55;
    pub const COMPUTE_PASS_ENCODER_PUSH_DEBUG_GROUP: u32 = 56;
    pub const COMPUTE_PASS_ENCODER_SET_BIND_GROUP: u32 = 57;
    pub const COMPUTE_PASS_ENCODER_SET_IMMEDIATES: u32 = 58;
    pub const COMPUTE_PASS_ENCODER_SET_LABEL: u32 = 59;
    pub const COMPUTE_PASS_ENCODER_SET_PIPELINE: u32 = 60;
    pub const COMPUTE_PASS_ENCODER_ADD_REF: u32 = 61;
    pub const COMPUTE_PASS_ENCODER_RELEASE: u32 = 62;
    pub const COMPUTE_PIPELINE_GET_BIND_GROUP_LAYOUT: u32 = 63;
    pub const COMPUTE_PIPELINE_SET_LABEL: u32 = 64;
    pub const COMPUTE_PIPELINE_ADD_REF: u32 = 65;
    pub const COMPUTE_PIPELINE_RELEASE: u32 = 66;
    pub const DEVICE_CREATE_BIND_GROUP: u32 = 67;
    pub const DEVICE_CREATE_BIND_GROUP_LAYOUT: u32 = 68;
    pub const DEVICE_CREATE_BUFFER: u32 = 69;
    pub const DEVICE_CREATE_COMMAND_ENCODER: u32 = 70;
    pub const DEVICE_CREATE_COMPUTE_PIPELINE: u32 = 71;
    pub const DEVICE_CREATE_COMPUTE_PIPELINE_ASYNC: u32 = 72;
    pub const DEVICE_CREATE_PIPELINE_LAYOUT: u32 = 73;
    pub const DEVICE_CREATE_QUERY_SET: u32 = 74;
    pub const DEVICE_CREATE_RENDER_BUNDLE_ENCODER: u32 = 75;
    pub const DEVICE_CREATE_RENDER_PIPELINE: u32 = 76;
    pub const DEVICE_CREATE_RENDER_PIPELINE_ASYNC: u32 = 77;
    pub const DEVICE_CREATE_SAMPLER: u32 = 78;
    pub const DEVICE_CREATE_SHADER_MODULE: u32 = 79;
    pub const DEVICE_CREATE_TEXTURE: u32 = 80;
    pub const DEVICE_DESTROY: u32 = 81;
    pub const DEVICE_GET_ADAPTER_INFO: u32 = 82;
    pub const DEVICE_GET_FEATURES: u32 = 83;
    pub const DEVICE_GET_LIMITS: u32 = 84;
    pub const DEVICE_GET_LOST_FUTURE: u32 = 85;
    pub const DEVICE_GET_QUEUE: u32 = 86;
    pub const DEVICE_HAS_FEATURE: u32 = 87;
    pub const DEVICE_POP_ERROR_SCOPE: u32 = 88;
    pub const DEVICE_PUSH_ERROR_SCOPE: u32 = 89;
    pub const DEVICE_SET_LABEL: u32 = 90;
    pub const DEVICE_ADD_REF: u32 = 91;
    pub const DEVICE_RELEASE: u32 = 92;
    pub const EXTERNAL_TEXTURE_SET_LABEL: u32 = 93;
    pub const EXTERNAL_TEXTURE_ADD_REF: u32 = 94;
    pub const EXTERNAL_TEXTURE_RELEASE: u32 = 95;
    pub const INSTANCE_CREATE_SURFACE: u32 = 96;
    pub const INSTANCE_GET_WGSLLANGUAGE_FEATURES: u32 = 97;
    pub const INSTANCE_HAS_WGSLLANGUAGE_FEATURE: u32 = 98;
    pub const INSTANCE_PROCESS_EVENTS: u32 = 99;
    pub const INSTANCE_REQUEST_ADAPTER: u32 = 100;
    pub const INSTANCE_WAIT_ANY: u32 = 101;
    pub const INSTANCE_ADD_REF: u32 = 102;
    pub const INSTANCE_RELEASE: u32 = 103;
    pub const PIPELINE_LAYOUT_SET_LABEL: u32 = 104;
    pub const PIPELINE_LAYOUT_ADD_REF: u32 = 105;
    pub const PIPELINE_LAYOUT_RELEASE: u32 = 106;
    pub const QUERY_SET_DESTROY: u32 = 107;
    pub const QUERY_SET_GET_COUNT: u32 = 108;
    pub const QUERY_SET_GET_TYPE: u32 = 109;
    pub const QUERY_SET_SET_LABEL: u32 = 110;
    pub const QUERY_SET_ADD_REF: u32 = 111;
    pub const QUERY_SET_RELEASE: u32 = 112;
    pub const QUEUE_ON_SUBMITTED_WORK_DONE: u32 = 113;
    pub const QUEUE_SET_LABEL: u32 = 114;
    pub const QUEUE_SUBMIT: u32 = 115;
    pub const QUEUE_WRITE_BUFFER: u32 = 116;
    pub const QUEUE_WRITE_TEXTURE: u32 = 117;
    pub const QUEUE_ADD_REF: u32 = 118;
    pub const QUEUE_RELEASE: u32 = 119;
    pub const RENDER_BUNDLE_SET_LABEL: u32 = 120;
    pub const RENDER_BUNDLE_ADD_REF: u32 = 121;
    pub const RENDER_BUNDLE_RELEASE: u32 = 122;
    pub const RENDER_BUNDLE_ENCODER_DRAW: u32 = 123;
    pub const RENDER_BUNDLE_ENCODER_DRAW_INDEXED: u32 = 124;
    pub const RENDER_BUNDLE_ENCODER_DRAW_INDEXED_INDIRECT: u32 = 125;
    pub const RENDER_BUNDLE_ENCODER_DRAW_INDIRECT: u32 = 126;
    pub const RENDER_BUNDLE_ENCODER_FINISH: u32 = 127;
    pub const RENDER_BUNDLE_ENCODER_INSERT_DEBUG_MARKER: u32 = 128;
    pub const RENDER_BUNDLE_ENCODER_POP_DEBUG_GROUP: u32 = 129;
    pub const RENDER_BUNDLE_ENCODER_PUSH_DEBUG_GROUP: u32 = 130;
    pub const RENDER_BUNDLE_ENCODER_SET_BIND_GROUP: u32 = 131;
    pub const RENDER_BUNDLE_ENCODER_SET_IMMEDIATES: u32 = 132;
    pub const RENDER_BUNDLE_ENCODER_SET_INDEX_BUFFER: u32 = 133;
    pub const RENDER_BUNDLE_ENCODER_SET_LABEL: u32 = 134;
    pub const RENDER_BUNDLE_ENCODER_SET_PIPELINE: u32 = 135;
    pub const RENDER_BUNDLE_ENCODER_SET_VERTEX_BUFFER: u32 = 136;
    pub const RENDER_BUNDLE_ENCODER_ADD_REF: u32 = 137;
    pub const RENDER_BUNDLE_ENCODER_RELEASE: u32 = 138;
    pub const RENDER_PASS_ENCODER_BEGIN_OCCLUSION_QUERY: u32 = 139;
    pub const RENDER_PASS_ENCODER_DRAW: u32 = 140;
    pub const RENDER_PASS_ENCODER_DRAW_INDEXED: u32 = 141;
    pub const RENDER_PASS_ENCODER_DRAW_INDEXED_INDIRECT: u32 = 142;
    pub const RENDER_PASS_ENCODER_DRAW_INDIRECT: u32 = 143;
    pub const RENDER_PASS_ENCODER_END: u32 = 144;
    pub const RENDER_PASS_ENCODER_END_OCCLUSION_QUERY: u32 = 145;
    pub const RENDER_PASS_ENCODER_EXECUTE_BUNDLES: u32 = 146;
    pub const RENDER_PASS_ENCODER_INSERT_DEBUG_MARKER: u32 = 147;
    pub const RENDER_PASS_ENCODER_POP_DEBUG_GROUP: u32 = 148;
    pub const RENDER_PASS_ENCODER_PUSH_DEBUG_GROUP: u32 = 149;
    pub const RENDER_PASS_ENCODER_SET_BIND_GROUP: u32 = 150;
    pub const RENDER_PASS_ENCODER_SET_BLEND_CONSTANT: u32 = 151;
    pub const RENDER_PASS_ENCODER_SET_IMMEDIATES: u32 = 152;
    pub const RENDER_PASS_ENCODER_SET_INDEX_BUFFER: u32 = 153;
    pub const RENDER_PASS_ENCODER_SET_LABEL: u32 = 154;
    pub const RENDER_PASS_ENCODER_SET_PIPELINE: u32 = 155;
    pub const RENDER_PASS_ENCODER_SET_SCISSOR_RECT: u32 = 156;
    pub const RENDER_PASS_ENCODER_SET_STENCIL_REFERENCE: u32 = 157;
    pub const RENDER_PASS_ENCODER_SET_VERTEX_BUFFER: u32 = 158;
    pub const RENDER_PASS_ENCODER_SET_VIEWPORT: u32 = 159;
    pub const RENDER_PASS_ENCODER_ADD_REF: u32 = 160;
    pub const RENDER_PASS_ENCODER_RELEASE: u32 = 161;
    pub const RENDER_PIPELINE_GET_BIND_GROUP_LAYOUT: u32 = 162;
    pub const RENDER_PIPELINE_SET_LABEL: u32 = 163;
    pub const RENDER_PIPELINE_ADD_REF: u32 = 164;
    pub const RENDER_PIPELINE_RELEASE: u32 = 165;
    pub const SAMPLER_SET_LABEL: u32 = 166;
    pub const SAMPLER_ADD_REF: u32 = 167;
    pub const SAMPLER_RELEASE: u32 = 168;
    pub const SHADER_MODULE_GET_COMPILATION_INFO: u32 = 169;
    pub const SHADER_MODULE_SET_LABEL: u32 = 170;
    pub const SHADER_MODULE_ADD_REF: u32 = 171;
    pub const SHADER_MODULE_RELEASE: u32 = 172;
    pub const SUPPORTED_FEATURES_FREE_MEMBERS: u32 = 173;
    pub const SUPPORTED_INSTANCE_FEATURES_FREE_MEMBERS: u32 = 174;
    pub const SUPPORTED_WGSLLANGUAGE_FEATURES_FREE_MEMBERS: u32 = 175;
    pub const SURFACE_CONFIGURE: u32 = 176;
    pub const SURFACE_GET_CAPABILITIES: u32 = 177;
    pub const SURFACE_GET_CURRENT_TEXTURE: u32 = 178;
    pub const SURFACE_PRESENT: u32 = 179;
    pub const SURFACE_SET_LABEL: u32 = 180;
    pub const SURFACE_UNCONFIGURE: u32 = 181;
    pub const SURFACE_ADD_REF: u32 = 182;
    pub const SURFACE_RELEASE: u32 = 183;
    pub const SURFACE_CAPABILITIES_FREE_MEMBERS: u32 = 184;
    pub const TEXTURE_CREATE_VIEW: u32 = 185;
    pub const TEXTURE_DESTROY: u32 = 186;
    pub const TEXTURE_GET_DEPTH_OR_ARRAY_LAYERS: u32 = 187;
    pub const TEXTURE_GET_DIMENSION: u32 = 188;
    pub const TEXTURE_GET_FORMAT: u32 = 189;
    pub const TEXTURE_GET_HEIGHT: u32 = 190;
    pub const TEXTURE_GET_MIP_LEVEL_COUNT: u32 = 191;
    pub const TEXTURE_GET_SAMPLE_COUNT: u32 = 192;
    pub const TEXTURE_GET_TEXTURE_BINDING_VIEW_DIMENSION: u32 = 193;
    pub const TEXTURE_GET_USAGE: u32 = 194;
    pub const TEXTURE_GET_WIDTH: u32 = 195;
    pub const TEXTURE_SET_LABEL: u32 = 196;
    pub const TEXTURE_ADD_REF: u32 = 197;
    pub const TEXTURE_RELEASE: u32 = 198;
    pub const TEXTURE_VIEW_SET_LABEL: u32 = 199;
    pub const TEXTURE_VIEW_ADD_REF: u32 = 200;
    pub const TEXTURE_VIEW_RELEASE: u32 = 201;
}

/// The header's enumerations.
#[allow(non_upper_case_globals)]
pub mod enums {
    pub mod adapter_type {
        pub const DISCRETE_GPU: u32 = 1;
        pub const INTEGRATED_GPU: u32 = 2;
        pub const CPU: u32 = 3;
        pub const UNKNOWN: u32 = 4;
    }
    pub mod address_mode {
        pub const UNDEFINED: u32 = 0;
        pub const CLAMP_TO_EDGE: u32 = 1;
        pub const REPEAT: u32 = 2;
        pub const MIRROR_REPEAT: u32 = 3;
    }
    pub mod backend_type {
        pub const UNDEFINED: u32 = 0;
        pub const NULL: u32 = 1;
        pub const WEBGPU: u32 = 2;
        pub const D3D11: u32 = 3;
        pub const D3D12: u32 = 4;
        pub const METAL: u32 = 5;
        pub const VULKAN: u32 = 6;
        pub const OPENGL: u32 = 7;
        pub const OPENGLES: u32 = 8;
    }
    pub mod blend_factor {
        pub const UNDEFINED: u32 = 0;
        pub const ZERO: u32 = 1;
        pub const ONE: u32 = 2;
        pub const SRC: u32 = 3;
        pub const ONE_MINUS_SRC: u32 = 4;
        pub const SRC_ALPHA: u32 = 5;
        pub const ONE_MINUS_SRC_ALPHA: u32 = 6;
        pub const DST: u32 = 7;
        pub const ONE_MINUS_DST: u32 = 8;
        pub const DST_ALPHA: u32 = 9;
        pub const ONE_MINUS_DST_ALPHA: u32 = 10;
        pub const SRC_ALPHA_SATURATED: u32 = 11;
        pub const CONSTANT: u32 = 12;
        pub const ONE_MINUS_CONSTANT: u32 = 13;
        pub const SRC1: u32 = 14;
        pub const ONE_MINUS_SRC1: u32 = 15;
        pub const SRC1_ALPHA: u32 = 16;
        pub const ONE_MINUS_SRC1_ALPHA: u32 = 17;
    }
    pub mod blend_operation {
        pub const UNDEFINED: u32 = 0;
        pub const ADD: u32 = 1;
        pub const SUBTRACT: u32 = 2;
        pub const REVERSE_SUBTRACT: u32 = 3;
        pub const MIN: u32 = 4;
        pub const MAX: u32 = 5;
    }
    pub mod buffer_binding_type {
        pub const BINDING_NOT_USED: u32 = 0;
        pub const UNDEFINED: u32 = 1;
        pub const UNIFORM: u32 = 2;
        pub const STORAGE: u32 = 3;
        pub const READ_ONLY_STORAGE: u32 = 4;
    }
    pub mod buffer_map_state {
        pub const UNMAPPED: u32 = 1;
        pub const PENDING: u32 = 2;
        pub const MAPPED: u32 = 3;
    }
    pub mod callback_mode {
        pub const WAIT_ANY_ONLY: u32 = 1;
        pub const ALLOW_PROCESS_EVENTS: u32 = 2;
        pub const ALLOW_SPONTANEOUS: u32 = 3;
    }
    pub mod compare_function {
        pub const UNDEFINED: u32 = 0;
        pub const NEVER: u32 = 1;
        pub const LESS: u32 = 2;
        pub const EQUAL: u32 = 3;
        pub const LESS_EQUAL: u32 = 4;
        pub const GREATER: u32 = 5;
        pub const NOT_EQUAL: u32 = 6;
        pub const GREATER_EQUAL: u32 = 7;
        pub const ALWAYS: u32 = 8;
    }
    pub mod compilation_info_request_status {
        pub const SUCCESS: u32 = 1;
        pub const CALLBACK_CANCELLED: u32 = 2;
    }
    pub mod compilation_message_type {
        pub const ERROR: u32 = 1;
        pub const WARNING: u32 = 2;
        pub const INFO: u32 = 3;
    }
    pub mod component_swizzle {
        pub const UNDEFINED: u32 = 0;
        pub const ZERO: u32 = 1;
        pub const ONE: u32 = 2;
        pub const R: u32 = 3;
        pub const G: u32 = 4;
        pub const B: u32 = 5;
        pub const A: u32 = 6;
    }
    pub mod composite_alpha_mode {
        pub const AUTO: u32 = 0;
        pub const OPAQUE: u32 = 1;
        pub const PREMULTIPLIED: u32 = 2;
        pub const UNPREMULTIPLIED: u32 = 3;
        pub const INHERIT: u32 = 4;
    }
    pub mod create_pipeline_async_status {
        pub const SUCCESS: u32 = 1;
        pub const CALLBACK_CANCELLED: u32 = 2;
        pub const VALIDATION_ERROR: u32 = 3;
        pub const INTERNAL_ERROR: u32 = 4;
    }
    pub mod cull_mode {
        pub const UNDEFINED: u32 = 0;
        pub const NONE: u32 = 1;
        pub const FRONT: u32 = 2;
        pub const BACK: u32 = 3;
    }
    pub mod device_lost_reason {
        pub const UNKNOWN: u32 = 1;
        pub const DESTROYED: u32 = 2;
        pub const CALLBACK_CANCELLED: u32 = 3;
        pub const FAILED_CREATION: u32 = 4;
    }
    pub mod error_filter {
        pub const VALIDATION: u32 = 1;
        pub const OUT_OF_MEMORY: u32 = 2;
        pub const INTERNAL: u32 = 3;
    }
    pub mod error_type {
        pub const NO_ERROR: u32 = 1;
        pub const VALIDATION: u32 = 2;
        pub const OUT_OF_MEMORY: u32 = 3;
        pub const INTERNAL: u32 = 4;
        pub const UNKNOWN: u32 = 5;
    }
    pub mod feature_level {
        pub const UNDEFINED: u32 = 0;
        pub const COMPATIBILITY: u32 = 1;
        pub const CORE: u32 = 2;
    }
    pub mod feature_name {
        pub const CORE_FEATURES_AND_LIMITS: u32 = 1;
        pub const DEPTH_CLIP_CONTROL: u32 = 2;
        pub const DEPTH32_FLOAT_STENCIL8: u32 = 3;
        pub const TEXTURE_COMPRESSION_BC: u32 = 4;
        pub const TEXTURE_COMPRESSION_BC_SLICED_3D: u32 = 5;
        pub const TEXTURE_COMPRESSION_ETC2: u32 = 6;
        pub const TEXTURE_COMPRESSION_ASTC: u32 = 7;
        pub const TEXTURE_COMPRESSION_ASTC_SLICED_3D: u32 = 8;
        pub const TIMESTAMP_QUERY: u32 = 9;
        pub const INDIRECT_FIRST_INSTANCE: u32 = 10;
        pub const SHADER_F16: u32 = 11;
        pub const RG11B10_UFLOAT_RENDERABLE: u32 = 12;
        pub const BGRA8_UNORM_STORAGE: u32 = 13;
        pub const FLOAT32_FILTERABLE: u32 = 14;
        pub const FLOAT32_BLENDABLE: u32 = 15;
        pub const CLIP_DISTANCES: u32 = 16;
        pub const DUAL_SOURCE_BLENDING: u32 = 17;
        pub const SUBGROUPS: u32 = 18;
        pub const TEXTURE_FORMATS_TIER_1: u32 = 19;
        pub const TEXTURE_FORMATS_TIER_2: u32 = 20;
        pub const PRIMITIVE_INDEX: u32 = 21;
        pub const TEXTURE_COMPONENT_SWIZZLE: u32 = 22;
        pub const SUBGROUP_SIZE_CONTROL: u32 = 23;
        pub const TEXTURE_COMPRESSION_UNALIGNED: u32 = 24;
        pub const ATOMIC_VEC2U_MIN_MAX: u32 = 25;
    }
    pub mod filter_mode {
        pub const UNDEFINED: u32 = 0;
        pub const NEAREST: u32 = 1;
        pub const LINEAR: u32 = 2;
    }
    pub mod front_face {
        pub const UNDEFINED: u32 = 0;
        pub const CCW: u32 = 1;
        pub const CW: u32 = 2;
    }
    pub mod index_format {
        pub const UNDEFINED: u32 = 0;
        pub const UINT16: u32 = 1;
        pub const UINT32: u32 = 2;
    }
    pub mod instance_feature_name {
        pub const TIMED_WAIT_ANY: u32 = 1;
        pub const SHADER_SOURCE_SPIRV: u32 = 2;
        pub const MULTIPLE_DEVICES_PER_ADAPTER: u32 = 3;
    }
    pub mod load_op {
        pub const UNDEFINED: u32 = 0;
        pub const LOAD: u32 = 1;
        pub const CLEAR: u32 = 2;
    }
    pub mod map_async_status {
        pub const SUCCESS: u32 = 1;
        pub const CALLBACK_CANCELLED: u32 = 2;
        pub const ERROR: u32 = 3;
        pub const ABORTED: u32 = 4;
    }
    pub mod mipmap_filter_mode {
        pub const UNDEFINED: u32 = 0;
        pub const NEAREST: u32 = 1;
        pub const LINEAR: u32 = 2;
    }
    pub mod optional_bool {
        pub const FALSE: u32 = 0;
        pub const TRUE: u32 = 1;
        pub const UNDEFINED: u32 = 2;
    }
    pub mod pop_error_scope_status {
        pub const SUCCESS: u32 = 1;
        pub const CALLBACK_CANCELLED: u32 = 2;
        pub const ERROR: u32 = 3;
    }
    pub mod power_preference {
        pub const UNDEFINED: u32 = 0;
        pub const LOW_POWER: u32 = 1;
        pub const HIGH_PERFORMANCE: u32 = 2;
    }
    pub mod predefined_color_space {
        pub const SRGB: u32 = 1;
        pub const DISPLAY_P3: u32 = 2;
    }
    pub mod present_mode {
        pub const UNDEFINED: u32 = 0;
        pub const FIFO: u32 = 1;
        pub const FIFO_RELAXED: u32 = 2;
        pub const IMMEDIATE: u32 = 3;
        pub const MAILBOX: u32 = 4;
    }
    pub mod primitive_topology {
        pub const UNDEFINED: u32 = 0;
        pub const POINT_LIST: u32 = 1;
        pub const LINE_LIST: u32 = 2;
        pub const LINE_STRIP: u32 = 3;
        pub const TRIANGLE_LIST: u32 = 4;
        pub const TRIANGLE_STRIP: u32 = 5;
    }
    pub mod query_type {
        pub const OCCLUSION: u32 = 1;
        pub const TIMESTAMP: u32 = 2;
    }
    pub mod queue_work_done_status {
        pub const SUCCESS: u32 = 1;
        pub const CALLBACK_CANCELLED: u32 = 2;
        pub const ERROR: u32 = 3;
    }
    pub mod request_adapter_status {
        pub const SUCCESS: u32 = 1;
        pub const CALLBACK_CANCELLED: u32 = 2;
        pub const UNAVAILABLE: u32 = 3;
        pub const ERROR: u32 = 4;
    }
    pub mod request_device_status {
        pub const SUCCESS: u32 = 1;
        pub const CALLBACK_CANCELLED: u32 = 2;
        pub const ERROR: u32 = 3;
    }
    pub mod s_type {
        pub const SHADER_SOURCE_SPIRV: u32 = 1;
        pub const SHADER_SOURCE_WGSL: u32 = 2;
        pub const RENDER_PASS_MAX_DRAW_COUNT: u32 = 3;
        pub const SURFACE_SOURCE_METAL_LAYER: u32 = 4;
        pub const SURFACE_SOURCE_WINDOWS_HWND: u32 = 5;
        pub const SURFACE_SOURCE_XLIB_WINDOW: u32 = 6;
        pub const SURFACE_SOURCE_WAYLAND_SURFACE: u32 = 7;
        pub const SURFACE_SOURCE_ANDROID_NATIVE_WINDOW: u32 = 8;
        pub const SURFACE_SOURCE_XCB_WINDOW: u32 = 9;
        pub const SURFACE_COLOR_MANAGEMENT: u32 = 10;
        pub const REQUEST_ADAPTER_WEBXR_OPTIONS: u32 = 11;
        pub const TEXTURE_COMPONENT_SWIZZLE_DESCRIPTOR: u32 = 12;
        pub const EXTERNAL_TEXTURE_BINDING_LAYOUT: u32 = 13;
        pub const EXTERNAL_TEXTURE_BINDING_ENTRY: u32 = 14;
        pub const COMPATIBILITY_MODE_LIMITS: u32 = 15;
        pub const TEXTURE_BINDING_VIEW_DIMENSION: u32 = 16;
    }
    pub mod sampler_binding_type {
        pub const BINDING_NOT_USED: u32 = 0;
        pub const UNDEFINED: u32 = 1;
        pub const FILTERING: u32 = 2;
        pub const NON_FILTERING: u32 = 3;
        pub const COMPARISON: u32 = 4;
    }
    pub mod status {
        pub const SUCCESS: u32 = 1;
        pub const ERROR: u32 = 2;
    }
    pub mod stencil_operation {
        pub const UNDEFINED: u32 = 0;
        pub const KEEP: u32 = 1;
        pub const ZERO: u32 = 2;
        pub const REPLACE: u32 = 3;
        pub const INVERT: u32 = 4;
        pub const INCREMENT_CLAMP: u32 = 5;
        pub const DECREMENT_CLAMP: u32 = 6;
        pub const INCREMENT_WRAP: u32 = 7;
        pub const DECREMENT_WRAP: u32 = 8;
    }
    pub mod storage_texture_access {
        pub const BINDING_NOT_USED: u32 = 0;
        pub const UNDEFINED: u32 = 1;
        pub const WRITE_ONLY: u32 = 2;
        pub const READ_ONLY: u32 = 3;
        pub const READ_WRITE: u32 = 4;
    }
    pub mod store_op {
        pub const UNDEFINED: u32 = 0;
        pub const STORE: u32 = 1;
        pub const DISCARD: u32 = 2;
    }
    pub mod surface_get_current_texture_status {
        pub const SUCCESS_OPTIMAL: u32 = 1;
        pub const SUCCESS_SUBOPTIMAL: u32 = 2;
        pub const TIMEOUT: u32 = 3;
        pub const OUTDATED: u32 = 4;
        pub const LOST: u32 = 5;
        pub const ERROR: u32 = 6;
    }
    pub mod texture_aspect {
        pub const UNDEFINED: u32 = 0;
        pub const ALL: u32 = 1;
        pub const STENCIL_ONLY: u32 = 2;
        pub const DEPTH_ONLY: u32 = 3;
    }
    pub mod texture_dimension {
        pub const UNDEFINED: u32 = 0;
        pub const _1D: u32 = 1;
        pub const _2D: u32 = 2;
        pub const _3D: u32 = 3;
    }
    pub mod texture_format {
        pub const UNDEFINED: u32 = 0;
        pub const R8_UNORM: u32 = 1;
        pub const R8_SNORM: u32 = 2;
        pub const R8_UINT: u32 = 3;
        pub const R8_SINT: u32 = 4;
        pub const R16_UNORM: u32 = 5;
        pub const R16_SNORM: u32 = 6;
        pub const R16_UINT: u32 = 7;
        pub const R16_SINT: u32 = 8;
        pub const R16_FLOAT: u32 = 9;
        pub const RG8_UNORM: u32 = 10;
        pub const RG8_SNORM: u32 = 11;
        pub const RG8_UINT: u32 = 12;
        pub const RG8_SINT: u32 = 13;
        pub const R32_FLOAT: u32 = 14;
        pub const R32_UINT: u32 = 15;
        pub const R32_SINT: u32 = 16;
        pub const RG16_UNORM: u32 = 17;
        pub const RG16_SNORM: u32 = 18;
        pub const RG16_UINT: u32 = 19;
        pub const RG16_SINT: u32 = 20;
        pub const RG16_FLOAT: u32 = 21;
        pub const RGBA8_UNORM: u32 = 22;
        pub const RGBA8_UNORM_SRGB: u32 = 23;
        pub const RGBA8_SNORM: u32 = 24;
        pub const RGBA8_UINT: u32 = 25;
        pub const RGBA8_SINT: u32 = 26;
        pub const BGRA8_UNORM: u32 = 27;
        pub const BGRA8_UNORM_SRGB: u32 = 28;
        pub const RGB10_A2_UINT: u32 = 29;
        pub const RGB10_A2_UNORM: u32 = 30;
        pub const RG11_B10_UFLOAT: u32 = 31;
        pub const RGB9_E5_UFLOAT: u32 = 32;
        pub const RG32_FLOAT: u32 = 33;
        pub const RG32_UINT: u32 = 34;
        pub const RG32_SINT: u32 = 35;
        pub const RGBA16_UNORM: u32 = 36;
        pub const RGBA16_SNORM: u32 = 37;
        pub const RGBA16_UINT: u32 = 38;
        pub const RGBA16_SINT: u32 = 39;
        pub const RGBA16_FLOAT: u32 = 40;
        pub const RGBA32_FLOAT: u32 = 41;
        pub const RGBA32_UINT: u32 = 42;
        pub const RGBA32_SINT: u32 = 43;
        pub const STENCIL8: u32 = 44;
        pub const DEPTH16_UNORM: u32 = 45;
        pub const DEPTH24_PLUS: u32 = 46;
        pub const DEPTH24_PLUS_STENCIL8: u32 = 47;
        pub const DEPTH32_FLOAT: u32 = 48;
        pub const DEPTH32_FLOAT_STENCIL8: u32 = 49;
        pub const BC1_RGBA_UNORM: u32 = 50;
        pub const BC1_RGBA_UNORM_SRGB: u32 = 51;
        pub const BC2_RGBA_UNORM: u32 = 52;
        pub const BC2_RGBA_UNORM_SRGB: u32 = 53;
        pub const BC3_RGBA_UNORM: u32 = 54;
        pub const BC3_RGBA_UNORM_SRGB: u32 = 55;
        pub const BC4_R_UNORM: u32 = 56;
        pub const BC4_R_SNORM: u32 = 57;
        pub const BC5_RG_UNORM: u32 = 58;
        pub const BC5_RG_SNORM: u32 = 59;
        pub const BC6H_RGB_UFLOAT: u32 = 60;
        pub const BC6H_RGB_FLOAT: u32 = 61;
        pub const BC7_RGBA_UNORM: u32 = 62;
        pub const BC7_RGBA_UNORM_SRGB: u32 = 63;
        pub const ETC2_RGB8_UNORM: u32 = 64;
        pub const ETC2_RGB8_UNORM_SRGB: u32 = 65;
        pub const ETC2_RGB8A1_UNORM: u32 = 66;
        pub const ETC2_RGB8A1_UNORM_SRGB: u32 = 67;
        pub const ETC2_RGBA8_UNORM: u32 = 68;
        pub const ETC2_RGBA8_UNORM_SRGB: u32 = 69;
        pub const EAC_R11_UNORM: u32 = 70;
        pub const EAC_R11_SNORM: u32 = 71;
        pub const EAC_RG11_UNORM: u32 = 72;
        pub const EAC_RG11_SNORM: u32 = 73;
        pub const ASTC_4X4_UNORM: u32 = 74;
        pub const ASTC_4X4_UNORM_SRGB: u32 = 75;
        pub const ASTC_5X4_UNORM: u32 = 76;
        pub const ASTC_5X4_UNORM_SRGB: u32 = 77;
        pub const ASTC_5X5_UNORM: u32 = 78;
        pub const ASTC_5X5_UNORM_SRGB: u32 = 79;
        pub const ASTC_6X5_UNORM: u32 = 80;
        pub const ASTC_6X5_UNORM_SRGB: u32 = 81;
        pub const ASTC_6X6_UNORM: u32 = 82;
        pub const ASTC_6X6_UNORM_SRGB: u32 = 83;
        pub const ASTC_8X5_UNORM: u32 = 84;
        pub const ASTC_8X5_UNORM_SRGB: u32 = 85;
        pub const ASTC_8X6_UNORM: u32 = 86;
        pub const ASTC_8X6_UNORM_SRGB: u32 = 87;
        pub const ASTC_8X8_UNORM: u32 = 88;
        pub const ASTC_8X8_UNORM_SRGB: u32 = 89;
        pub const ASTC_10X5_UNORM: u32 = 90;
        pub const ASTC_10X5_UNORM_SRGB: u32 = 91;
        pub const ASTC_10X6_UNORM: u32 = 92;
        pub const ASTC_10X6_UNORM_SRGB: u32 = 93;
        pub const ASTC_10X8_UNORM: u32 = 94;
        pub const ASTC_10X8_UNORM_SRGB: u32 = 95;
        pub const ASTC_10X10_UNORM: u32 = 96;
        pub const ASTC_10X10_UNORM_SRGB: u32 = 97;
        pub const ASTC_12X10_UNORM: u32 = 98;
        pub const ASTC_12X10_UNORM_SRGB: u32 = 99;
        pub const ASTC_12X12_UNORM: u32 = 100;
        pub const ASTC_12X12_UNORM_SRGB: u32 = 101;
    }
    pub mod texture_sample_type {
        pub const BINDING_NOT_USED: u32 = 0;
        pub const UNDEFINED: u32 = 1;
        pub const FLOAT: u32 = 2;
        pub const UNFILTERABLE_FLOAT: u32 = 3;
        pub const DEPTH: u32 = 4;
        pub const SINT: u32 = 5;
        pub const UINT: u32 = 6;
    }
    pub mod texture_view_dimension {
        pub const UNDEFINED: u32 = 0;
        pub const _1D: u32 = 1;
        pub const _2D: u32 = 2;
        pub const _2D_ARRAY: u32 = 3;
        pub const CUBE: u32 = 4;
        pub const CUBE_ARRAY: u32 = 5;
        pub const _3D: u32 = 6;
    }
    pub mod tone_mapping_mode {
        pub const STANDARD: u32 = 1;
        pub const EXTENDED: u32 = 2;
    }
    pub mod vertex_format {
        pub const UINT8: u32 = 1;
        pub const UINT8X2: u32 = 2;
        pub const UINT8X4: u32 = 3;
        pub const SINT8: u32 = 4;
        pub const SINT8X2: u32 = 5;
        pub const SINT8X4: u32 = 6;
        pub const UNORM8: u32 = 7;
        pub const UNORM8X2: u32 = 8;
        pub const UNORM8X4: u32 = 9;
        pub const SNORM8: u32 = 10;
        pub const SNORM8X2: u32 = 11;
        pub const SNORM8X4: u32 = 12;
        pub const UINT16: u32 = 13;
        pub const UINT16X2: u32 = 14;
        pub const UINT16X4: u32 = 15;
        pub const SINT16: u32 = 16;
        pub const SINT16X2: u32 = 17;
        pub const SINT16X4: u32 = 18;
        pub const UNORM16: u32 = 19;
        pub const UNORM16X2: u32 = 20;
        pub const UNORM16X4: u32 = 21;
        pub const SNORM16: u32 = 22;
        pub const SNORM16X2: u32 = 23;
        pub const SNORM16X4: u32 = 24;
        pub const FLOAT16: u32 = 25;
        pub const FLOAT16X2: u32 = 26;
        pub const FLOAT16X4: u32 = 27;
        pub const FLOAT32: u32 = 28;
        pub const FLOAT32X2: u32 = 29;
        pub const FLOAT32X3: u32 = 30;
        pub const FLOAT32X4: u32 = 31;
        pub const UINT32: u32 = 32;
        pub const UINT32X2: u32 = 33;
        pub const UINT32X3: u32 = 34;
        pub const UINT32X4: u32 = 35;
        pub const SINT32: u32 = 36;
        pub const SINT32X2: u32 = 37;
        pub const SINT32X3: u32 = 38;
        pub const SINT32X4: u32 = 39;
        pub const UNORM10__10__10__2: u32 = 40;
        pub const UNORM8X4_B_G_R_A: u32 = 41;
        pub const SNORM10__10__10__2: u32 = 42;
    }
    pub mod vertex_step_mode {
        pub const UNDEFINED: u32 = 0;
        pub const VERTEX: u32 = 1;
        pub const INSTANCE: u32 = 2;
    }
    pub mod wait_status {
        pub const SUCCESS: u32 = 1;
        pub const TIMED_OUT: u32 = 2;
        pub const ERROR: u32 = 3;
    }
    pub mod wgsl_language_feature_name {
        pub const READONLY_AND_READWRITE_STORAGE_TEXTURES: u32 = 1;
        pub const PACKED4X8_INTEGER_DOT_PRODUCT: u32 = 2;
        pub const UNRESTRICTED_POINTER_PARAMETERS: u32 = 3;
        pub const POINTER_COMPOSITE_ACCESS: u32 = 4;
        pub const UNIFORM_BUFFER_STANDARD_LAYOUT: u32 = 5;
        pub const SUBGROUP_ID: u32 = 6;
        pub const TEXTURE_AND_SAMPLER_LET: u32 = 7;
        pub const SUBGROUP_UNIFORMITY: u32 = 8;
        pub const TEXTURE_FORMATS_TIER1: u32 = 9;
        pub const LINEAR_INDEXING: u32 = 10;
        pub const IMMEDIATE_ADDRESS_SPACE: u32 = 11;
        pub const BUFFER_VIEW: u32 = 12;
        pub const SWIZZLE_ASSIGNMENT: u32 = 13;
        pub const FRAGMENT_DEPTH: u32 = 14;
    }
}

/// The header's flags.
pub mod flags {
    pub mod buffer_usage {
        pub const NONE: u64 = 0x0;
        pub const MAP_READ: u64 = 0x1;
        pub const MAP_WRITE: u64 = 0x2;
        pub const COPY_SRC: u64 = 0x4;
        pub const COPY_DST: u64 = 0x8;
        pub const INDEX: u64 = 0x10;
        pub const VERTEX: u64 = 0x20;
        pub const UNIFORM: u64 = 0x40;
        pub const STORAGE: u64 = 0x80;
        pub const INDIRECT: u64 = 0x100;
        pub const QUERY_RESOLVE: u64 = 0x200;
    }
    pub mod color_write_mask {
        pub const NONE: u64 = 0x0;
        pub const RED: u64 = 0x1;
        pub const GREEN: u64 = 0x2;
        pub const BLUE: u64 = 0x4;
        pub const ALPHA: u64 = 0x8;
        pub const ALL: u64 = 0xf;
    }
    pub mod map_mode {
        pub const NONE: u64 = 0x0;
        pub const READ: u64 = 0x1;
        pub const WRITE: u64 = 0x2;
    }
    pub mod shader_stage {
        pub const NONE: u64 = 0x0;
        pub const VERTEX: u64 = 0x1;
        pub const FRAGMENT: u64 = 0x2;
        pub const COMPUTE: u64 = 0x4;
    }
    pub mod texture_usage {
        pub const NONE: u64 = 0x0;
        pub const COPY_SRC: u64 = 0x1;
        pub const COPY_DST: u64 = 0x2;
        pub const TEXTURE_BINDING: u64 = 0x4;
        pub const STORAGE_BINDING: u64 = 0x8;
        pub const RENDER_ATTACHMENT: u64 = 0x10;
        pub const TRANSIENT_ATTACHMENT: u64 = 0x20;
    }
}

/// `WGPUBlendComponent`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct BlendComponent {
    pub operation: u32,
    pub src_factor: u32,
    pub dst_factor: u32,
}
unsafe impl Plain for BlendComponent {}
impl BlendComponent {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        operation: 0x0,
        src_factor: 0x0,
        dst_factor: 0x0,
    };
}

/// `WGPUBlendState`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct BlendState {
    pub color: BlendComponent,
    pub alpha: BlendComponent,
}
unsafe impl Plain for BlendState {}
impl BlendState {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        color: BlendComponent::INIT,
        alpha: BlendComponent::INIT,
    };
}

/// `WGPUColor`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Color {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}
unsafe impl Plain for Color {}
impl Color {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };
}

/// `WGPUExtent3D`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Extent3D {
    pub width: u32,
    pub height: u32,
    pub depth_or_array_layers: u32,
}
unsafe impl Plain for Extent3D {}
impl Extent3D {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        width: 0,
        height: 1,
        depth_or_array_layers: 1,
    };
}

/// `WGPUFuture`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Future {
    pub id: u64,
}
unsafe impl Plain for Future {}
impl Future {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        id: 0,
    };
}

/// `WGPUFutureWaitInfo`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FutureWaitInfo {
    pub future: Future,
    pub completed: u32,
}
unsafe impl Plain for FutureWaitInfo {}
impl FutureWaitInfo {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        future: Future::INIT,
        completed: 0,
    };
}

/// `WGPUOrigin3D`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct Origin3D {
    pub x: u32,
    pub y: u32,
    pub z: u32,
}
unsafe impl Plain for Origin3D {}
impl Origin3D {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        x: 0,
        y: 0,
        z: 0,
    };
}

/// `WGPUStencilFaceState`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct StencilFaceState {
    pub compare: u32,
    pub fail_op: u32,
    pub depth_fail_op: u32,
    pub pass_op: u32,
}
unsafe impl Plain for StencilFaceState {}
impl StencilFaceState {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        compare: 0x0,
        fail_op: 0x0,
        depth_fail_op: 0x0,
        pass_op: 0x0,
    };
}

/// `WGPUTexelCopyBufferLayout`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TexelCopyBufferLayout {
    pub offset: u64,
    pub bytes_per_row: u32,
    pub rows_per_image: u32,
}
unsafe impl Plain for TexelCopyBufferLayout {}
impl TexelCopyBufferLayout {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        offset: 0,
        bytes_per_row: u32::MAX,
        rows_per_image: u32::MAX,
    };
}

/// `WGPUTextureComponentSwizzle`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct TextureComponentSwizzle {
    pub r: u32,
    pub g: u32,
    pub b: u32,
    pub a: u32,
}
unsafe impl Plain for TextureComponentSwizzle {}
impl TextureComponentSwizzle {
    /// `WGPU_..._INIT`: the header's initialiser.
    pub const INIT: Self = Self {
        r: 0x0,
        g: 0x0,
        b: 0x0,
        a: 0x0,
    };
}

