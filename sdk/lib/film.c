/* AV1Reader and WebCodecs own all compressed video and decoded surfaces.
   Only one read, a future frame and the bounded decoder queue are needed. */
#include "promise.h"
#include "webaudio_calls.h"
#include <av1.h>
#include <math.h>
#include <stdlib.h>
#include <string.h>
#include <web.h>

static void release_source(uintptr_t h) { waRelease((void *)h); }
WebPromise zeusStreamOpen(WAAudioContext context, const char *url, uint32_t track) {
    WebPromise p = __web_submit(43, (uintptr_t)context, url, track, 0);
    if (p && !p->ready)
        p->drop = release_source;
    return p;
}
WAAudioNode zeusStreamTake(WebPromise p) { return (WAAudioNode)__web_take(p, release_source); }
static uint64_t control(WAAudioNode node, unsigned op, uint64_t arg) {
    uint64_t words[2] = {(uintptr_t)node, arg};
    return __audio_call(op, words, 2);
}
bool zeusStreamPlay(WAAudioNode n) { return control(n, 600, 0); }
void zeusStreamPause(WAAudioNode n) { control(n, 601, 0); }
bool zeusStreamSeek(WAAudioNode n, double seconds) { return control(n, 602, __wa_f64(seconds)); }
void zeusStreamLoop(WAAudioNode n, bool on) { control(n, 603, on); }
double zeusStreamPosition(WAAudioNode n) { return __wa_to_f64(control(n, 604, 0)); }
double zeusStreamDuration(WAAudioNode n) { return __wa_to_f64(control(n, 605, 0)); }
ZeusStreamState zeusStreamState(WAAudioNode n) { return (ZeusStreamState)control(n, 606, 0); }

typedef struct {
    uint64_t start, end;
    char *text;
} Cue;
typedef struct {
    char *language;
    uint32_t count;
    Cue *cues;
} Track;
struct ZeusFilm {
    WAAudioContext ctx;
    WAAudioNode audio;
    AV1Reader *reader;
    WCVideoDecoder decoder;
    WCVideoDecoderConfig config;
    WebPromise opening, tracks, sound, read, seeking, flush;
    WCVideoFrame future;
    Track *track;
    uint32_t sounds, texts, selected;
    char *url;
    bool playing, started, eof, loop, drained, silent_tail;
    double at, since, duration;
};

static void release(WebPromise *p) {
    webPromiseRelease(*p);
    *p = NULL;
}
void zeusFilmClose(ZeusFilm *f) {
    if (!f)
        return;
    release(&f->opening);
    release(&f->tracks);
    release(&f->sound);
    if (f->read == f->seeking)
        f->seeking = NULL;
    release(&f->read);
    release(&f->seeking);
    release(&f->flush);
    if (f->audio)
        waRelease(f->audio);
    if (f->reader)
        av1Close(f->reader);
    if (f->future)
        wcVideoFrameClose(f->future);
    if (f->decoder)
        wcVideoDecoderClose(f->decoder);
    if (f->track)
        for (uint32_t i = 0; i < f->sounds + f->texts; ++i) {
            Track *t = &f->track[i];
            free(t->language);
            if (t->cues)
                for (uint32_t j = 0; j < t->count; ++j)
                    free(t->cues[j].text);
            free(t->cues);
        }
    free(f->track);
    free(f->url);
    free(f);
}
static void drop_film(uintptr_t f) { zeusFilmClose((ZeusFilm *)f); }
typedef struct {
    WebBuffer data;
    size_t at;
} Fields;
static bool field(Fields *s, void *dst, size_t n) {
    if (webBufferRead(s->data, s->at, dst, n) != n)
        return false;
    s->at += n;
    return true;
}
static bool string_field(Fields *s, char **out) {
    uint32_t n;
    if (!field(s, &n, 4) || n > (4u << 20))
        return false;
    *out = calloc(n + 1, 1);
    return *out && field(s, *out, n);
}
static bool unpack(ZeusFilm *f, Fields s) {
    if (!field(&s, &f->sounds, 4) || !field(&s, &f->texts, 4) || f->sounds > 64 || f->texts > 64)
        return false;
    f->track = calloc(f->sounds + f->texts + 1, sizeof(Track));
    if (!f->track)
        return false;
    for (uint32_t i = 0; i < f->sounds + f->texts; ++i) {
        Track *t = &f->track[i];
        if (!string_field(&s, &t->language))
            return false;
        if (i < f->sounds)
            continue;
        if (!field(&s, &t->count, 4) || t->count > 131072)
            return false;
        t->cues = calloc(t->count + 1, sizeof(Cue));
        if (!t->cues)
            return false;
        for (uint32_t j = 0; j < t->count; ++j) {
            Cue *c = &t->cues[j];
            if (!field(&s, &c->start, 8) || !field(&s, &c->end, 8) || !string_field(&s, &c->text))
                return false;
        }
    }
    return true;
}
static bool switch_audio(ZeusFilm *f) {
    WAAudioNode next = zeusStreamTake(f->sound);
    release(&f->sound);
    if (!next)
        return false;
    if (f->audio) {
        double at = zeusFilmPosition(f);
        if (!zeusStreamSeek(next, at)) {
            waRelease(next);
            return false;
        }
        waRelease(f->audio);
    }
    f->audio = next;
    f->silent_tail = false;
    waAudioNodeConnect(next, waBaseAudioContextGetDestination(f->ctx), 0, 0);
    if (f->started && f->playing)
        zeusStreamPlay(next);
    return true;
}
static bool poll_open(WebPromise p) {
    ZeusFilm *f = (ZeusFilm *)(uintptr_t)p->id;
    if (!f->reader) {
        if (webPromiseGetState(f->opening) == WEB_PENDING || webPromiseGetState(f->tracks) == WEB_PENDING)
            return false;
        f->reader = av1TakeReader(f->opening, &f->config);
        release(&f->opening);
        WebBuffer data = webPromiseTakeBuffer(f->tracks);
        release(&f->tracks);
        bool ok = f->reader && data && unpack(f, (Fields){data, 0});
        webBufferRelease(data);
        if (!ok || !(f->decoder = wcVideoDecoderCreateQueued()) ||
            wcVideoDecoderConfigure(f->decoder, &f->config) != WC_OK)
            goto bad;
        if (f->sounds && !(f->sound = zeusStreamOpen(f->ctx, f->url, f->selected)))
            goto bad;
    }
    if (f->sound) {
        if (webPromiseGetState(f->sound) == WEB_PENDING)
            return false;
        if (!switch_audio(f))
            goto bad;
    }
    __web_resolve(p, WEB_OK, (uintptr_t)f, drop_film);
    return true;
bad:
    zeusFilmClose(f);
    __web_resolve(p, WEB_ENCODING, 0, NULL);
    return true;
}
WebPromise zeusFilmOpen(WAAudioContext ctx, const char *url, uint32_t track) {
    if (!url)
        return __web_rejected(WEB_INVALID);
    WebPromise p = __web_new(poll_open);
    if (!p)
        return NULL;
    ZeusFilm *f = calloc(1, sizeof *f);
    if (!f || !(f->url = malloc(strlen(url) + 1)) || !(f->opening = av1Open(url)) ||
        !(f->tracks = __web_submit(44, 0, url, 0, 0))) {
        zeusFilmClose(f);
        __web_resolve(p, WEB_QUOTA, 0, NULL);
        return p;
    }
    strcpy(f->url, url);
    f->ctx = ctx;
    f->selected = track;
    p->id = (uintptr_t)f;
    return p;
}
ZeusFilm *zeusFilmTake(WebPromise p) { return (ZeusFilm *)__web_take(p, drop_film); }
double zeusFilmPosition(const ZeusFilm *f) {
    if (f->audio && !f->silent_tail)
        return zeusStreamPosition(f->audio);
    return f->at + (f->playing && f->started ? (performanceNow() - f->since) / 1000. : 0.);
}
double zeusFilmDuration(const ZeusFilm *f) {
    return f->audio ? fmax(zeusStreamDuration(f->audio), f->duration) : f->duration;
}
void zeusFilmPlay(ZeusFilm *f) {
    if (f->playing)
        return;
    f->playing = true;
    f->since = performanceNow();
    if (f->started && f->audio && !f->silent_tail)
        zeusStreamPlay(f->audio);
}
void zeusFilmPause(ZeusFilm *f) {
    f->at = zeusFilmPosition(f);
    f->playing = false;
    if (f->audio)
        zeusStreamPause(f->audio);
}
void zeusFilmLoop(ZeusFilm *f, bool on) { f->loop = on; }
bool zeusFilmEnded(const ZeusFilm *f) {
    return f->drained && !f->future && (!f->audio || zeusStreamState(f->audio) == ZEUS_STREAM_ENDED);
}
bool zeusFilmSelectAudio(ZeusFilm *f, uint32_t n) {
    if (f->sound || n >= f->sounds)
        return false;
    f->sound = zeusStreamOpen(f->ctx, f->url, n);
    return f->sound != NULL;
}
const char *zeusFilmLanguage(const ZeusFilm *f, bool text, uint32_t n) {
    return n < (text ? f->texts : f->sounds) ? f->track[(text ? f->sounds : 0) + n].language : NULL;
}
const char *zeusFilmSubtitle(const ZeusFilm *f, uint32_t n) {
    if (n >= f->texts)
        return NULL;
    const Track *track = &f->track[f->sounds + n];
    double time = zeusFilmPosition(f) * 1e6;
    for (uint32_t i = 0; i < track->count && track->cues[i].start <= time; ++i)
        if (time < track->cues[i].end)
            return track->cues[i].text;
    return NULL;
}
bool zeusFilmSeek(ZeusFilm *f, double t) {
    if (!isfinite(t) || t < 0 || t > 86400 || f->seeking || (f->audio && !zeusStreamSeek(f->audio, t)))
        return false;
    if (f->audio)
        zeusStreamPause(f->audio);
    f->at = t;
    f->started = f->eof = f->drained = f->silent_tail = false;
    if (f->future) {
        wcVideoFrameClose(f->future);
        f->future = NULL;
    }
    release(&f->flush);
    if (wcVideoDecoderReset(f->decoder) != WC_OK)
        return false;
    /* A pending read owns the AV1 reader until it settles. */
    f->seeking = f->read ? f->read : av1Seek(f->reader, (int64_t)(t * 1e6));
    return f->seeking != NULL;
}
WCStatus zeusFilmUpdate(ZeusFilm *f, WCVideoFrame *out) {
    if (!f || !out)
        return WC_INVALID;
    *out = NULL;
    if (f->sound && webPromiseGetState(f->sound) != WEB_PENDING && !switch_audio(f))
        return WC_ENCODING_ERROR;
    if (f->audio && zeusStreamState(f->audio) == ZEUS_STREAM_FAILED)
        return WC_ENCODING_ERROR;
    if (f->seeking) {
        if (webPromiseGetState(f->seeking) == WEB_PENDING)
            return WC_OK;
        if (f->read) {
            release(&f->read);
            f->seeking = av1Seek(f->reader, (int64_t)(f->at * 1e6));
            return f->seeking ? WC_OK : WC_QUOTA_EXCEEDED;
        }
        WCStatus s = av1Status(f->seeking);
        release(&f->seeking);
        if (s != WC_OK)
            return s;
        if ((s = wcVideoDecoderConfigure(f->decoder, &f->config)) != WC_OK)
            return s;
    }
    if (f->read && webPromiseGetState(f->read) != WEB_PENDING) {
        WCStatus s = av1Status(f->read);
        if (s != WC_OK)
            return s;
        WCEncodedVideoChunk c;
        if (av1GetChunk(f->read, &c)) {
            s = wcVideoDecoderDecode(f->decoder, &c);
            if (s != WC_BUSY && s != WC_OK)
                return s;
            if (s == WC_OK)
                f->duration = (c.timestamp + (c.duration > 0 ? c.duration : 0)) / 1e6;
        } else {
            f->eof = true;
            if (!(f->flush = wcVideoDecoderFlush(f->decoder)))
                return WC_QUOTA_EXCEEDED;
        }
        if (s != WC_BUSY)
            release(&f->read);
    }
    if (f->flush && webPromiseGetState(f->flush) == WEB_REJECTED)
        return WC_ENCODING_ERROR;
    if (!f->read && !f->eof && wcVideoDecoderGetDecodeQueueSize(f->decoder) < 6)
        if (!(f->read = av1Read(f->reader)))
            return WC_QUOTA_EXCEEDED;
    for (;;) {
        if (!f->future) {
            WCStatus s = wcVideoDecoderNextFrame(f->decoder, &f->future);
            if (s != WC_OK)
                return s;
            if (!f->future) {
                f->drained = f->flush && webPromiseGetState(f->flush) == WEB_FULFILLED;
                break;
            }
        }
        if (!f->started && f->playing) {
            f->started = true;
            f->since = performanceNow();
            if (f->audio)
                zeusStreamPlay(f->audio);
        }
        WCVideoFrameInfo info;
        WCStatus s = wcVideoFrameGetInfo(f->future, &info);
        if (s != WC_OK)
            return s;
        // Keep presenting at the video rate if a language track ends early.
        if (f->audio && !f->silent_tail && zeusStreamState(f->audio) == ZEUS_STREAM_ENDED) {
            f->at = zeusStreamPosition(f->audio);
            f->since = performanceNow();
            f->silent_tail = true;
        }
        if (info.timestamp > zeusFilmPosition(f) * 1e6 + 1000)
            break;
        if (*out)
            wcVideoFrameClose(*out);
        *out = f->future;
        f->future = NULL;
    }
    if (f->loop && f->playing && zeusFilmEnded(f))
        zeusFilmSeek(f, 0);
    return WC_OK;
}
