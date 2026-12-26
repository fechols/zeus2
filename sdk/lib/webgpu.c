/* webgpu.h on the console: the functions that are more than their
 * arguments handed to the GPU device (webgpu_stubs.c has the rest).
 *
 * Callbacks. The console never calls a program by itself. What a function
 * with a callback asks for is either done when the function returns (an
 * adapter, a device, an error scope, a pipeline) or is an event the device
 * gives later (a mapping, a queue's work). Either way the callback waits
 * here as a pending future, and is called where its mode allows:
 * at once (AllowSpontaneous, when the answer is already there), in
 * wgpuInstanceProcessEvents (AllowProcessEvents and AllowSpontaneous), or
 * in wgpuInstanceWaitAny (every mode), on the CPU that calls those.
 *
 * Mapped memory. The GPU's memory is not the program's, so a mapped range
 * is memory of the program's own (malloc) that the device fills as the
 * range is asked for and reads back as the buffer is unmapped.
 *
 * Any CPU may call; one lock guards what is kept here, and is never held
 * while a callback runs. */
#include <stdlib.h>
#include <string.h>
#include <web.h>
#include <webgpu/webgpu.h>
#include "webgpu_calls.h"
#include "webgpu_layout.h"

/* The console's own calls, after the header's (zeus_gpu::zeus). */
enum {
    ZEUS_WGPU_REQUEST_ADAPTER = 0x1000, ZEUS_WGPU_REQUEST_DEVICE, ZEUS_WGPU_MAP_ASYNC, ZEUS_WGPU_WORK_DONE,
    ZEUS_WGPU_POP_ERROR_SCOPE, ZEUS_WGPU_EVENTS, ZEUS_WGPU_MAPPED_READ, ZEUS_WGPU_MAPPED_WRITE,
    ZEUS_WGPU_EVENT_BYTES = 512,
    ZEUS_WGPU_EVENT_MAPPED = 1, ZEUS_WGPU_EVENT_WORK_DONE, ZEUS_WGPU_EVENT_ERROR_UNCAPTURED
};

#include <pthread.h>
static pthread_mutex_t the_lock = PTHREAD_MUTEX_INITIALIZER;

static void lock(void) { pthread_mutex_lock(&the_lock); }

static void unlock(void) { pthread_mutex_unlock(&the_lock); }

/* ---- Futures ---- */

enum { ADAPTER = 1, DEVICE, MAPPED, WORK_DONE, POP_SCOPE, RENDER_PIPELINE, COMPUTE_PIPELINE, COMPILATION, LOST };

struct pending {
    uint64_t future; /* 0: free */
    uint32_t kind, mode;
    uint32_t done, status;
    void *callback, *userdata1, *userdata2;
    uint64_t value; /* the adapter, device or pipeline; an error's type */
    char *message;  /* malloc'd, or 0 */
    uint32_t length;
};

#define PENDING 256
static struct pending pending[PENDING];
/* Futures made here have the top bit: the device's never do. */
static uint64_t next_future = 1;

/* Room for a future (the lock held), or 0 when there are too many. */
static struct pending *pending_new(uint64_t future, uint32_t kind, uint32_t mode, void *callback, void *userdata1, void *userdata2) {
    for (int i = 0; i < PENDING; i++)
        if (!pending[i].future) {
            pending[i] = (struct pending){ .future = future, .kind = kind, .mode = mode, .callback = callback, .userdata1 = userdata1, .userdata2 = userdata2 };
            return &pending[i];
        }
    consoleLog("WebGPU: all 256 future slots are in use. Process events or wait for pending work.");
    return 0;
}

static struct pending *pending_find(uint64_t future) {
    if (future)
        for (int i = 0; i < PENDING; i++)
            if (pending[i].future == future) return &pending[i];
    return 0;
}

/* Call a finished future's callback (no lock held; `p` is a copy). */
static void fire(const struct pending *p) {
    const WGPUStringView message = { p->message, p->length };
    if (p->callback) switch (p->kind) {
        case ADAPTER: ((WGPURequestAdapterCallback)p->callback)(p->status, (WGPUAdapter)(uintptr_t)p->value, message, p->userdata1, p->userdata2); break;
        case DEVICE: ((WGPURequestDeviceCallback)p->callback)(p->status, (WGPUDevice)(uintptr_t)p->value, message, p->userdata1, p->userdata2); break;
        case MAPPED: ((WGPUBufferMapCallback)p->callback)(p->status, message, p->userdata1, p->userdata2); break;
        case WORK_DONE: ((WGPUQueueWorkDoneCallback)p->callback)(p->status, message, p->userdata1, p->userdata2); break;
        case POP_SCOPE: ((WGPUPopErrorScopeCallback)p->callback)(p->status, (WGPUErrorType)p->value, message, p->userdata1, p->userdata2); break;
        case RENDER_PIPELINE: ((WGPUCreateRenderPipelineAsyncCallback)p->callback)(p->status, (WGPURenderPipeline)(uintptr_t)p->value, message, p->userdata1, p->userdata2); break;
        case COMPUTE_PIPELINE: ((WGPUCreateComputePipelineAsyncCallback)p->callback)(p->status, (WGPUComputePipeline)(uintptr_t)p->value, message, p->userdata1, p->userdata2); break;
        case COMPILATION: {
            const WGPUCompilationInfo none = WGPU_COMPILATION_INFO_INIT;
            ((WGPUCompilationInfoCallback)p->callback)(p->status, &none, p->userdata1, p->userdata2);
            break;
        }
        }
    free(p->message);
}

/* Take a finished future out of the table, if its mode lets it be called
 * here (the lock held). */
static int take(struct pending *p, int waited, struct pending *out) {
    if (!p->future || !p->done) return 0;
    if (!waited && p->mode == WGPUCallbackMode_WaitAnyOnly) return 0;
    *out = *p;
    p->future = 0;
    return 1;
}

/* A future whose answer is known as it is made. */
static WGPUFuture finished(uint32_t kind, uint32_t mode, void *callback, void *userdata1, void *userdata2, uint32_t status, uint64_t value, const char *message, uint32_t length) {
    struct pending now;
    lock();
    const uint64_t future = 1ull << 63 | next_future++;
    struct pending *p = pending_new(future, kind, mode, callback, userdata1, userdata2);
    if (!p) {
        unlock();
        return (WGPUFuture){ 0 };
    }
    p->done = 1;
    p->status = status;
    p->value = value;
    if (length && (p->message = malloc(length))) {
        memcpy(p->message, message, length);
        p->length = length;
    }
    const int go = mode == WGPUCallbackMode_AllowSpontaneous && take(p, 0, &now);
    unlock();
    if (go) fire(&now);
    return (WGPUFuture){ future };
}

/* ---- Devices: where errors no scope caught go ---- */

#define DEVICES 16
static struct {
    WGPUDevice device;
    WGPUUncapturedErrorCallbackInfo errors;
} devices[DEVICES];

/* An event record (zeus_gpu::zeus::EVENT_BYTES). */
struct event {
    uint64_t future;
    uint32_t kind, status;
    uint64_t device;
    uint32_t error, length;
    char message[ZEUS_WGPU_EVENT_BYTES - 32];
};
_Static_assert(sizeof(struct event) == ZEUS_WGPU_EVENT_BYTES, "an event record");

/* The device's events taken in: futures finished, errors reported. Returns
 * how many there were. */
static uint32_t pull(int wait) {
    static struct event events[4]; /* guarded by pulling */
    static uint32_t pulling;
    uint32_t idle = 0;
    if (!__atomic_compare_exchange_n(&pulling, &idle, 1, 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED)) return 0;
    uint64_t a[] = { (uintptr_t)events, 4, (uint64_t)wait };
    const uint32_t n = (uint32_t)__wgpu_call(ZEUS_WGPU_EVENTS, a, 3);
    for (uint32_t i = 0; i < n && i < 4; i++) {
        const struct event *e = &events[i];
        const uint32_t length = e->length < sizeof e->message ? e->length : sizeof e->message;
        if (e->kind == ZEUS_WGPU_EVENT_ERROR_UNCAPTURED) {
            WGPUUncapturedErrorCallbackInfo to = { 0 };
            WGPUDevice device = (WGPUDevice)(uintptr_t)e->device;
            lock();
            for (int d = 0; d < DEVICES; d++)
                if (devices[d].device == device) to = devices[d].errors;
            unlock();
            if (to.callback) to.callback(&device, (WGPUErrorType)e->error, (WGPUStringView){ e->message, length }, to.userdata1, to.userdata2);
            continue;
        }
        lock();
        struct pending *p = pending_find(e->future);
        if (p) {
            p->done = 1;
            p->status = e->status;
            if (length && (p->message = malloc(length))) {
                memcpy(p->message, e->message, length);
                p->length = length;
            }
        }
        unlock();
    }
    __atomic_store_n(&pulling, 0, __ATOMIC_RELEASE);
    return n;
}

void wgpuInstanceProcessEvents(WGPUInstance instance) {
    (void)instance;
    while (pull(0) == 4) {}
    for (int i = 0; i < PENDING; i++) {
        struct pending now;
        lock();
        const int go = take(&pending[i], 0, &now);
        unlock();
        if (go) fire(&now);
    }
}

WGPUWaitStatus wgpuInstanceWaitAny(WGPUInstance instance, size_t futureCount, WGPUFutureWaitInfo *futures, uint64_t timeoutNS) {
    (void)instance;
    const uint64_t until = (uint64_t)(performanceNow() * 1000) + timeoutNS / 1000;
    for (;;) {
        pull(0);
        int any = 0;
        for (size_t i = 0; i < futureCount; i++) {
            struct pending now;
            lock();
            struct pending *p = pending_find(futures[i].future.id);
            /* One not here was called already. */
            const int gone = !p;
            const int go = p && take(p, 1, &now);
            unlock();
            if (go) fire(&now);
            futures[i].completed = gone || go;
            any |= gone || go;
        }
        if (any || !futureCount) return WGPUWaitStatus_Success;
        if (!timeoutNS || (uint64_t)(performanceNow() * 1000) >= until) return WGPUWaitStatus_TimedOut;
        /* Let the GPU's work in hand finish. */
        pull(1);
    }
}

WGPUFuture wgpuInstanceRequestAdapter(WGPUInstance instance, WGPURequestAdapterOptions const *options, WGPURequestAdapterCallbackInfo callbackInfo) {
    uint64_t a[] = { (uintptr_t)instance, (uintptr_t)options };
    const uint64_t adapter = __wgpu_call(ZEUS_WGPU_REQUEST_ADAPTER, a, 2);
    static const char none[] = "the console has no GPU";
    return finished(ADAPTER, callbackInfo.mode, callbackInfo.callback, callbackInfo.userdata1, callbackInfo.userdata2,
                    adapter ? WGPURequestAdapterStatus_Success : WGPURequestAdapterStatus_Unavailable, adapter, none, adapter ? 0 : sizeof none - 1);
}

WGPUFuture wgpuAdapterRequestDevice(WGPUAdapter adapter, WGPUDeviceDescriptor const *descriptor, WGPURequestDeviceCallbackInfo callbackInfo) {
    uint64_t a[] = { (uintptr_t)adapter, (uintptr_t)descriptor };
    const uint64_t device = __wgpu_call(ZEUS_WGPU_REQUEST_DEVICE, a, 2);
    static const char none[] = "the adapter gave no device";
    if (device && descriptor) {
        lock();
        for (int d = 0; d < DEVICES; d++)
            if (!devices[d].device) {
                devices[d].device = (WGPUDevice)(uintptr_t)device;
                devices[d].errors = descriptor->uncapturedErrorCallbackInfo;
                break;
            }
        unlock();
    }
    return finished(DEVICE, callbackInfo.mode, callbackInfo.callback, callbackInfo.userdata1, callbackInfo.userdata2,
                    device ? WGPURequestDeviceStatus_Success : WGPURequestDeviceStatus_Error, device, none, device ? 0 : sizeof none - 1);
}

void wgpuDeviceRelease(WGPUDevice device) {
    uint64_t a[] = { (uintptr_t)device };
    /* Gone when the device says so: its number is not given again. */
    if (__wgpu_call(WGPU_CALL_DEVICE_RELEASE, a, 1)) {
        lock();
        for (int d = 0; d < DEVICES; d++)
            if (devices[d].device == device) devices[d].device = 0;
        for (int i = 0; i < PENDING; i++)
            if (pending[i].kind == LOST && pending[i].value == (uintptr_t)device) pending[i].future = 0;
        unlock();
    }
}

/* A future the device will finish with an event. */
static WGPUFuture later(uint32_t kind, uint64_t future, uint32_t mode, void *callback, void *userdata1, void *userdata2) {
    lock();
    struct pending *p = future ? pending_new(future, kind, mode, callback, userdata1, userdata2) : 0;
    unlock();
    return (WGPUFuture){ p ? future : 0 };
}

WGPUFuture wgpuBufferMapAsync(WGPUBuffer buffer, WGPUMapMode mode, size_t offset, size_t size, WGPUBufferMapCallbackInfo callbackInfo) {
    /* The device's "the rest of the buffer" is all 64 bits, whatever a
     * size_t's size. */
    uint64_t a[] = { (uintptr_t)buffer, mode, offset, size == WGPU_WHOLE_MAP_SIZE ? UINT64_MAX : size };
    return later(MAPPED, __wgpu_call(ZEUS_WGPU_MAP_ASYNC, a, 4), callbackInfo.mode, callbackInfo.callback, callbackInfo.userdata1, callbackInfo.userdata2);
}

WGPUFuture wgpuQueueOnSubmittedWorkDone(WGPUQueue queue, WGPUQueueWorkDoneCallbackInfo callbackInfo) {
    uint64_t a[] = { (uintptr_t)queue };
    return later(WORK_DONE, __wgpu_call(ZEUS_WGPU_WORK_DONE, a, 1), callbackInfo.mode, callbackInfo.callback, callbackInfo.userdata1, callbackInfo.userdata2);
}

WGPUFuture wgpuDevicePopErrorScope(WGPUDevice device, WGPUPopErrorScopeCallbackInfo callbackInfo) {
    struct event *e = malloc(sizeof *e);
    if (!e) return (WGPUFuture){ 0 };
    memset(e, 0, sizeof *e);
    uint64_t a[] = { (uintptr_t)device, (uintptr_t)e };
    __wgpu_call(ZEUS_WGPU_POP_ERROR_SCOPE, a, 2);
    const uint32_t length = e->length < sizeof e->message ? e->length : sizeof e->message;
    const WGPUFuture f = finished(POP_SCOPE, callbackInfo.mode, callbackInfo.callback, callbackInfo.userdata1, callbackInfo.userdata2,
                                  e->status ? e->status : WGPUPopErrorScopeStatus_Error, e->error ? e->error : WGPUErrorType_NoError, e->message, length);
    free(e);
    return f;
}

/* Pipelines are made when asked for: the console makes them before the
 * program starts, so there is nothing to wait for. */
WGPUFuture wgpuDeviceCreateRenderPipelineAsync(WGPUDevice device, WGPURenderPipelineDescriptor const *descriptor, WGPUCreateRenderPipelineAsyncCallbackInfo callbackInfo) {
    const WGPURenderPipeline p = wgpuDeviceCreateRenderPipeline(device, descriptor);
    return finished(RENDER_PIPELINE, callbackInfo.mode, callbackInfo.callback, callbackInfo.userdata1, callbackInfo.userdata2,
                    p ? WGPUCreatePipelineAsyncStatus_Success : WGPUCreatePipelineAsyncStatus_ValidationError, (uintptr_t)p, 0, 0);
}

WGPUFuture wgpuDeviceCreateComputePipelineAsync(WGPUDevice device, WGPUComputePipelineDescriptor const *descriptor, WGPUCreateComputePipelineAsyncCallbackInfo callbackInfo) {
    const WGPUComputePipeline p = wgpuDeviceCreateComputePipeline(device, descriptor);
    return finished(COMPUTE_PIPELINE, callbackInfo.mode, callbackInfo.callback, callbackInfo.userdata1, callbackInfo.userdata2,
                    p ? WGPUCreatePipelineAsyncStatus_Success : WGPUCreatePipelineAsyncStatus_ValidationError, (uintptr_t)p, 0, 0);
}

/* A module's messages are the console's to show when the cartridge is
 * built; a running program is told there are none. */
WGPUFuture wgpuShaderModuleGetCompilationInfo(WGPUShaderModule shaderModule, WGPUCompilationInfoCallbackInfo callbackInfo) {
    (void)shaderModule;
    return finished(COMPILATION, callbackInfo.mode, callbackInfo.callback, callbackInfo.userdata1, callbackInfo.userdata2,
                    WGPUCompilationInfoRequestStatus_Success, 0, 0, 0);
}

/* One loss event per live device, even if the game checks it every frame. */
WGPUFuture wgpuDeviceGetLostFuture(WGPUDevice device) {
    lock();
    for (int i = 0; i < PENDING; i++) {
        if (pending[i].future && pending[i].kind == LOST && pending[i].value == (uintptr_t)device) {
            WGPUFuture existing = { pending[i].future };
            unlock();
            return existing;
        }
    }
    const uint64_t future = 1ull << 63 | next_future++;
    struct pending *p = pending_new(future, LOST, WGPUCallbackMode_WaitAnyOnly, 0, 0, 0);
    if (p) p->value = (uintptr_t)device;
    unlock();
    return (WGPUFuture){ p ? future : 0 };
}

/* ---- Mapped memory ---- */

struct range {
    struct range *next;
    WGPUBuffer buffer;
    void *data;
    size_t offset, size;
    int written; /* handed out to be written */
};
static struct range *ranges;

WGPUStatus wgpuBufferReadMappedRange(WGPUBuffer buffer, size_t offset, void *data, size_t size) {
    uint64_t a[] = { (uintptr_t)buffer, offset, size, (uintptr_t)data };
    return (WGPUStatus)__wgpu_call(ZEUS_WGPU_MAPPED_READ, a, 4);
}

WGPUStatus wgpuBufferWriteMappedRange(WGPUBuffer buffer, size_t offset, void const *data, size_t size) {
    uint64_t a[] = { (uintptr_t)buffer, offset, size, (uintptr_t)data };
    return (WGPUStatus)__wgpu_call(ZEUS_WGPU_MAPPED_WRITE, a, 4);
}

static void *mapped(WGPUBuffer buffer, size_t offset, size_t size, int written) {
    if (size == WGPU_WHOLE_MAP_SIZE) {
        const uint64_t whole = wgpuBufferGetSize(buffer);
        if (offset > whole) return 0;
        size = whole - offset;
    }
    struct range *r = malloc(sizeof *r);
    /* What a GPU hands out is aligned for anything. */
    void *data = r ? aligned_alloc(16, (size + 15) & ~(size_t)15) : 0;
    if (!data || wgpuBufferReadMappedRange(buffer, offset, data, size) != WGPUStatus_Success) {
        free(data);
        free(r);
        return 0;
    }
    *r = (struct range){ .buffer = buffer, .data = data, .offset = offset, .size = size, .written = written };
    lock();
    r->next = ranges;
    ranges = r;
    unlock();
    return data;
}

void *wgpuBufferGetMappedRange(WGPUBuffer buffer, size_t offset, size_t size) { return mapped(buffer, offset, size, 1); }
void const *wgpuBufferGetConstMappedRange(WGPUBuffer buffer, size_t offset, size_t size) { return mapped(buffer, offset, size, 0); }

/* The buffer's ranges given back to the device and freed. */
static void unmapped(WGPUBuffer buffer, int keep) {
    lock();
    struct range *mine = 0, **at = &ranges;
    while (*at) {
        struct range *r = *at;
        if (r->buffer == buffer) {
            *at = r->next;
            r->next = mine;
            mine = r;
        } else at = &r->next;
    }
    unlock();
    while (mine) {
        struct range *r = mine;
        mine = r->next;
        if (keep && r->written) wgpuBufferWriteMappedRange(buffer, r->offset, r->data, r->size);
        free(r->data);
        free(r);
    }
}

void wgpuBufferUnmap(WGPUBuffer buffer) {
    unmapped(buffer, 1);
    uint64_t a[] = { (uintptr_t)buffer };
    __wgpu_call(WGPU_CALL_BUFFER_UNMAP, a, 1);
}

void wgpuBufferDestroy(WGPUBuffer buffer) {
    unmapped(buffer, 0);
    uint64_t a[] = { (uintptr_t)buffer };
    __wgpu_call(WGPU_CALL_BUFFER_DESTROY, a, 1);
}

void wgpuBufferRelease(WGPUBuffer buffer) {
    uint64_t a[] = { (uintptr_t)buffer };
    /* Gone when the device says so: then its ranges are too. */
    if (__wgpu_call(WGPU_CALL_BUFFER_RELEASE, a, 1)) unmapped(buffer, 0);
}

/* ---- The screen ---- */

/* The features the console's GPU has on this host (wgpuAdapterHasFeature
 * of each in turn): the list is the library's, the same for an adapter and
 * its devices, and there is nothing for wgpuSupportedFeaturesFreeMembers
 * to free. */
static void features_of(uint32_t has, uint64_t object, WGPUSupportedFeatures *features) {
    enum { NAMES = 64 };
    static WGPUFeatureName names[NAMES];
    size_t count = 0;
    for (uint32_t name = 1; name < NAMES; name++) {
        uint64_t a[] = { object, name };
        if (__wgpu_call(has, a, 2)) names[count++] = (WGPUFeatureName)name;
    }
    features->featureCount = count;
    features->features = names;
}

void wgpuAdapterGetFeatures(WGPUAdapter adapter, WGPUSupportedFeatures *features) {
    features_of(WGPU_CALL_ADAPTER_HAS_FEATURE, (uintptr_t)adapter, features);
}

void wgpuDeviceGetFeatures(WGPUDevice device, WGPUSupportedFeatures *features) {
    features_of(WGPU_CALL_DEVICE_HAS_FEATURE, (uintptr_t)device, features);
}

/* What the screen's surface can be, whatever the host: it is the console's. */
WGPUStatus wgpuSurfaceGetCapabilities(WGPUSurface surface, WGPUAdapter adapter, WGPUSurfaceCapabilities *capabilities) {
    (void)surface, (void)adapter;
    static const WGPUTextureFormat formats[] = { WGPUTextureFormat_RGBA8Unorm, WGPUTextureFormat_RGBA8UnormSrgb };
    static const WGPUPresentMode present_modes[] = { WGPUPresentMode_Fifo };
    static const WGPUCompositeAlphaMode alpha_modes[] = { WGPUCompositeAlphaMode_Opaque };
    capabilities->usages = WGPUTextureUsage_RenderAttachment | WGPUTextureUsage_CopySrc | WGPUTextureUsage_CopyDst | WGPUTextureUsage_TextureBinding;
    capabilities->formatCount = 2;
    capabilities->formats = formats;
    capabilities->presentModeCount = 1;
    capabilities->presentModes = present_modes;
    capabilities->alphaModeCount = 1;
    capabilities->alphaModes = alpha_modes;
    return WGPUStatus_Success;
}

void wgpuSurfaceGetCurrentTexture(WGPUSurface surface, WGPUSurfaceTexture *surfaceTexture) {
    uint64_t a[] = { (uintptr_t)surface, (uintptr_t)surfaceTexture };
    surfaceTexture->texture = NULL;
    surfaceTexture->status = WGPUSurfaceGetCurrentTextureStatus_Error;
    __wgpu_call(WGPU_CALL_SURFACE_GET_CURRENT_TEXTURE, a, 2);
}
