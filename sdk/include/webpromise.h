#ifndef ZEUS_PROMISE_H
#define ZEUS_PROMISE_H
#include <stddef.h>
#include <stdint.h>
#include <stdbool.h>
#ifdef __cplusplus
extern "C" {
#endif
/* Thread-local promise. The event loop owns a reference until settlement.
   A callback receives a borrowed promise. Take an owned result once. */
typedef struct WebPromiseImpl *WebPromise;
typedef uint32_t WebBuffer;
typedef enum { WEB_PENDING, WEB_FULFILLED, WEB_REJECTED } WebPromiseState;
typedef enum {
    WEB_OK,
    WEB_QUOTA,
    WEB_NOT_FOUND,
    WEB_INVALID,
    WEB_REFUSED,
    WEB_ABORTED,
    WEB_ENCODING,
    WEB_BUSY
} WebError;
typedef void (*WebCallback)(WebPromise, void *);
WebPromiseState webPromiseGetState(WebPromise);
WebError webPromiseGetError(WebPromise);
bool webPromiseThen(WebPromise, WebCallback, void *);
uint64_t webPromiseGetNumber(WebPromise);
WebBuffer webPromiseTakeBuffer(WebPromise);
/* Cancel a passive wait before it consumes an event or video frame.
   This has no effect on work already submitted to a device or file. */
bool webPromiseCancelWait(WebPromise);
void webPromiseRelease(WebPromise);
void webProcessEvents(void);
/* Optional typed adapter for the WebGPU device-lost future. Its number
   is a WGPUDeviceLostReason. Watching a device does not keep it alive. */
struct WGPUDeviceImpl;
WebPromise webDeviceLost(struct WGPUDeviceImpl *device);
/* Optional startup hook. Implement webStartup and call webReady(0) from
   the final completion. A nonzero status fails startup. */
void webStartup(void);
void webReady(int status);
/* Immutable buffers are shared between operations within a rank.
   Only explicit transfers to or from the game's linear memory copy bytes. */
WebBuffer webBufferCopy(const void *, size_t);
WebBuffer webBufferRetain(WebBuffer);
void webBufferRelease(WebBuffer);
size_t webBufferSize(WebBuffer);
size_t webBufferRead(WebBuffer, size_t offset, void *to, size_t size);
typedef struct WebBufferBuilder {
    void *data;
    size_t length, capacity;
} WebBufferBuilder;
bool webBufferAppend(WebBufferBuilder *, const void *, size_t);
WebBuffer webBufferFinish(WebBufferBuilder *);
void webBufferDiscard(WebBufferBuilder *);
#ifdef __cplusplus
}
#endif
#endif
