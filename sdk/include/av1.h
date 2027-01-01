/* Range-based AV1 demux for local cartridge assets. */
#ifndef ZEUS_AV1_H
#define ZEUS_AV1_H
#include <webcodecs.h>
#include <webaudio.h>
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

/* Stream times are in seconds. The returned node is initially paused and
   unconnected. Connect to any Web Audio node, then release with waRelease. */
WebPromise zeusStreamOpen(WAAudioContext context, const char *url, uint32_t audioTrack);
WAAudioNode zeusStreamTake(WebPromise);
bool zeusStreamPlay(WAAudioNode);
void zeusStreamPause(WAAudioNode);
bool zeusStreamSeek(WAAudioNode, double seconds);
void zeusStreamLoop(WAAudioNode, bool enabled);
double zeusStreamPosition(WAAudioNode);
double zeusStreamDuration(WAAudioNode);
typedef enum { ZEUS_STREAM_CLOSED, ZEUS_STREAM_PAUSED, ZEUS_STREAM_PLAYING,
               ZEUS_STREAM_ENDED, ZEUS_STREAM_FAILED } ZeusStreamState;
ZeusStreamState zeusStreamState(WAAudioNode);

/* AV1 with embedded audio and text. Select tracks by zero-based index.
   The movie connects its own stream to the context destination. Call
   Update every animation turn. Close each non-null frame you receive. */
typedef struct ZeusFilm ZeusFilm;
WebPromise zeusFilmOpen(WAAudioContext, const char *url, uint32_t audioTrack);
ZeusFilm *zeusFilmTake(WebPromise);
void zeusFilmPlay(ZeusFilm *);
void zeusFilmPause(ZeusFilm *);
bool zeusFilmSeek(ZeusFilm *, double seconds);
double zeusFilmPosition(const ZeusFilm *);
double zeusFilmDuration(const ZeusFilm *);
void zeusFilmLoop(ZeusFilm *, bool enabled);
bool zeusFilmEnded(const ZeusFilm *);
WCStatus zeusFilmUpdate(ZeusFilm *, WCVideoFrame *out);
const char *zeusFilmLanguage(const ZeusFilm *, bool subtitles, uint32_t track);
bool zeusFilmSelectAudio(ZeusFilm *, uint32_t track);
const char *zeusFilmSubtitle(const ZeusFilm *, uint32_t track);
void zeusFilmClose(ZeusFilm *);

#ifdef __cplusplus
}
#endif
#endif
