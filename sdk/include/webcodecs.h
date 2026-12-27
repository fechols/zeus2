/* W3C WebCodecs video decoding for Zeus. Use on the main thread of
 * the creating rank. All times are microseconds. No JavaScript required. */
#ifndef ZEUS_WEBCODECS_H
#define ZEUS_WEBCODECS_H
#include <stdint.h>
#include <webpromise.h>
#include <stdbool.h>
#include <stddef.h>
#include <webgpu/webgpu.h>
#ifdef __cplusplus
extern "C" {
#endif

typedef struct WCVideoDecoderImpl *WCVideoDecoder;
typedef struct WCVideoFrameImpl *WCVideoFrame;

typedef enum {
    WC_OK, WC_INVALID, WC_INVALID_STATE, WC_NOT_SUPPORTED, WC_DATA_ERROR,
    WC_BUSY, WC_QUOTA_EXCEEDED, WC_ENCODING_ERROR, WC_ABORTED,
    WC_TILES_REQUIRED /* Every coded frame needs at least two AV1 tiles. */
} WCStatus;
typedef enum { WC_UNCONFIGURED, WC_CONFIGURED, WC_CLOSED } WCCodecState;
typedef enum { WC_DELTA, WC_KEY } WCEncodedVideoChunkType;
typedef enum { WC_NATIVE, WC_I400, WC_I420, WC_I422, WC_I444, WC_RGBA } WCVideoPixelFormat;

typedef struct {
    const char *codec; /* av01.P.LLT.08 with optional complete color suffix */
    uint32_t codedWidth, codedHeight; /* zero together when unknown */
    uint32_t rotation; /* clockwise, multiple of 90 in [0,270] */
    bool flip, optimizeForLatency; /* true disables parallel decoding across frames */
    /* Optional CICP defaults. Zero means unspecified, matrix is encoded
       as its CICP value plus one to distinguish GBR (identity) from absence. */
    uint8_t primaries, transfer, matrixPlusOne, range; /* 1 limited, 2 full */
    /* Primaries, transfer and matrix apply where the stream leaves them
       unspecified. A nonzero range replaces the stream's. The range digit
       of a long codec string is checked and otherwise ignored. */
    uint8_t maxDecodeThreads; /* Zeus hint, 0 automatic or 1 through 4 */
} WCVideoDecoderConfig;

typedef struct {
    WCEncodedVideoChunkType type;
    int64_t timestamp, duration; /* -1 duration means unknown */
    const void *data;
    size_t byteLength;
} WCEncodedVideoChunk;

typedef struct {
    int64_t timestamp, duration;
    uint32_t codedWidth, codedHeight, displayWidth, displayHeight;
    WCVideoPixelFormat format;
    uint32_t rotation, flip;
    uint32_t primaries, transfer, matrix, fullRange, chromaSamplePosition;
} WCVideoFrameInfo;
typedef struct { uint32_t offset, stride; } WCPlaneLayout;

typedef void (*WCOutputCallback)(WCVideoFrame frame, void *userdata);
typedef void (*WCStatusCallback)(WCStatus status, void *userdata);
typedef void (*WCDequeueCallback)(void *userdata);
typedef struct {
    WCOutputCallback output;
    WCStatusCallback error;
    WCDequeueCallback ondequeue; /* optional, coalesced */
    void *userdata;
} WCVideoDecoderInit;

/* Callbacks run before animation callbacks, after main returns. Output hands
   one owned frame to the game. The error callback closes the decoder. */
WCVideoDecoder wcVideoDecoderCreate(const WCVideoDecoderInit *init);
/* Queued decoders share one FIFO between polling and awaiting. A successful
   wait with no frame is the end of flushed output. Reset cancels old waits.
   DecodeReady is advisory. Another caller may take the available slot. */
WCVideoDecoder wcVideoDecoderCreateQueued(void);
WCStatus wcVideoDecoderNextFrame(WCVideoDecoder, WCVideoFrame *out);
WebPromise wcVideoDecoderNextFrameAsync(WCVideoDecoder);
WCVideoFrame webPromiseTakeVideoFrame(WebPromise);
WebPromise wcVideoDecoderDecodeReady(WCVideoDecoder);
WebPromise wcVideoDecoderIsConfigSupported(const WCVideoDecoderConfig *config);
WCStatus wcVideoDecoderConfigure(WCVideoDecoder decoder, const WCVideoDecoderConfig *config);
WCCodecState wcVideoDecoderGetState(WCVideoDecoder decoder);
uint32_t wcVideoDecoderGetDecodeQueueSize(WCVideoDecoder decoder);
/* Copies one temporal unit. WC_BUSY leaves the chunk with the caller to retry. */
WCStatus wcVideoDecoderDecode(WCVideoDecoder decoder, const WCEncodedVideoChunk *chunk);
/* Completion follows all prior output. Send a key chunk after flush.
   Reset/close cancel outstanding completions with WEB_ABORTED on a later turn. */
WebPromise wcVideoDecoderFlush(WCVideoDecoder decoder);
WCStatus wcVideoDecoderReset(WCVideoDecoder decoder);
void wcVideoDecoderClose(WCVideoDecoder decoder);

WCStatus wcVideoFrameGetInfo(WCVideoFrame frame, WCVideoFrameInfo *info);
WCVideoFrame wcVideoFrameClone(WCVideoFrame frame);
void wcVideoFrameClose(WCVideoFrame frame);
/* WC_NATIVE or the frame's own format: tightly packed Y, U, V (only Y for
   I400). WC_RGBA: opaque RGBA8. Optional layout receives three records. */
size_t wcVideoFrameAllocationSize(WCVideoFrame frame, WCVideoPixelFormat format);
/* Fulfilled result is an immutable WebBuffer. */
WebPromise wcVideoFrameCopyTo(WCVideoFrame frame, WCVideoPixelFormat format);
WCStatus wcVideoFrameLayout(WCVideoFrame frame, WCVideoPixelFormat format, WCPlaneLayout layout[3]);
/* Zeus extensions: full-frame write at destination origin. COPY_DST usage,
   RGBA8Unorm or RGBA8UnormSrgb for color, R8Unorm for plane 0, 1 or 2. */
WebPromise wcVideoFrameCopyToTexture(WCVideoFrame frame, WGPUQueue queue,
                                   const WGPUTexelCopyTextureInfo *destination);
WebPromise wcVideoFrameCopyPlaneToTexture(WCVideoFrame frame, uint32_t plane, WGPUQueue queue,
                                        const WGPUTexelCopyTextureInfo *destination);

#ifdef __cplusplus
}
#endif
#endif
