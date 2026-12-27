/* Zeus extensions. A successful upload is ordered before the next submit
 * after completion. Await queue work separately for a GPU fence. */
#ifndef ZEUS_WEBGPU_EXT_H
#define ZEUS_WEBGPU_EXT_H
#include <webpromise.h>
#include <webgpu/webgpu.h>
#ifdef __cplusplus
extern "C" {
#endif
WebPromise webQueueWriteBufferAsync(WGPUQueue queue, WGPUBuffer buffer, uint64_t offset,
                                    WebBuffer source, size_t sourceOffset, size_t size);
/* layout.offset is relative to the start of source. */
WebPromise webQueueWriteTextureAsync(WGPUQueue queue, const WGPUTexelCopyTextureInfo *to,
                                     WebBuffer source, const WGPUTexelCopyBufferLayout *layout,
                                     const WGPUExtent3D *extent);
/* Continue using the previous configuration until fulfillment. */
WebPromise webSurfaceConfigureAsync(WGPUSurface surface, const WGPUSurfaceConfiguration *config);
#ifdef __cplusplus
}
#endif
#endif
