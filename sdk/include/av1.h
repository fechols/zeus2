/* Range-based AV1 demux for local cartridge assets. */
#ifndef ZEUS_AV1_H
#define ZEUS_AV1_H
#include <webcodecs.h>
#ifdef __cplusplus
extern "C" {
#endif

typedef struct AV1Reader AV1Reader;
/* Index the first AV1 video track in IVF, WebM or MP4 (including fragmented
   MP4). The reader owns config.codec and the data of the current chunk.
   A single-tile first frame fails with WC_TILES_REQUIRED. */
WebPromise av1Open(const char *url);
AV1Reader *av1TakeReader(WebPromise, WCVideoDecoderConfig *config);
/* One read or seek outstanding per reader. Chunk bytes remain valid
   until the next read, seek or close. A successful empty read is EOF. */
WebPromise av1Read(AV1Reader *reader);
bool av1GetChunk(WebPromise, WCEncodedVideoChunk *chunk);
WebPromise av1Seek(AV1Reader *reader, int64_t timeUs);
WCStatus av1Status(WebPromise);
void av1Close(AV1Reader *reader);

#ifdef __cplusplus
}
#endif
#endif
