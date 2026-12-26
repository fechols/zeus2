/* Generated from webgpu.h: do not edit.
   Every function of webgpu.h that only hands its arguments to the console's
   GPU device. The others are in webgpu.c. */
#include <webgpu/webgpu.h>
#include "webgpu_calls.h"


WGPUInstance wgpuCreateInstance(WGPUInstanceDescriptor const * descriptor) {
    uint64_t a[] = { (uint64_t)(uintptr_t)descriptor };
    return (WGPUInstance)(uintptr_t)__wgpu_call(WGPU_CALL_CREATE_INSTANCE, a, 1);
}

void wgpuGetInstanceFeatures(WGPUSupportedInstanceFeatures * features) {
    uint64_t a[] = { (uint64_t)(uintptr_t)features };
    __wgpu_call(WGPU_CALL_GET_INSTANCE_FEATURES, a, 1);
}

WGPUStatus wgpuGetInstanceLimits(WGPUInstanceLimits * limits) {
    uint64_t a[] = { (uint64_t)(uintptr_t)limits };
    return (WGPUStatus)__wgpu_call(WGPU_CALL_GET_INSTANCE_LIMITS, a, 1);
}

WGPUBool wgpuHasInstanceFeature(WGPUInstanceFeatureName feature) {
    uint64_t a[] = { (uint64_t)feature };
    return (WGPUBool)__wgpu_call(WGPU_CALL_HAS_INSTANCE_FEATURE, a, 1);
}

WGPUProc wgpuGetProcAddress(WGPUStringView procName) {
    uint64_t a[] = { (uint64_t)(uintptr_t)&procName };
    return (WGPUProc)(uintptr_t)__wgpu_call(WGPU_CALL_GET_PROC_ADDRESS, a, 1);
}

WGPUStatus wgpuAdapterGetInfo(WGPUAdapter adapter, WGPUAdapterInfo * info) {
    uint64_t a[] = { (uint64_t)(uintptr_t)adapter, (uint64_t)(uintptr_t)info };
    return (WGPUStatus)__wgpu_call(WGPU_CALL_ADAPTER_GET_INFO, a, 2);
}

WGPUStatus wgpuAdapterGetLimits(WGPUAdapter adapter, WGPULimits * limits) {
    uint64_t a[] = { (uint64_t)(uintptr_t)adapter, (uint64_t)(uintptr_t)limits };
    return (WGPUStatus)__wgpu_call(WGPU_CALL_ADAPTER_GET_LIMITS, a, 2);
}

WGPUBool wgpuAdapterHasFeature(WGPUAdapter adapter, WGPUFeatureName feature) {
    uint64_t a[] = { (uint64_t)(uintptr_t)adapter, (uint64_t)feature };
    return (WGPUBool)__wgpu_call(WGPU_CALL_ADAPTER_HAS_FEATURE, a, 2);
}

void wgpuAdapterAddRef(WGPUAdapter adapter) {
    uint64_t a[] = { (uint64_t)(uintptr_t)adapter };
    __wgpu_call(WGPU_CALL_ADAPTER_ADD_REF, a, 1);
}

void wgpuAdapterRelease(WGPUAdapter adapter) {
    uint64_t a[] = { (uint64_t)(uintptr_t)adapter };
    __wgpu_call(WGPU_CALL_ADAPTER_RELEASE, a, 1);
}

void wgpuAdapterInfoFreeMembers(WGPUAdapterInfo adapterInfo) {
    uint64_t a[] = { (uint64_t)(uintptr_t)&adapterInfo };
    __wgpu_call(WGPU_CALL_ADAPTER_INFO_FREE_MEMBERS, a, 1);
}

void wgpuBindGroupSetLabel(WGPUBindGroup bindGroup, WGPUStringView label) {
    uint64_t a[] = { (uint64_t)(uintptr_t)bindGroup, (uint64_t)(uintptr_t)&label };
    __wgpu_call(WGPU_CALL_BIND_GROUP_SET_LABEL, a, 2);
}

void wgpuBindGroupAddRef(WGPUBindGroup bindGroup) {
    uint64_t a[] = { (uint64_t)(uintptr_t)bindGroup };
    __wgpu_call(WGPU_CALL_BIND_GROUP_ADD_REF, a, 1);
}

void wgpuBindGroupRelease(WGPUBindGroup bindGroup) {
    uint64_t a[] = { (uint64_t)(uintptr_t)bindGroup };
    __wgpu_call(WGPU_CALL_BIND_GROUP_RELEASE, a, 1);
}

void wgpuBindGroupLayoutSetLabel(WGPUBindGroupLayout bindGroupLayout, WGPUStringView label) {
    uint64_t a[] = { (uint64_t)(uintptr_t)bindGroupLayout, (uint64_t)(uintptr_t)&label };
    __wgpu_call(WGPU_CALL_BIND_GROUP_LAYOUT_SET_LABEL, a, 2);
}

void wgpuBindGroupLayoutAddRef(WGPUBindGroupLayout bindGroupLayout) {
    uint64_t a[] = { (uint64_t)(uintptr_t)bindGroupLayout };
    __wgpu_call(WGPU_CALL_BIND_GROUP_LAYOUT_ADD_REF, a, 1);
}

void wgpuBindGroupLayoutRelease(WGPUBindGroupLayout bindGroupLayout) {
    uint64_t a[] = { (uint64_t)(uintptr_t)bindGroupLayout };
    __wgpu_call(WGPU_CALL_BIND_GROUP_LAYOUT_RELEASE, a, 1);
}

WGPUBufferMapState wgpuBufferGetMapState(WGPUBuffer buffer) {
    uint64_t a[] = { (uint64_t)(uintptr_t)buffer };
    return (WGPUBufferMapState)__wgpu_call(WGPU_CALL_BUFFER_GET_MAP_STATE, a, 1);
}

uint64_t wgpuBufferGetSize(WGPUBuffer buffer) {
    uint64_t a[] = { (uint64_t)(uintptr_t)buffer };
    return (uint64_t)__wgpu_call(WGPU_CALL_BUFFER_GET_SIZE, a, 1);
}

WGPUBufferUsage wgpuBufferGetUsage(WGPUBuffer buffer) {
    uint64_t a[] = { (uint64_t)(uintptr_t)buffer };
    return (WGPUBufferUsage)__wgpu_call(WGPU_CALL_BUFFER_GET_USAGE, a, 1);
}

void wgpuBufferSetLabel(WGPUBuffer buffer, WGPUStringView label) {
    uint64_t a[] = { (uint64_t)(uintptr_t)buffer, (uint64_t)(uintptr_t)&label };
    __wgpu_call(WGPU_CALL_BUFFER_SET_LABEL, a, 2);
}

void wgpuBufferAddRef(WGPUBuffer buffer) {
    uint64_t a[] = { (uint64_t)(uintptr_t)buffer };
    __wgpu_call(WGPU_CALL_BUFFER_ADD_REF, a, 1);
}

void wgpuCommandBufferSetLabel(WGPUCommandBuffer commandBuffer, WGPUStringView label) {
    uint64_t a[] = { (uint64_t)(uintptr_t)commandBuffer, (uint64_t)(uintptr_t)&label };
    __wgpu_call(WGPU_CALL_COMMAND_BUFFER_SET_LABEL, a, 2);
}

void wgpuCommandBufferAddRef(WGPUCommandBuffer commandBuffer) {
    uint64_t a[] = { (uint64_t)(uintptr_t)commandBuffer };
    __wgpu_call(WGPU_CALL_COMMAND_BUFFER_ADD_REF, a, 1);
}

void wgpuCommandBufferRelease(WGPUCommandBuffer commandBuffer) {
    uint64_t a[] = { (uint64_t)(uintptr_t)commandBuffer };
    __wgpu_call(WGPU_CALL_COMMAND_BUFFER_RELEASE, a, 1);
}

WGPUComputePassEncoder wgpuCommandEncoderBeginComputePass(WGPUCommandEncoder commandEncoder, WGPUComputePassDescriptor const * descriptor) {
    uint64_t a[] = { (uint64_t)(uintptr_t)commandEncoder, (uint64_t)(uintptr_t)descriptor };
    return (WGPUComputePassEncoder)(uintptr_t)__wgpu_call(WGPU_CALL_COMMAND_ENCODER_BEGIN_COMPUTE_PASS, a, 2);
}

WGPURenderPassEncoder wgpuCommandEncoderBeginRenderPass(WGPUCommandEncoder commandEncoder, WGPURenderPassDescriptor const * descriptor) {
    uint64_t a[] = { (uint64_t)(uintptr_t)commandEncoder, (uint64_t)(uintptr_t)descriptor };
    return (WGPURenderPassEncoder)(uintptr_t)__wgpu_call(WGPU_CALL_COMMAND_ENCODER_BEGIN_RENDER_PASS, a, 2);
}

void wgpuCommandEncoderClearBuffer(WGPUCommandEncoder commandEncoder, WGPUBuffer buffer, uint64_t offset, uint64_t size) {
    uint64_t a[] = { (uint64_t)(uintptr_t)commandEncoder, (uint64_t)(uintptr_t)buffer, (uint64_t)offset, (uint64_t)size };
    __wgpu_call(WGPU_CALL_COMMAND_ENCODER_CLEAR_BUFFER, a, 4);
}

void wgpuCommandEncoderCopyBufferToBuffer(WGPUCommandEncoder commandEncoder, WGPUBuffer source, uint64_t sourceOffset, WGPUBuffer destination, uint64_t destinationOffset, uint64_t size) {
    uint64_t a[] = { (uint64_t)(uintptr_t)commandEncoder, (uint64_t)(uintptr_t)source, (uint64_t)sourceOffset, (uint64_t)(uintptr_t)destination, (uint64_t)destinationOffset, (uint64_t)size };
    __wgpu_call(WGPU_CALL_COMMAND_ENCODER_COPY_BUFFER_TO_BUFFER, a, 6);
}

void wgpuCommandEncoderCopyBufferToTexture(WGPUCommandEncoder commandEncoder, WGPUTexelCopyBufferInfo const * source, WGPUTexelCopyTextureInfo const * destination, WGPUExtent3D const * copySize) {
    uint64_t a[] = { (uint64_t)(uintptr_t)commandEncoder, (uint64_t)(uintptr_t)source, (uint64_t)(uintptr_t)destination, (uint64_t)(uintptr_t)copySize };
    __wgpu_call(WGPU_CALL_COMMAND_ENCODER_COPY_BUFFER_TO_TEXTURE, a, 4);
}

void wgpuCommandEncoderCopyTextureToBuffer(WGPUCommandEncoder commandEncoder, WGPUTexelCopyTextureInfo const * source, WGPUTexelCopyBufferInfo const * destination, WGPUExtent3D const * copySize) {
    uint64_t a[] = { (uint64_t)(uintptr_t)commandEncoder, (uint64_t)(uintptr_t)source, (uint64_t)(uintptr_t)destination, (uint64_t)(uintptr_t)copySize };
    __wgpu_call(WGPU_CALL_COMMAND_ENCODER_COPY_TEXTURE_TO_BUFFER, a, 4);
}

void wgpuCommandEncoderCopyTextureToTexture(WGPUCommandEncoder commandEncoder, WGPUTexelCopyTextureInfo const * source, WGPUTexelCopyTextureInfo const * destination, WGPUExtent3D const * copySize) {
    uint64_t a[] = { (uint64_t)(uintptr_t)commandEncoder, (uint64_t)(uintptr_t)source, (uint64_t)(uintptr_t)destination, (uint64_t)(uintptr_t)copySize };
    __wgpu_call(WGPU_CALL_COMMAND_ENCODER_COPY_TEXTURE_TO_TEXTURE, a, 4);
}

WGPUCommandBuffer wgpuCommandEncoderFinish(WGPUCommandEncoder commandEncoder, WGPUCommandBufferDescriptor const * descriptor) {
    uint64_t a[] = { (uint64_t)(uintptr_t)commandEncoder, (uint64_t)(uintptr_t)descriptor };
    return (WGPUCommandBuffer)(uintptr_t)__wgpu_call(WGPU_CALL_COMMAND_ENCODER_FINISH, a, 2);
}

void wgpuCommandEncoderInsertDebugMarker(WGPUCommandEncoder commandEncoder, WGPUStringView markerLabel) {
    uint64_t a[] = { (uint64_t)(uintptr_t)commandEncoder, (uint64_t)(uintptr_t)&markerLabel };
    __wgpu_call(WGPU_CALL_COMMAND_ENCODER_INSERT_DEBUG_MARKER, a, 2);
}

void wgpuCommandEncoderPopDebugGroup(WGPUCommandEncoder commandEncoder) {
    uint64_t a[] = { (uint64_t)(uintptr_t)commandEncoder };
    __wgpu_call(WGPU_CALL_COMMAND_ENCODER_POP_DEBUG_GROUP, a, 1);
}

void wgpuCommandEncoderPushDebugGroup(WGPUCommandEncoder commandEncoder, WGPUStringView groupLabel) {
    uint64_t a[] = { (uint64_t)(uintptr_t)commandEncoder, (uint64_t)(uintptr_t)&groupLabel };
    __wgpu_call(WGPU_CALL_COMMAND_ENCODER_PUSH_DEBUG_GROUP, a, 2);
}

void wgpuCommandEncoderResolveQuerySet(WGPUCommandEncoder commandEncoder, WGPUQuerySet querySet, uint32_t firstQuery, uint32_t queryCount, WGPUBuffer destination, uint64_t destinationOffset) {
    uint64_t a[] = { (uint64_t)(uintptr_t)commandEncoder, (uint64_t)(uintptr_t)querySet, (uint64_t)firstQuery, (uint64_t)queryCount, (uint64_t)(uintptr_t)destination, (uint64_t)destinationOffset };
    __wgpu_call(WGPU_CALL_COMMAND_ENCODER_RESOLVE_QUERY_SET, a, 6);
}

void wgpuCommandEncoderSetLabel(WGPUCommandEncoder commandEncoder, WGPUStringView label) {
    uint64_t a[] = { (uint64_t)(uintptr_t)commandEncoder, (uint64_t)(uintptr_t)&label };
    __wgpu_call(WGPU_CALL_COMMAND_ENCODER_SET_LABEL, a, 2);
}

void wgpuCommandEncoderWriteTimestamp(WGPUCommandEncoder commandEncoder, WGPUQuerySet querySet, uint32_t queryIndex) {
    uint64_t a[] = { (uint64_t)(uintptr_t)commandEncoder, (uint64_t)(uintptr_t)querySet, (uint64_t)queryIndex };
    __wgpu_call(WGPU_CALL_COMMAND_ENCODER_WRITE_TIMESTAMP, a, 3);
}

void wgpuCommandEncoderAddRef(WGPUCommandEncoder commandEncoder) {
    uint64_t a[] = { (uint64_t)(uintptr_t)commandEncoder };
    __wgpu_call(WGPU_CALL_COMMAND_ENCODER_ADD_REF, a, 1);
}

void wgpuCommandEncoderRelease(WGPUCommandEncoder commandEncoder) {
    uint64_t a[] = { (uint64_t)(uintptr_t)commandEncoder };
    __wgpu_call(WGPU_CALL_COMMAND_ENCODER_RELEASE, a, 1);
}

void wgpuComputePassEncoderDispatchWorkgroups(WGPUComputePassEncoder computePassEncoder, uint32_t workgroupCountX, uint32_t workgroupCountY, uint32_t workgroupCountZ) {
    uint64_t a[] = { (uint64_t)(uintptr_t)computePassEncoder, (uint64_t)workgroupCountX, (uint64_t)workgroupCountY, (uint64_t)workgroupCountZ };
    __wgpu_call(WGPU_CALL_COMPUTE_PASS_ENCODER_DISPATCH_WORKGROUPS, a, 4);
}

void wgpuComputePassEncoderDispatchWorkgroupsIndirect(WGPUComputePassEncoder computePassEncoder, WGPUBuffer indirectBuffer, uint64_t indirectOffset) {
    uint64_t a[] = { (uint64_t)(uintptr_t)computePassEncoder, (uint64_t)(uintptr_t)indirectBuffer, (uint64_t)indirectOffset };
    __wgpu_call(WGPU_CALL_COMPUTE_PASS_ENCODER_DISPATCH_WORKGROUPS_INDIRECT, a, 3);
}

void wgpuComputePassEncoderEnd(WGPUComputePassEncoder computePassEncoder) {
    uint64_t a[] = { (uint64_t)(uintptr_t)computePassEncoder };
    __wgpu_call(WGPU_CALL_COMPUTE_PASS_ENCODER_END, a, 1);
}

void wgpuComputePassEncoderInsertDebugMarker(WGPUComputePassEncoder computePassEncoder, WGPUStringView markerLabel) {
    uint64_t a[] = { (uint64_t)(uintptr_t)computePassEncoder, (uint64_t)(uintptr_t)&markerLabel };
    __wgpu_call(WGPU_CALL_COMPUTE_PASS_ENCODER_INSERT_DEBUG_MARKER, a, 2);
}

void wgpuComputePassEncoderPopDebugGroup(WGPUComputePassEncoder computePassEncoder) {
    uint64_t a[] = { (uint64_t)(uintptr_t)computePassEncoder };
    __wgpu_call(WGPU_CALL_COMPUTE_PASS_ENCODER_POP_DEBUG_GROUP, a, 1);
}

void wgpuComputePassEncoderPushDebugGroup(WGPUComputePassEncoder computePassEncoder, WGPUStringView groupLabel) {
    uint64_t a[] = { (uint64_t)(uintptr_t)computePassEncoder, (uint64_t)(uintptr_t)&groupLabel };
    __wgpu_call(WGPU_CALL_COMPUTE_PASS_ENCODER_PUSH_DEBUG_GROUP, a, 2);
}

void wgpuComputePassEncoderSetBindGroup(WGPUComputePassEncoder computePassEncoder, uint32_t groupIndex, WGPUBindGroup group, size_t dynamicOffsetCount, uint32_t const * dynamicOffsets) {
    uint64_t a[] = { (uint64_t)(uintptr_t)computePassEncoder, (uint64_t)groupIndex, (uint64_t)(uintptr_t)group, (uint64_t)dynamicOffsetCount, (uint64_t)(uintptr_t)dynamicOffsets };
    __wgpu_call(WGPU_CALL_COMPUTE_PASS_ENCODER_SET_BIND_GROUP, a, 5);
}

void wgpuComputePassEncoderSetImmediates(WGPUComputePassEncoder computePassEncoder, uint32_t offset, void const * data, size_t size) {
    uint64_t a[] = { (uint64_t)(uintptr_t)computePassEncoder, (uint64_t)offset, (uint64_t)(uintptr_t)data, (uint64_t)size };
    __wgpu_call(WGPU_CALL_COMPUTE_PASS_ENCODER_SET_IMMEDIATES, a, 4);
}

void wgpuComputePassEncoderSetLabel(WGPUComputePassEncoder computePassEncoder, WGPUStringView label) {
    uint64_t a[] = { (uint64_t)(uintptr_t)computePassEncoder, (uint64_t)(uintptr_t)&label };
    __wgpu_call(WGPU_CALL_COMPUTE_PASS_ENCODER_SET_LABEL, a, 2);
}

void wgpuComputePassEncoderSetPipeline(WGPUComputePassEncoder computePassEncoder, WGPUComputePipeline pipeline) {
    uint64_t a[] = { (uint64_t)(uintptr_t)computePassEncoder, (uint64_t)(uintptr_t)pipeline };
    __wgpu_call(WGPU_CALL_COMPUTE_PASS_ENCODER_SET_PIPELINE, a, 2);
}

void wgpuComputePassEncoderAddRef(WGPUComputePassEncoder computePassEncoder) {
    uint64_t a[] = { (uint64_t)(uintptr_t)computePassEncoder };
    __wgpu_call(WGPU_CALL_COMPUTE_PASS_ENCODER_ADD_REF, a, 1);
}

void wgpuComputePassEncoderRelease(WGPUComputePassEncoder computePassEncoder) {
    uint64_t a[] = { (uint64_t)(uintptr_t)computePassEncoder };
    __wgpu_call(WGPU_CALL_COMPUTE_PASS_ENCODER_RELEASE, a, 1);
}

WGPUBindGroupLayout wgpuComputePipelineGetBindGroupLayout(WGPUComputePipeline computePipeline, uint32_t groupIndex) {
    uint64_t a[] = { (uint64_t)(uintptr_t)computePipeline, (uint64_t)groupIndex };
    return (WGPUBindGroupLayout)(uintptr_t)__wgpu_call(WGPU_CALL_COMPUTE_PIPELINE_GET_BIND_GROUP_LAYOUT, a, 2);
}

void wgpuComputePipelineSetLabel(WGPUComputePipeline computePipeline, WGPUStringView label) {
    uint64_t a[] = { (uint64_t)(uintptr_t)computePipeline, (uint64_t)(uintptr_t)&label };
    __wgpu_call(WGPU_CALL_COMPUTE_PIPELINE_SET_LABEL, a, 2);
}

void wgpuComputePipelineAddRef(WGPUComputePipeline computePipeline) {
    uint64_t a[] = { (uint64_t)(uintptr_t)computePipeline };
    __wgpu_call(WGPU_CALL_COMPUTE_PIPELINE_ADD_REF, a, 1);
}

void wgpuComputePipelineRelease(WGPUComputePipeline computePipeline) {
    uint64_t a[] = { (uint64_t)(uintptr_t)computePipeline };
    __wgpu_call(WGPU_CALL_COMPUTE_PIPELINE_RELEASE, a, 1);
}

WGPUBindGroup wgpuDeviceCreateBindGroup(WGPUDevice device, WGPUBindGroupDescriptor const * descriptor) {
    uint64_t a[] = { (uint64_t)(uintptr_t)device, (uint64_t)(uintptr_t)descriptor };
    return (WGPUBindGroup)(uintptr_t)__wgpu_call(WGPU_CALL_DEVICE_CREATE_BIND_GROUP, a, 2);
}

WGPUBindGroupLayout wgpuDeviceCreateBindGroupLayout(WGPUDevice device, WGPUBindGroupLayoutDescriptor const * descriptor) {
    uint64_t a[] = { (uint64_t)(uintptr_t)device, (uint64_t)(uintptr_t)descriptor };
    return (WGPUBindGroupLayout)(uintptr_t)__wgpu_call(WGPU_CALL_DEVICE_CREATE_BIND_GROUP_LAYOUT, a, 2);
}

WGPUBuffer wgpuDeviceCreateBuffer(WGPUDevice device, WGPUBufferDescriptor const * descriptor) {
    uint64_t a[] = { (uint64_t)(uintptr_t)device, (uint64_t)(uintptr_t)descriptor };
    return (WGPUBuffer)(uintptr_t)__wgpu_call(WGPU_CALL_DEVICE_CREATE_BUFFER, a, 2);
}

WGPUCommandEncoder wgpuDeviceCreateCommandEncoder(WGPUDevice device, WGPUCommandEncoderDescriptor const * descriptor) {
    uint64_t a[] = { (uint64_t)(uintptr_t)device, (uint64_t)(uintptr_t)descriptor };
    return (WGPUCommandEncoder)(uintptr_t)__wgpu_call(WGPU_CALL_DEVICE_CREATE_COMMAND_ENCODER, a, 2);
}

WGPUComputePipeline wgpuDeviceCreateComputePipeline(WGPUDevice device, WGPUComputePipelineDescriptor const * descriptor) {
    uint64_t a[] = { (uint64_t)(uintptr_t)device, (uint64_t)(uintptr_t)descriptor };
    return (WGPUComputePipeline)(uintptr_t)__wgpu_call(WGPU_CALL_DEVICE_CREATE_COMPUTE_PIPELINE, a, 2);
}

WGPUPipelineLayout wgpuDeviceCreatePipelineLayout(WGPUDevice device, WGPUPipelineLayoutDescriptor const * descriptor) {
    uint64_t a[] = { (uint64_t)(uintptr_t)device, (uint64_t)(uintptr_t)descriptor };
    return (WGPUPipelineLayout)(uintptr_t)__wgpu_call(WGPU_CALL_DEVICE_CREATE_PIPELINE_LAYOUT, a, 2);
}

WGPUQuerySet wgpuDeviceCreateQuerySet(WGPUDevice device, WGPUQuerySetDescriptor const * descriptor) {
    uint64_t a[] = { (uint64_t)(uintptr_t)device, (uint64_t)(uintptr_t)descriptor };
    return (WGPUQuerySet)(uintptr_t)__wgpu_call(WGPU_CALL_DEVICE_CREATE_QUERY_SET, a, 2);
}

WGPURenderBundleEncoder wgpuDeviceCreateRenderBundleEncoder(WGPUDevice device, WGPURenderBundleEncoderDescriptor const * descriptor) {
    uint64_t a[] = { (uint64_t)(uintptr_t)device, (uint64_t)(uintptr_t)descriptor };
    return (WGPURenderBundleEncoder)(uintptr_t)__wgpu_call(WGPU_CALL_DEVICE_CREATE_RENDER_BUNDLE_ENCODER, a, 2);
}

WGPURenderPipeline wgpuDeviceCreateRenderPipeline(WGPUDevice device, WGPURenderPipelineDescriptor const * descriptor) {
    uint64_t a[] = { (uint64_t)(uintptr_t)device, (uint64_t)(uintptr_t)descriptor };
    return (WGPURenderPipeline)(uintptr_t)__wgpu_call(WGPU_CALL_DEVICE_CREATE_RENDER_PIPELINE, a, 2);
}

WGPUSampler wgpuDeviceCreateSampler(WGPUDevice device, WGPUSamplerDescriptor const * descriptor) {
    uint64_t a[] = { (uint64_t)(uintptr_t)device, (uint64_t)(uintptr_t)descriptor };
    return (WGPUSampler)(uintptr_t)__wgpu_call(WGPU_CALL_DEVICE_CREATE_SAMPLER, a, 2);
}

WGPUShaderModule wgpuDeviceCreateShaderModule(WGPUDevice device, WGPUShaderModuleDescriptor const * descriptor) {
    uint64_t a[] = { (uint64_t)(uintptr_t)device, (uint64_t)(uintptr_t)descriptor };
    return (WGPUShaderModule)(uintptr_t)__wgpu_call(WGPU_CALL_DEVICE_CREATE_SHADER_MODULE, a, 2);
}

WGPUTexture wgpuDeviceCreateTexture(WGPUDevice device, WGPUTextureDescriptor const * descriptor) {
    uint64_t a[] = { (uint64_t)(uintptr_t)device, (uint64_t)(uintptr_t)descriptor };
    return (WGPUTexture)(uintptr_t)__wgpu_call(WGPU_CALL_DEVICE_CREATE_TEXTURE, a, 2);
}

void wgpuDeviceDestroy(WGPUDevice device) {
    uint64_t a[] = { (uint64_t)(uintptr_t)device };
    __wgpu_call(WGPU_CALL_DEVICE_DESTROY, a, 1);
}

WGPUStatus wgpuDeviceGetAdapterInfo(WGPUDevice device, WGPUAdapterInfo * adapterInfo) {
    uint64_t a[] = { (uint64_t)(uintptr_t)device, (uint64_t)(uintptr_t)adapterInfo };
    return (WGPUStatus)__wgpu_call(WGPU_CALL_DEVICE_GET_ADAPTER_INFO, a, 2);
}

WGPUStatus wgpuDeviceGetLimits(WGPUDevice device, WGPULimits * limits) {
    uint64_t a[] = { (uint64_t)(uintptr_t)device, (uint64_t)(uintptr_t)limits };
    return (WGPUStatus)__wgpu_call(WGPU_CALL_DEVICE_GET_LIMITS, a, 2);
}

WGPUQueue wgpuDeviceGetQueue(WGPUDevice device) {
    uint64_t a[] = { (uint64_t)(uintptr_t)device };
    return (WGPUQueue)(uintptr_t)__wgpu_call(WGPU_CALL_DEVICE_GET_QUEUE, a, 1);
}

WGPUBool wgpuDeviceHasFeature(WGPUDevice device, WGPUFeatureName feature) {
    uint64_t a[] = { (uint64_t)(uintptr_t)device, (uint64_t)feature };
    return (WGPUBool)__wgpu_call(WGPU_CALL_DEVICE_HAS_FEATURE, a, 2);
}

void wgpuDevicePushErrorScope(WGPUDevice device, WGPUErrorFilter filter) {
    uint64_t a[] = { (uint64_t)(uintptr_t)device, (uint64_t)filter };
    __wgpu_call(WGPU_CALL_DEVICE_PUSH_ERROR_SCOPE, a, 2);
}

void wgpuDeviceSetLabel(WGPUDevice device, WGPUStringView label) {
    uint64_t a[] = { (uint64_t)(uintptr_t)device, (uint64_t)(uintptr_t)&label };
    __wgpu_call(WGPU_CALL_DEVICE_SET_LABEL, a, 2);
}

void wgpuDeviceAddRef(WGPUDevice device) {
    uint64_t a[] = { (uint64_t)(uintptr_t)device };
    __wgpu_call(WGPU_CALL_DEVICE_ADD_REF, a, 1);
}

void wgpuExternalTextureSetLabel(WGPUExternalTexture externalTexture, WGPUStringView label) {
    uint64_t a[] = { (uint64_t)(uintptr_t)externalTexture, (uint64_t)(uintptr_t)&label };
    __wgpu_call(WGPU_CALL_EXTERNAL_TEXTURE_SET_LABEL, a, 2);
}

void wgpuExternalTextureAddRef(WGPUExternalTexture externalTexture) {
    uint64_t a[] = { (uint64_t)(uintptr_t)externalTexture };
    __wgpu_call(WGPU_CALL_EXTERNAL_TEXTURE_ADD_REF, a, 1);
}

void wgpuExternalTextureRelease(WGPUExternalTexture externalTexture) {
    uint64_t a[] = { (uint64_t)(uintptr_t)externalTexture };
    __wgpu_call(WGPU_CALL_EXTERNAL_TEXTURE_RELEASE, a, 1);
}

WGPUSurface wgpuInstanceCreateSurface(WGPUInstance instance, WGPUSurfaceDescriptor const * descriptor) {
    uint64_t a[] = { (uint64_t)(uintptr_t)instance, (uint64_t)(uintptr_t)descriptor };
    return (WGPUSurface)(uintptr_t)__wgpu_call(WGPU_CALL_INSTANCE_CREATE_SURFACE, a, 2);
}

void wgpuInstanceGetWGSLLanguageFeatures(WGPUInstance instance, WGPUSupportedWGSLLanguageFeatures * features) {
    uint64_t a[] = { (uint64_t)(uintptr_t)instance, (uint64_t)(uintptr_t)features };
    __wgpu_call(WGPU_CALL_INSTANCE_GET_WGSLLANGUAGE_FEATURES, a, 2);
}

WGPUBool wgpuInstanceHasWGSLLanguageFeature(WGPUInstance instance, WGPUWGSLLanguageFeatureName feature) {
    uint64_t a[] = { (uint64_t)(uintptr_t)instance, (uint64_t)feature };
    return (WGPUBool)__wgpu_call(WGPU_CALL_INSTANCE_HAS_WGSLLANGUAGE_FEATURE, a, 2);
}

void wgpuInstanceAddRef(WGPUInstance instance) {
    uint64_t a[] = { (uint64_t)(uintptr_t)instance };
    __wgpu_call(WGPU_CALL_INSTANCE_ADD_REF, a, 1);
}

void wgpuInstanceRelease(WGPUInstance instance) {
    uint64_t a[] = { (uint64_t)(uintptr_t)instance };
    __wgpu_call(WGPU_CALL_INSTANCE_RELEASE, a, 1);
}

void wgpuPipelineLayoutSetLabel(WGPUPipelineLayout pipelineLayout, WGPUStringView label) {
    uint64_t a[] = { (uint64_t)(uintptr_t)pipelineLayout, (uint64_t)(uintptr_t)&label };
    __wgpu_call(WGPU_CALL_PIPELINE_LAYOUT_SET_LABEL, a, 2);
}

void wgpuPipelineLayoutAddRef(WGPUPipelineLayout pipelineLayout) {
    uint64_t a[] = { (uint64_t)(uintptr_t)pipelineLayout };
    __wgpu_call(WGPU_CALL_PIPELINE_LAYOUT_ADD_REF, a, 1);
}

void wgpuPipelineLayoutRelease(WGPUPipelineLayout pipelineLayout) {
    uint64_t a[] = { (uint64_t)(uintptr_t)pipelineLayout };
    __wgpu_call(WGPU_CALL_PIPELINE_LAYOUT_RELEASE, a, 1);
}

void wgpuQuerySetDestroy(WGPUQuerySet querySet) {
    uint64_t a[] = { (uint64_t)(uintptr_t)querySet };
    __wgpu_call(WGPU_CALL_QUERY_SET_DESTROY, a, 1);
}

uint32_t wgpuQuerySetGetCount(WGPUQuerySet querySet) {
    uint64_t a[] = { (uint64_t)(uintptr_t)querySet };
    return (uint32_t)__wgpu_call(WGPU_CALL_QUERY_SET_GET_COUNT, a, 1);
}

WGPUQueryType wgpuQuerySetGetType(WGPUQuerySet querySet) {
    uint64_t a[] = { (uint64_t)(uintptr_t)querySet };
    return (WGPUQueryType)__wgpu_call(WGPU_CALL_QUERY_SET_GET_TYPE, a, 1);
}

void wgpuQuerySetSetLabel(WGPUQuerySet querySet, WGPUStringView label) {
    uint64_t a[] = { (uint64_t)(uintptr_t)querySet, (uint64_t)(uintptr_t)&label };
    __wgpu_call(WGPU_CALL_QUERY_SET_SET_LABEL, a, 2);
}

void wgpuQuerySetAddRef(WGPUQuerySet querySet) {
    uint64_t a[] = { (uint64_t)(uintptr_t)querySet };
    __wgpu_call(WGPU_CALL_QUERY_SET_ADD_REF, a, 1);
}

void wgpuQuerySetRelease(WGPUQuerySet querySet) {
    uint64_t a[] = { (uint64_t)(uintptr_t)querySet };
    __wgpu_call(WGPU_CALL_QUERY_SET_RELEASE, a, 1);
}

void wgpuQueueSetLabel(WGPUQueue queue, WGPUStringView label) {
    uint64_t a[] = { (uint64_t)(uintptr_t)queue, (uint64_t)(uintptr_t)&label };
    __wgpu_call(WGPU_CALL_QUEUE_SET_LABEL, a, 2);
}

void wgpuQueueSubmit(WGPUQueue queue, size_t commandCount, WGPUCommandBuffer const * commands) {
    uint64_t a[] = { (uint64_t)(uintptr_t)queue, (uint64_t)commandCount, (uint64_t)(uintptr_t)commands };
    __wgpu_call(WGPU_CALL_QUEUE_SUBMIT, a, 3);
}

void wgpuQueueWriteBuffer(WGPUQueue queue, WGPUBuffer buffer, uint64_t bufferOffset, void const * data, size_t size) {
    uint64_t a[] = { (uint64_t)(uintptr_t)queue, (uint64_t)(uintptr_t)buffer, (uint64_t)bufferOffset, (uint64_t)(uintptr_t)data, (uint64_t)size };
    __wgpu_call(WGPU_CALL_QUEUE_WRITE_BUFFER, a, 5);
}

void wgpuQueueWriteTexture(WGPUQueue queue, WGPUTexelCopyTextureInfo const * destination, void const * data, size_t dataSize, WGPUTexelCopyBufferLayout const * dataLayout, WGPUExtent3D const * writeSize) {
    uint64_t a[] = { (uint64_t)(uintptr_t)queue, (uint64_t)(uintptr_t)destination, (uint64_t)(uintptr_t)data, (uint64_t)dataSize, (uint64_t)(uintptr_t)dataLayout, (uint64_t)(uintptr_t)writeSize };
    __wgpu_call(WGPU_CALL_QUEUE_WRITE_TEXTURE, a, 6);
}

void wgpuQueueAddRef(WGPUQueue queue) {
    uint64_t a[] = { (uint64_t)(uintptr_t)queue };
    __wgpu_call(WGPU_CALL_QUEUE_ADD_REF, a, 1);
}

void wgpuQueueRelease(WGPUQueue queue) {
    uint64_t a[] = { (uint64_t)(uintptr_t)queue };
    __wgpu_call(WGPU_CALL_QUEUE_RELEASE, a, 1);
}

void wgpuRenderBundleSetLabel(WGPURenderBundle renderBundle, WGPUStringView label) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderBundle, (uint64_t)(uintptr_t)&label };
    __wgpu_call(WGPU_CALL_RENDER_BUNDLE_SET_LABEL, a, 2);
}

void wgpuRenderBundleAddRef(WGPURenderBundle renderBundle) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderBundle };
    __wgpu_call(WGPU_CALL_RENDER_BUNDLE_ADD_REF, a, 1);
}

void wgpuRenderBundleRelease(WGPURenderBundle renderBundle) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderBundle };
    __wgpu_call(WGPU_CALL_RENDER_BUNDLE_RELEASE, a, 1);
}

void wgpuRenderBundleEncoderDraw(WGPURenderBundleEncoder renderBundleEncoder, uint32_t vertexCount, uint32_t instanceCount, uint32_t firstVertex, uint32_t firstInstance) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderBundleEncoder, (uint64_t)vertexCount, (uint64_t)instanceCount, (uint64_t)firstVertex, (uint64_t)firstInstance };
    __wgpu_call(WGPU_CALL_RENDER_BUNDLE_ENCODER_DRAW, a, 5);
}

void wgpuRenderBundleEncoderDrawIndexed(WGPURenderBundleEncoder renderBundleEncoder, uint32_t indexCount, uint32_t instanceCount, uint32_t firstIndex, int32_t baseVertex, uint32_t firstInstance) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderBundleEncoder, (uint64_t)indexCount, (uint64_t)instanceCount, (uint64_t)firstIndex, (uint64_t)baseVertex, (uint64_t)firstInstance };
    __wgpu_call(WGPU_CALL_RENDER_BUNDLE_ENCODER_DRAW_INDEXED, a, 6);
}

void wgpuRenderBundleEncoderDrawIndexedIndirect(WGPURenderBundleEncoder renderBundleEncoder, WGPUBuffer indirectBuffer, uint64_t indirectOffset) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderBundleEncoder, (uint64_t)(uintptr_t)indirectBuffer, (uint64_t)indirectOffset };
    __wgpu_call(WGPU_CALL_RENDER_BUNDLE_ENCODER_DRAW_INDEXED_INDIRECT, a, 3);
}

void wgpuRenderBundleEncoderDrawIndirect(WGPURenderBundleEncoder renderBundleEncoder, WGPUBuffer indirectBuffer, uint64_t indirectOffset) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderBundleEncoder, (uint64_t)(uintptr_t)indirectBuffer, (uint64_t)indirectOffset };
    __wgpu_call(WGPU_CALL_RENDER_BUNDLE_ENCODER_DRAW_INDIRECT, a, 3);
}

WGPURenderBundle wgpuRenderBundleEncoderFinish(WGPURenderBundleEncoder renderBundleEncoder, WGPURenderBundleDescriptor const * descriptor) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderBundleEncoder, (uint64_t)(uintptr_t)descriptor };
    return (WGPURenderBundle)(uintptr_t)__wgpu_call(WGPU_CALL_RENDER_BUNDLE_ENCODER_FINISH, a, 2);
}

void wgpuRenderBundleEncoderInsertDebugMarker(WGPURenderBundleEncoder renderBundleEncoder, WGPUStringView markerLabel) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderBundleEncoder, (uint64_t)(uintptr_t)&markerLabel };
    __wgpu_call(WGPU_CALL_RENDER_BUNDLE_ENCODER_INSERT_DEBUG_MARKER, a, 2);
}

void wgpuRenderBundleEncoderPopDebugGroup(WGPURenderBundleEncoder renderBundleEncoder) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderBundleEncoder };
    __wgpu_call(WGPU_CALL_RENDER_BUNDLE_ENCODER_POP_DEBUG_GROUP, a, 1);
}

void wgpuRenderBundleEncoderPushDebugGroup(WGPURenderBundleEncoder renderBundleEncoder, WGPUStringView groupLabel) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderBundleEncoder, (uint64_t)(uintptr_t)&groupLabel };
    __wgpu_call(WGPU_CALL_RENDER_BUNDLE_ENCODER_PUSH_DEBUG_GROUP, a, 2);
}

void wgpuRenderBundleEncoderSetBindGroup(WGPURenderBundleEncoder renderBundleEncoder, uint32_t groupIndex, WGPUBindGroup group, size_t dynamicOffsetCount, uint32_t const * dynamicOffsets) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderBundleEncoder, (uint64_t)groupIndex, (uint64_t)(uintptr_t)group, (uint64_t)dynamicOffsetCount, (uint64_t)(uintptr_t)dynamicOffsets };
    __wgpu_call(WGPU_CALL_RENDER_BUNDLE_ENCODER_SET_BIND_GROUP, a, 5);
}

void wgpuRenderBundleEncoderSetImmediates(WGPURenderBundleEncoder renderBundleEncoder, uint32_t offset, void const * data, size_t size) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderBundleEncoder, (uint64_t)offset, (uint64_t)(uintptr_t)data, (uint64_t)size };
    __wgpu_call(WGPU_CALL_RENDER_BUNDLE_ENCODER_SET_IMMEDIATES, a, 4);
}

void wgpuRenderBundleEncoderSetIndexBuffer(WGPURenderBundleEncoder renderBundleEncoder, WGPUBuffer buffer, WGPUIndexFormat format, uint64_t offset, uint64_t size) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderBundleEncoder, (uint64_t)(uintptr_t)buffer, (uint64_t)format, (uint64_t)offset, (uint64_t)size };
    __wgpu_call(WGPU_CALL_RENDER_BUNDLE_ENCODER_SET_INDEX_BUFFER, a, 5);
}

void wgpuRenderBundleEncoderSetLabel(WGPURenderBundleEncoder renderBundleEncoder, WGPUStringView label) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderBundleEncoder, (uint64_t)(uintptr_t)&label };
    __wgpu_call(WGPU_CALL_RENDER_BUNDLE_ENCODER_SET_LABEL, a, 2);
}

void wgpuRenderBundleEncoderSetPipeline(WGPURenderBundleEncoder renderBundleEncoder, WGPURenderPipeline pipeline) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderBundleEncoder, (uint64_t)(uintptr_t)pipeline };
    __wgpu_call(WGPU_CALL_RENDER_BUNDLE_ENCODER_SET_PIPELINE, a, 2);
}

void wgpuRenderBundleEncoderSetVertexBuffer(WGPURenderBundleEncoder renderBundleEncoder, uint32_t slot, WGPUBuffer buffer, uint64_t offset, uint64_t size) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderBundleEncoder, (uint64_t)slot, (uint64_t)(uintptr_t)buffer, (uint64_t)offset, (uint64_t)size };
    __wgpu_call(WGPU_CALL_RENDER_BUNDLE_ENCODER_SET_VERTEX_BUFFER, a, 5);
}

void wgpuRenderBundleEncoderAddRef(WGPURenderBundleEncoder renderBundleEncoder) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderBundleEncoder };
    __wgpu_call(WGPU_CALL_RENDER_BUNDLE_ENCODER_ADD_REF, a, 1);
}

void wgpuRenderBundleEncoderRelease(WGPURenderBundleEncoder renderBundleEncoder) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderBundleEncoder };
    __wgpu_call(WGPU_CALL_RENDER_BUNDLE_ENCODER_RELEASE, a, 1);
}

void wgpuRenderPassEncoderBeginOcclusionQuery(WGPURenderPassEncoder renderPassEncoder, uint32_t queryIndex) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderPassEncoder, (uint64_t)queryIndex };
    __wgpu_call(WGPU_CALL_RENDER_PASS_ENCODER_BEGIN_OCCLUSION_QUERY, a, 2);
}

void wgpuRenderPassEncoderDraw(WGPURenderPassEncoder renderPassEncoder, uint32_t vertexCount, uint32_t instanceCount, uint32_t firstVertex, uint32_t firstInstance) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderPassEncoder, (uint64_t)vertexCount, (uint64_t)instanceCount, (uint64_t)firstVertex, (uint64_t)firstInstance };
    __wgpu_call(WGPU_CALL_RENDER_PASS_ENCODER_DRAW, a, 5);
}

void wgpuRenderPassEncoderDrawIndexed(WGPURenderPassEncoder renderPassEncoder, uint32_t indexCount, uint32_t instanceCount, uint32_t firstIndex, int32_t baseVertex, uint32_t firstInstance) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderPassEncoder, (uint64_t)indexCount, (uint64_t)instanceCount, (uint64_t)firstIndex, (uint64_t)baseVertex, (uint64_t)firstInstance };
    __wgpu_call(WGPU_CALL_RENDER_PASS_ENCODER_DRAW_INDEXED, a, 6);
}

void wgpuRenderPassEncoderDrawIndexedIndirect(WGPURenderPassEncoder renderPassEncoder, WGPUBuffer indirectBuffer, uint64_t indirectOffset) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderPassEncoder, (uint64_t)(uintptr_t)indirectBuffer, (uint64_t)indirectOffset };
    __wgpu_call(WGPU_CALL_RENDER_PASS_ENCODER_DRAW_INDEXED_INDIRECT, a, 3);
}

void wgpuRenderPassEncoderDrawIndirect(WGPURenderPassEncoder renderPassEncoder, WGPUBuffer indirectBuffer, uint64_t indirectOffset) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderPassEncoder, (uint64_t)(uintptr_t)indirectBuffer, (uint64_t)indirectOffset };
    __wgpu_call(WGPU_CALL_RENDER_PASS_ENCODER_DRAW_INDIRECT, a, 3);
}

void wgpuRenderPassEncoderEnd(WGPURenderPassEncoder renderPassEncoder) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderPassEncoder };
    __wgpu_call(WGPU_CALL_RENDER_PASS_ENCODER_END, a, 1);
}

void wgpuRenderPassEncoderEndOcclusionQuery(WGPURenderPassEncoder renderPassEncoder) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderPassEncoder };
    __wgpu_call(WGPU_CALL_RENDER_PASS_ENCODER_END_OCCLUSION_QUERY, a, 1);
}

void wgpuRenderPassEncoderExecuteBundles(WGPURenderPassEncoder renderPassEncoder, size_t bundleCount, WGPURenderBundle const * bundles) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderPassEncoder, (uint64_t)bundleCount, (uint64_t)(uintptr_t)bundles };
    __wgpu_call(WGPU_CALL_RENDER_PASS_ENCODER_EXECUTE_BUNDLES, a, 3);
}

void wgpuRenderPassEncoderInsertDebugMarker(WGPURenderPassEncoder renderPassEncoder, WGPUStringView markerLabel) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderPassEncoder, (uint64_t)(uintptr_t)&markerLabel };
    __wgpu_call(WGPU_CALL_RENDER_PASS_ENCODER_INSERT_DEBUG_MARKER, a, 2);
}

void wgpuRenderPassEncoderPopDebugGroup(WGPURenderPassEncoder renderPassEncoder) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderPassEncoder };
    __wgpu_call(WGPU_CALL_RENDER_PASS_ENCODER_POP_DEBUG_GROUP, a, 1);
}

void wgpuRenderPassEncoderPushDebugGroup(WGPURenderPassEncoder renderPassEncoder, WGPUStringView groupLabel) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderPassEncoder, (uint64_t)(uintptr_t)&groupLabel };
    __wgpu_call(WGPU_CALL_RENDER_PASS_ENCODER_PUSH_DEBUG_GROUP, a, 2);
}

void wgpuRenderPassEncoderSetBindGroup(WGPURenderPassEncoder renderPassEncoder, uint32_t groupIndex, WGPUBindGroup group, size_t dynamicOffsetCount, uint32_t const * dynamicOffsets) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderPassEncoder, (uint64_t)groupIndex, (uint64_t)(uintptr_t)group, (uint64_t)dynamicOffsetCount, (uint64_t)(uintptr_t)dynamicOffsets };
    __wgpu_call(WGPU_CALL_RENDER_PASS_ENCODER_SET_BIND_GROUP, a, 5);
}

void wgpuRenderPassEncoderSetBlendConstant(WGPURenderPassEncoder renderPassEncoder, WGPUColor const * color) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderPassEncoder, (uint64_t)(uintptr_t)color };
    __wgpu_call(WGPU_CALL_RENDER_PASS_ENCODER_SET_BLEND_CONSTANT, a, 2);
}

void wgpuRenderPassEncoderSetImmediates(WGPURenderPassEncoder renderPassEncoder, uint32_t offset, void const * data, size_t size) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderPassEncoder, (uint64_t)offset, (uint64_t)(uintptr_t)data, (uint64_t)size };
    __wgpu_call(WGPU_CALL_RENDER_PASS_ENCODER_SET_IMMEDIATES, a, 4);
}

void wgpuRenderPassEncoderSetIndexBuffer(WGPURenderPassEncoder renderPassEncoder, WGPUBuffer buffer, WGPUIndexFormat format, uint64_t offset, uint64_t size) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderPassEncoder, (uint64_t)(uintptr_t)buffer, (uint64_t)format, (uint64_t)offset, (uint64_t)size };
    __wgpu_call(WGPU_CALL_RENDER_PASS_ENCODER_SET_INDEX_BUFFER, a, 5);
}

void wgpuRenderPassEncoderSetLabel(WGPURenderPassEncoder renderPassEncoder, WGPUStringView label) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderPassEncoder, (uint64_t)(uintptr_t)&label };
    __wgpu_call(WGPU_CALL_RENDER_PASS_ENCODER_SET_LABEL, a, 2);
}

void wgpuRenderPassEncoderSetPipeline(WGPURenderPassEncoder renderPassEncoder, WGPURenderPipeline pipeline) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderPassEncoder, (uint64_t)(uintptr_t)pipeline };
    __wgpu_call(WGPU_CALL_RENDER_PASS_ENCODER_SET_PIPELINE, a, 2);
}

void wgpuRenderPassEncoderSetScissorRect(WGPURenderPassEncoder renderPassEncoder, uint32_t x, uint32_t y, uint32_t width, uint32_t height) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderPassEncoder, (uint64_t)x, (uint64_t)y, (uint64_t)width, (uint64_t)height };
    __wgpu_call(WGPU_CALL_RENDER_PASS_ENCODER_SET_SCISSOR_RECT, a, 5);
}

void wgpuRenderPassEncoderSetStencilReference(WGPURenderPassEncoder renderPassEncoder, uint32_t reference) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderPassEncoder, (uint64_t)reference };
    __wgpu_call(WGPU_CALL_RENDER_PASS_ENCODER_SET_STENCIL_REFERENCE, a, 2);
}

void wgpuRenderPassEncoderSetVertexBuffer(WGPURenderPassEncoder renderPassEncoder, uint32_t slot, WGPUBuffer buffer, uint64_t offset, uint64_t size) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderPassEncoder, (uint64_t)slot, (uint64_t)(uintptr_t)buffer, (uint64_t)offset, (uint64_t)size };
    __wgpu_call(WGPU_CALL_RENDER_PASS_ENCODER_SET_VERTEX_BUFFER, a, 5);
}

void wgpuRenderPassEncoderSetViewport(WGPURenderPassEncoder renderPassEncoder, float x, float y, float width, float height, float minDepth, float maxDepth) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderPassEncoder, __wgpu_f32(x), __wgpu_f32(y), __wgpu_f32(width), __wgpu_f32(height), __wgpu_f32(minDepth), __wgpu_f32(maxDepth) };
    __wgpu_call(WGPU_CALL_RENDER_PASS_ENCODER_SET_VIEWPORT, a, 7);
}

void wgpuRenderPassEncoderAddRef(WGPURenderPassEncoder renderPassEncoder) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderPassEncoder };
    __wgpu_call(WGPU_CALL_RENDER_PASS_ENCODER_ADD_REF, a, 1);
}

void wgpuRenderPassEncoderRelease(WGPURenderPassEncoder renderPassEncoder) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderPassEncoder };
    __wgpu_call(WGPU_CALL_RENDER_PASS_ENCODER_RELEASE, a, 1);
}

WGPUBindGroupLayout wgpuRenderPipelineGetBindGroupLayout(WGPURenderPipeline renderPipeline, uint32_t groupIndex) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderPipeline, (uint64_t)groupIndex };
    return (WGPUBindGroupLayout)(uintptr_t)__wgpu_call(WGPU_CALL_RENDER_PIPELINE_GET_BIND_GROUP_LAYOUT, a, 2);
}

void wgpuRenderPipelineSetLabel(WGPURenderPipeline renderPipeline, WGPUStringView label) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderPipeline, (uint64_t)(uintptr_t)&label };
    __wgpu_call(WGPU_CALL_RENDER_PIPELINE_SET_LABEL, a, 2);
}

void wgpuRenderPipelineAddRef(WGPURenderPipeline renderPipeline) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderPipeline };
    __wgpu_call(WGPU_CALL_RENDER_PIPELINE_ADD_REF, a, 1);
}

void wgpuRenderPipelineRelease(WGPURenderPipeline renderPipeline) {
    uint64_t a[] = { (uint64_t)(uintptr_t)renderPipeline };
    __wgpu_call(WGPU_CALL_RENDER_PIPELINE_RELEASE, a, 1);
}

void wgpuSamplerSetLabel(WGPUSampler sampler, WGPUStringView label) {
    uint64_t a[] = { (uint64_t)(uintptr_t)sampler, (uint64_t)(uintptr_t)&label };
    __wgpu_call(WGPU_CALL_SAMPLER_SET_LABEL, a, 2);
}

void wgpuSamplerAddRef(WGPUSampler sampler) {
    uint64_t a[] = { (uint64_t)(uintptr_t)sampler };
    __wgpu_call(WGPU_CALL_SAMPLER_ADD_REF, a, 1);
}

void wgpuSamplerRelease(WGPUSampler sampler) {
    uint64_t a[] = { (uint64_t)(uintptr_t)sampler };
    __wgpu_call(WGPU_CALL_SAMPLER_RELEASE, a, 1);
}

void wgpuShaderModuleSetLabel(WGPUShaderModule shaderModule, WGPUStringView label) {
    uint64_t a[] = { (uint64_t)(uintptr_t)shaderModule, (uint64_t)(uintptr_t)&label };
    __wgpu_call(WGPU_CALL_SHADER_MODULE_SET_LABEL, a, 2);
}

void wgpuShaderModuleAddRef(WGPUShaderModule shaderModule) {
    uint64_t a[] = { (uint64_t)(uintptr_t)shaderModule };
    __wgpu_call(WGPU_CALL_SHADER_MODULE_ADD_REF, a, 1);
}

void wgpuShaderModuleRelease(WGPUShaderModule shaderModule) {
    uint64_t a[] = { (uint64_t)(uintptr_t)shaderModule };
    __wgpu_call(WGPU_CALL_SHADER_MODULE_RELEASE, a, 1);
}

void wgpuSupportedFeaturesFreeMembers(WGPUSupportedFeatures supportedFeatures) {
    uint64_t a[] = { (uint64_t)(uintptr_t)&supportedFeatures };
    __wgpu_call(WGPU_CALL_SUPPORTED_FEATURES_FREE_MEMBERS, a, 1);
}

void wgpuSupportedInstanceFeaturesFreeMembers(WGPUSupportedInstanceFeatures supportedInstanceFeatures) {
    uint64_t a[] = { (uint64_t)(uintptr_t)&supportedInstanceFeatures };
    __wgpu_call(WGPU_CALL_SUPPORTED_INSTANCE_FEATURES_FREE_MEMBERS, a, 1);
}

void wgpuSupportedWGSLLanguageFeaturesFreeMembers(WGPUSupportedWGSLLanguageFeatures supportedWGSLLanguageFeatures) {
    uint64_t a[] = { (uint64_t)(uintptr_t)&supportedWGSLLanguageFeatures };
    __wgpu_call(WGPU_CALL_SUPPORTED_WGSLLANGUAGE_FEATURES_FREE_MEMBERS, a, 1);
}

void wgpuSurfaceConfigure(WGPUSurface surface, WGPUSurfaceConfiguration const * config) {
    uint64_t a[] = { (uint64_t)(uintptr_t)surface, (uint64_t)(uintptr_t)config };
    __wgpu_call(WGPU_CALL_SURFACE_CONFIGURE, a, 2);
}

WGPUStatus wgpuSurfacePresent(WGPUSurface surface) {
    uint64_t a[] = { (uint64_t)(uintptr_t)surface };
    return (WGPUStatus)__wgpu_call(WGPU_CALL_SURFACE_PRESENT, a, 1);
}

void wgpuSurfaceSetLabel(WGPUSurface surface, WGPUStringView label) {
    uint64_t a[] = { (uint64_t)(uintptr_t)surface, (uint64_t)(uintptr_t)&label };
    __wgpu_call(WGPU_CALL_SURFACE_SET_LABEL, a, 2);
}

void wgpuSurfaceUnconfigure(WGPUSurface surface) {
    uint64_t a[] = { (uint64_t)(uintptr_t)surface };
    __wgpu_call(WGPU_CALL_SURFACE_UNCONFIGURE, a, 1);
}

void wgpuSurfaceAddRef(WGPUSurface surface) {
    uint64_t a[] = { (uint64_t)(uintptr_t)surface };
    __wgpu_call(WGPU_CALL_SURFACE_ADD_REF, a, 1);
}

void wgpuSurfaceRelease(WGPUSurface surface) {
    uint64_t a[] = { (uint64_t)(uintptr_t)surface };
    __wgpu_call(WGPU_CALL_SURFACE_RELEASE, a, 1);
}

void wgpuSurfaceCapabilitiesFreeMembers(WGPUSurfaceCapabilities surfaceCapabilities) {
    uint64_t a[] = { (uint64_t)(uintptr_t)&surfaceCapabilities };
    __wgpu_call(WGPU_CALL_SURFACE_CAPABILITIES_FREE_MEMBERS, a, 1);
}

WGPUTextureView wgpuTextureCreateView(WGPUTexture texture, WGPUTextureViewDescriptor const * descriptor) {
    uint64_t a[] = { (uint64_t)(uintptr_t)texture, (uint64_t)(uintptr_t)descriptor };
    return (WGPUTextureView)(uintptr_t)__wgpu_call(WGPU_CALL_TEXTURE_CREATE_VIEW, a, 2);
}

void wgpuTextureDestroy(WGPUTexture texture) {
    uint64_t a[] = { (uint64_t)(uintptr_t)texture };
    __wgpu_call(WGPU_CALL_TEXTURE_DESTROY, a, 1);
}

uint32_t wgpuTextureGetDepthOrArrayLayers(WGPUTexture texture) {
    uint64_t a[] = { (uint64_t)(uintptr_t)texture };
    return (uint32_t)__wgpu_call(WGPU_CALL_TEXTURE_GET_DEPTH_OR_ARRAY_LAYERS, a, 1);
}

WGPUTextureDimension wgpuTextureGetDimension(WGPUTexture texture) {
    uint64_t a[] = { (uint64_t)(uintptr_t)texture };
    return (WGPUTextureDimension)__wgpu_call(WGPU_CALL_TEXTURE_GET_DIMENSION, a, 1);
}

WGPUTextureFormat wgpuTextureGetFormat(WGPUTexture texture) {
    uint64_t a[] = { (uint64_t)(uintptr_t)texture };
    return (WGPUTextureFormat)__wgpu_call(WGPU_CALL_TEXTURE_GET_FORMAT, a, 1);
}

uint32_t wgpuTextureGetHeight(WGPUTexture texture) {
    uint64_t a[] = { (uint64_t)(uintptr_t)texture };
    return (uint32_t)__wgpu_call(WGPU_CALL_TEXTURE_GET_HEIGHT, a, 1);
}

uint32_t wgpuTextureGetMipLevelCount(WGPUTexture texture) {
    uint64_t a[] = { (uint64_t)(uintptr_t)texture };
    return (uint32_t)__wgpu_call(WGPU_CALL_TEXTURE_GET_MIP_LEVEL_COUNT, a, 1);
}

uint32_t wgpuTextureGetSampleCount(WGPUTexture texture) {
    uint64_t a[] = { (uint64_t)(uintptr_t)texture };
    return (uint32_t)__wgpu_call(WGPU_CALL_TEXTURE_GET_SAMPLE_COUNT, a, 1);
}

WGPUTextureViewDimension wgpuTextureGetTextureBindingViewDimension(WGPUTexture texture) {
    uint64_t a[] = { (uint64_t)(uintptr_t)texture };
    return (WGPUTextureViewDimension)__wgpu_call(WGPU_CALL_TEXTURE_GET_TEXTURE_BINDING_VIEW_DIMENSION, a, 1);
}

WGPUTextureUsage wgpuTextureGetUsage(WGPUTexture texture) {
    uint64_t a[] = { (uint64_t)(uintptr_t)texture };
    return (WGPUTextureUsage)__wgpu_call(WGPU_CALL_TEXTURE_GET_USAGE, a, 1);
}

uint32_t wgpuTextureGetWidth(WGPUTexture texture) {
    uint64_t a[] = { (uint64_t)(uintptr_t)texture };
    return (uint32_t)__wgpu_call(WGPU_CALL_TEXTURE_GET_WIDTH, a, 1);
}

void wgpuTextureSetLabel(WGPUTexture texture, WGPUStringView label) {
    uint64_t a[] = { (uint64_t)(uintptr_t)texture, (uint64_t)(uintptr_t)&label };
    __wgpu_call(WGPU_CALL_TEXTURE_SET_LABEL, a, 2);
}

void wgpuTextureAddRef(WGPUTexture texture) {
    uint64_t a[] = { (uint64_t)(uintptr_t)texture };
    __wgpu_call(WGPU_CALL_TEXTURE_ADD_REF, a, 1);
}

void wgpuTextureRelease(WGPUTexture texture) {
    uint64_t a[] = { (uint64_t)(uintptr_t)texture };
    __wgpu_call(WGPU_CALL_TEXTURE_RELEASE, a, 1);
}

void wgpuTextureViewSetLabel(WGPUTextureView textureView, WGPUStringView label) {
    uint64_t a[] = { (uint64_t)(uintptr_t)textureView, (uint64_t)(uintptr_t)&label };
    __wgpu_call(WGPU_CALL_TEXTURE_VIEW_SET_LABEL, a, 2);
}

void wgpuTextureViewAddRef(WGPUTextureView textureView) {
    uint64_t a[] = { (uint64_t)(uintptr_t)textureView };
    __wgpu_call(WGPU_CALL_TEXTURE_VIEW_ADD_REF, a, 1);
}

void wgpuTextureViewRelease(WGPUTextureView textureView) {
    uint64_t a[] = { (uint64_t)(uintptr_t)textureView };
    __wgpu_call(WGPU_CALL_TEXTURE_VIEW_RELEASE, a, 1);
}

