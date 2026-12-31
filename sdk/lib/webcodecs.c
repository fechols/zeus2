/* The host owns workers and frame storage. Only this main-thread pump calls
 * game code. A callback can close, reset or even replace its own decoder. */
#include <webcodecs.h>
#include <string.h>

_Static_assert(sizeof(WCVideoFrameInfo) == 64, "web.codecs frame descriptor");
__attribute__((import_module("web.v2"), import_name("codecs")))
extern int64_t codecs(uint32_t op, const uint64_t *words, uint32_t count);
#define ID(x) ((uintptr_t)(x))
#define CALL(op, ...) codecs(op, (const uint64_t[]){__VA_ARGS__}, \
                             sizeof((const uint64_t[]){__VA_ARGS__}) / sizeof(uint64_t))

#include "promise.h"
/* Match the host's frame handle limit so a queued decoder can still be
   flushed at the same point as a decoder using output callbacks. */
enum { FRAME_LIMIT = 256 };
typedef struct {
    WCVideoDecoder handle;
    WCVideoDecoderInit init;
    WebPromise pending[16];
    unsigned count;
    uint64_t generation, input, flushed[16];
    bool queued, eof, reported;
    WCVideoFrame frames[FRAME_LIMIT];
    unsigned size;
    WCStatus error;
} Decoder;
static Decoder slots[4];
static uint64_t generation;
extern void (*__wc_dispatch)(void);

static Decoder *lookup(WCVideoDecoder d) {
    for (unsigned i = 0; d && i < 4; i++)
        if (slots[i].handle == d) return &slots[i];
    return NULL;
}

static void dispatch(void);
static void cancel(Decoder *s, bool close) {
    Decoder old = *s;
    s->count = 0;
    s->generation = ++generation;
    s->eof = false;
    while (s->size) wcVideoFrameClose(s->frames[--s->size]);
    if (close) {
        s->handle = NULL;
        __wc_dispatch = NULL;
        for (unsigned i = 0; i < 4; i++)
            if (slots[i].handle) __wc_dispatch = dispatch;
    }
    for (unsigned i = 0; i < old.count; i++) {
        __web_resolve(old.pending[i],WEB_ABORTED,0,NULL);
    }
}

static void dispatch(void) {
    for (unsigned i = 0; i < 4; i++) {
        Decoder *s = &slots[i];
        WCVideoDecoder d = s->handle;
        for (unsigned n = 0; d && d == s->handle && n < 16; n++) {
            if (s->error || s->size == FRAME_LIMIT) break;
            int64_t event = CALL(9, ID(d));
            if (event <= 0) break;
            uint32_t value = (uint32_t)event;
            WCVideoDecoderInit init = s->init;
            switch (event >> 32) {
            case 1:
                if (s->queued) s->frames[s->size++] = (WCVideoFrame)(uintptr_t)value;
                else init.output((WCVideoFrame)(uintptr_t)value, init.userdata);
                break;
            case 2:
                if (s->count) {
                    WebPromise c = s->pending[0];
                    memmove(s->pending, s->pending + 1, --s->count * sizeof(c));
                    s->eof = s->flushed[0] == s->input;
                    memmove(s->flushed, s->flushed + 1, s->count * sizeof(uint64_t));
                    __web_resolve(c,WEB_OK,1,NULL);
                }
                break;
            case 3:
                if (init.ondequeue) init.ondequeue(init.userdata);
                break;
            case 4:
                if (s->queued) {
                    /* Keep already delivered frames and the final error for the
                       consumer, and release the native worker immediately. */
                    s->error = (WCStatus)value;
                    CALL(8, ID(d));
                    while (s->count) __web_resolve(s->pending[--s->count], WEB_ENCODING, 0, NULL);
                } else {
                    wcVideoDecoderClose(d);
                    init.error((WCStatus)value, init.userdata);
                }
                break;
            }
        }
    }
}

static WCVideoDecoder create(const WCVideoDecoderInit *init) {
    for (unsigned i = 0; i < 4; i++) {
        if (slots[i].handle) continue;
        int64_t id = codecs(0, NULL, 0);
        if (id <= 0) return NULL;
        WCVideoDecoder d = (WCVideoDecoder)(uintptr_t)id;
        slots[i] = (Decoder){.handle = d, .generation = ++generation, .queued = !init};
        if (init) slots[i].init = *init;
        __wc_dispatch = dispatch;
        return d;
    }
    return NULL;
}

WCVideoDecoder wcVideoDecoderCreate(const WCVideoDecoderInit *init) {
    return init && init->output && init->error ? create(init) : NULL;
}
WCVideoDecoder wcVideoDecoderCreateQueued(void) { return create(NULL); }
WCStatus wcVideoDecoderNextFrame(WCVideoDecoder d, WCVideoFrame *out) {
    Decoder *s = lookup(d);
    if (!out || !s || !s->queued) return WC_INVALID_STATE;
    *out = NULL;
    if (!s->size) {
        if (!s->error || s->reported) return WC_OK;
        s->reported = true;
        return s->error;
    }
    *out = s->frames[0];
    memmove(s->frames, s->frames + 1, --s->size * sizeof(*out));
    return WC_OK;
}
static void dropFrame(uintptr_t f) { wcVideoFrameClose((WCVideoFrame)f); }
static bool decoderPoll(WebPromise p) {
    if (p->refs == 1 && !p->callback) return true;
    Decoder *s = lookup((WCVideoDecoder)(uintptr_t)p->id);
    if (!s || s->generation != p->value) {
        __web_resolve(p, WEB_ABORTED, 0, NULL);
    } else if (p->kind == 1 && s->size) {
        WCVideoFrame frame;
        wcVideoDecoderNextFrame(s->handle, &frame);
        __web_resolve(p, WEB_OK, ID(frame), dropFrame);
    } else if (s->error) {
        __web_resolve(p, WEB_ENCODING, 0, NULL);
    } else {
        if (p->kind == 1 ? !s->eof : wcVideoDecoderGetDecodeQueueSize(s->handle) >= 8)
            return false;
        __web_resolve(p, WEB_OK, 0, NULL);
    }
    return true;
}
static WebPromise waitFor(WCVideoDecoder d, unsigned kind) {
    Decoder *s = lookup(d);
    if (!s || (kind == 1 && !s->queued) || (!s->error && wcVideoDecoderGetState(d) != WC_CONFIGURED))
        return __web_rejected(WEB_INVALID);
    WebPromise p = __web_new(decoderPoll);
    if (p) {
        p->id = ID(d);
        p->value = s->generation;
        p->kind = kind;
        p->passive = true;
    }
    return p;
}
WebPromise wcVideoDecoderNextFrameAsync(WCVideoDecoder d) { return waitFor(d, 1); }
WebPromise wcVideoDecoderDecodeReady(WCVideoDecoder d) { return waitFor(d, 2); }
WCVideoFrame webPromiseTakeVideoFrame(WebPromise p) {
    return (WCVideoFrame)__web_take(p, dropFrame);
}

static int64_t config(uint32_t op, WCVideoDecoder d, const WCVideoDecoderConfig *c) {
    if (!c || !c->codec) return -WC_INVALID;
    uint32_t color = c->primaries | c->transfer << 8 | c->matrixPlusOne << 16 |
                     (uint32_t)c->range << 24;
    uint32_t flags = c->flip | (c->optimizeForLatency << 1) | (c->maxDecodeThreads << 2);
    return CALL(op, ID(d), ID(c->codec), strlen(c->codec), c->codedWidth,
                c->codedHeight, c->rotation, flags, color);
}
bool __wc_supported(const WCVideoDecoderConfig *c) {
    return config(1, NULL, c) == 1;
}
WebPromise wcVideoDecoderIsConfigSupported(const WCVideoDecoderConfig *c) {
    WebPromise p=__web_new(NULL);
    if (p) __web_resolve(p,WEB_OK,__wc_supported(c),NULL);
    return p;
}
WCStatus wcVideoDecoderConfigure(WCVideoDecoder d, const WCVideoDecoderConfig *c) {
    return -config(2, d, c);
}
WCCodecState wcVideoDecoderGetState(WCVideoDecoder d) {
    int64_t state = CALL(3, ID(d));
    return state < 0 ? WC_CLOSED : (WCCodecState)state;
}
uint32_t wcVideoDecoderGetDecodeQueueSize(WCVideoDecoder d) {
    int64_t size = CALL(4, ID(d));
    return size < 0 ? 0 : (uint32_t)size;
}
WCStatus wcVideoDecoderDecode(WCVideoDecoder d, const WCEncodedVideoChunk *chunk) {
    if (!chunk) return WC_INVALID;
    WCStatus status = -CALL(5, ID(d), chunk->type, chunk->timestamp, chunk->duration,
                 ID(chunk->data), chunk->byteLength);
    Decoder *s = lookup(d);
    if (s && !status) { s->eof = false; s->input++; }
    return status;
}
WebPromise wcVideoDecoderFlush(WCVideoDecoder d) {
    WebPromise p=__web_new(NULL);
    if (!p) return NULL;
    Decoder *s=lookup(d);
    if (!s || s->count==16 || CALL(6,ID(d))) __web_resolve(p,WEB_INVALID,0,NULL);
    else { s->flushed[s->count] = s->input; s->pending[s->count++]=p; }
    return p;
}
WCStatus wcVideoDecoderReset(WCVideoDecoder d) {
    Decoder *s = lookup(d);
    if (!s) return WC_INVALID_STATE;
    WCStatus status = -CALL(7, ID(d));
    if (!status) cancel(s, false);
    return status;
}
void wcVideoDecoderClose(WCVideoDecoder d) {
    Decoder *s = lookup(d);
    if (s && (s->error || !CALL(8, ID(d)))) cancel(s, true);
}

WCStatus wcVideoFrameGetInfo(WCVideoFrame f, WCVideoFrameInfo *info) {
    return -CALL(10, ID(f), ID(info));
}
WCVideoFrame wcVideoFrameClone(WCVideoFrame f) {
    int64_t id = CALL(11, ID(f));
    return id > 0 ? (WCVideoFrame)(uintptr_t)id : NULL;
}
void wcVideoFrameClose(WCVideoFrame f) {
    CALL(12, ID(f));
}

static size_t layoutFor(const WCVideoFrameInfo *info, WCVideoPixelFormat format,
                        WCPlaneLayout planes[3]) {
    uint32_t w = info->codedWidth, h = info->codedHeight;
    if (planes) {
        memset(planes, 0, 3 * sizeof(*planes));
        planes[0].stride = format == WC_RGBA ? 4 * w : w;
    }
    if (format == WC_RGBA) return w * h * 4;
    if (format != WC_NATIVE && format != info->format) return 0;
    if (info->format == WC_I400) return w * h;
    uint32_t cw = info->format == WC_I444 ? w : (w + 1) / 2;
    uint32_t ch = info->format == WC_I420 ? (h + 1) / 2 : h;
    if (planes) {
        planes[1] = (WCPlaneLayout){w * h, cw};
        planes[2] = (WCPlaneLayout){w * h + cw * ch, cw};
    }
    return w * h + 2 * cw * ch;
}
size_t wcVideoFrameAllocationSize(WCVideoFrame f, WCVideoPixelFormat format) {
    WCVideoFrameInfo info;
    return wcVideoFrameGetInfo(f, &info) ? 0 : layoutFor(&info, format, NULL);
}
WCStatus wcVideoFrameLayout(WCVideoFrame f, WCVideoPixelFormat format, WCPlaneLayout layout[3]) {
    WCVideoFrameInfo info;
    if (!layout || wcVideoFrameGetInfo(f, &info))
        return WC_INVALID;
    return layoutFor(&info, format, layout) ? WC_OK : WC_NOT_SUPPORTED;
}
WebPromise wcVideoFrameCopyTo(WCVideoFrame f, WCVideoPixelFormat format) {
    if (!wcVideoFrameAllocationSize(f, format))
        return __web_rejected(WEB_INVALID);
    return __web_ticket(CALL(13, ID(f), format == WC_RGBA ? 4 : 0));
}
WebPromise wcVideoFrameCopyToTexture(WCVideoFrame f, WGPUQueue queue, const WGPUTexelCopyTextureInfo *destination) {
    return __web_ticket(CALL(14, ID(f), 4, ID(queue), ID(destination)));
}
WebPromise wcVideoFrameCopyPlaneToTexture(WCVideoFrame f, uint32_t plane, WGPUQueue queue,
                                          const WGPUTexelCopyTextureInfo *destination) {
    if (plane > 2)
        return __web_rejected(WEB_INVALID);
    return __web_ticket(CALL(14, ID(f), 1 + plane, ID(queue), ID(destination)));
}

WCStatus __wc_probe(const void *data, size_t size, uint32_t info[6]) {
    return -CALL(15, ID(data), size, ID(info));
}
