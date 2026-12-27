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
WCStatus av1Open(const char *url, AV1Reader **reader, WCVideoDecoderConfig *config);
/* Returns 1 for a chunk, 0 at EOF or a negative WCStatus on failure.
   Data stays valid until the next read, seek or close. */
int av1Read(AV1Reader *reader, WCEncodedVideoChunk *chunk);
/* Position the next read at a verified random access point at or before
   timeUs, clamped to the first key. Optionally return its timestamp.
   Reset and configure the decoder, then decode forward to the desired time. */
WCStatus av1Seek(AV1Reader *reader, int64_t timeUs, int64_t *actualUs);
void av1Close(AV1Reader *reader);

#ifdef __cplusplus
}
#endif
#endif
