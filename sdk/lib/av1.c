#include <av1.h>
#include <web.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "promise.h"
#include <pthread.h>
#include <stdatomic.h>
extern bool __wc_supported(const WCVideoDecoderConfig *);
__attribute__((import_module("web.v2"),import_name("demux")))
extern int64_t range(const char *,size_t,uint64_t,void *,size_t);
extern WCStatus __wc_probe(const void *, size_t, uint32_t info[6]);

/* All offsets are absolute, all ends exclusive. One cache window per MP4
   sample table read in step makes each of them sequential I/O. Skip media
   payloads when indexing a movie. */
enum { MAX_SAMPLES = 1 << 20, MAX_UNIT = 64 << 20, MAX_PRIVATE = 1 << 16,
       WINDOWS = 6, WINDOW = 16384 };
typedef struct {
    uint64_t start;
    size_t buffered;
    uint32_t used;
    uint8_t data[WINDOW];
} Window;
typedef struct {
    uint64_t offset;
    int64_t pts, duration;
    uint32_t size;
    bool key;
} Sample;
struct AV1Reader {
    char *url;
    uint64_t length;
    Window cache[WINDOWS];
    uint32_t clock;
    Sample *samples;
    size_t count, next, capacity;
    uint8_t *packet, *extra;
    size_t space, extraSize;
    char codec[24];
    WCVideoDecoderConfig config;
    WCStatus error;
    bool busy, closed;
    unsigned refs;
};
typedef AV1Reader Reader;
typedef struct { uint64_t at, end; } Span;

static bool fail(Reader *r, WCStatus error) {
    if (!r->error) r->error = error;
    return false;
}
static bool copy(Reader *r, uint64_t pos, void *dst, size_t n) {
    if (pos > r->length || n > r->length - pos) return fail(r, WC_DATA_ERROR);
    if (n > WINDOW)
        return range(r->url,strlen(r->url),pos, dst, n) == n || fail(r, WC_DATA_ERROR);
    Window *w = NULL, *oldest = r->cache;
    for (Window *c = r->cache; c < r->cache + WINDOWS; c++) {
        if (pos >= c->start && pos + n <= c->start + c->buffered) w = c;
        if (c->used < oldest->used) oldest = c;
    }
    if (!w) {
        w = oldest;
        w->buffered = 0;
        int64_t got = range(r->url,strlen(r->url),pos, w->data, WINDOW);
        if (got < (int64_t)n) return fail(r, WC_DATA_ERROR);
        w->start = pos;
        w->buffered = (size_t)got;
    }
    w->used = ++r->clock;
    memcpy(dst, w->data + (size_t)(pos - w->start), n);
    return true;
}
static bool skip(Reader *r, Span *s, uint64_t n) {
    if (n > s->end - s->at) return fail(r, WC_DATA_ERROR);
    s->at += n;
    return true;
}
static uint64_t number(Reader *r, Span *s, unsigned n, bool little) {
    uint8_t b[8];
    if (n > 8 || !skip(r, s, n) || !copy(r, s->at - n, b, n)) return 0;
    uint64_t value = 0;
    for (unsigned i = 0; i < n; i++)
        value = value * 256 + b[little ? n - i - 1 : i];
    return value;
}
static uint32_t u32(Reader *r, Span *s) { return (uint32_t)number(r, s, 4, false); }
static int64_t scale(Reader *r, int64_t ticks, uint64_t mult, uint64_t div) {
    if (!div) return fail(r, WC_DATA_ERROR);
    __int128 v = (__int128)ticks * mult / div;
    if (v < INT64_MIN || v > INT64_MAX) return fail(r, WC_DATA_ERROR);
    return (int64_t)v;
}
static bool add(Reader *r, uint64_t at, uint64_t size, int64_t pts, int64_t duration, bool key) {
    if (r->error || !size || size > MAX_UNIT || at > r->length || size > r->length - at)
        return fail(r, WC_DATA_ERROR);
    if (r->count == r->capacity) {
        if (r->count == MAX_SAMPLES) return fail(r, WC_QUOTA_EXCEEDED);
        size_t cap = r->capacity ? 2 * r->capacity : 128;
        Sample *samples = realloc(r->samples, cap * sizeof(Sample));
        if (!samples) return fail(r, WC_QUOTA_EXCEEDED);
        r->samples = samples;
        r->capacity = cap;
    }
    r->samples[r->count++] = (Sample){at, pts, duration, (uint32_t)size, key};
    return true;
}

/* AV1CodecConfigurationRecord in either av1C or WebM CodecPrivate. */
static bool privateData(Reader *r, Span s) {
    uint32_t header = u32(r, &s);
    if (r->error || (header >> 24) != 0x81 || s.end - s.at > MAX_PRIVATE || r->extra)
        return fail(r, WC_DATA_ERROR);
    if (header & 0x6000) return fail(r, WC_NOT_SUPPORTED); /* high_bitdepth, twelve_bit */
    if (s.at == s.end) return true;
    r->extraSize = (size_t)(s.end - s.at);
    r->extra = malloc(r->extraSize);
    return r->extra ? copy(r, s.at, r->extra, r->extraSize) : fail(r, WC_QUOTA_EXCEEDED);
}

/* Normalise the last size-less OBU allowed in a container sample. Insert
   configOBUs only where a sync sample lacks an in-band sequence header. */
static WCStatus packet(Reader *r, Sample *sample, WCEncodedVideoChunk *chunk, uint32_t info[6]) {
    size_t size = sample->size, need = size + r->extraSize + 4;
    if (r->space < need) {
        uint8_t *p = realloc(r->packet, need);
        if (!p) return WC_QUOTA_EXCEEDED;
        r->packet = p;
        r->space = need;
    }
    uint8_t *p = r->packet;
    if (!copy(r, sample->offset, p, size)) return WC_DATA_ERROR;
    bool sequence = false;
    size_t delimiter = 0;
    for (size_t i = 0; i < size;) {
        size_t start = i;
        unsigned h = p[i++];
        if (h & 0x81) return WC_DATA_ERROR;
        if (h & 4) i++;
        if (i > size) return WC_DATA_ERROR;
        if (!(h & 2)) {
            uint8_t length[4];
            size_t n = 0, left = size - i;
            do {
                length[n++] = (left & 127) | (left > 127 ? 128 : 0);
                left >>= 7;
            } while (left);
            p[start] |= 2;
            memmove(p + i + n, p + i, size - i);
            memcpy(p + i, length, n);
            size += n;
        }
        uint64_t n = 0;
        for (unsigned shift = 0;; shift += 7) {
            if (i == size || shift >= 56) return WC_DATA_ERROR;
            unsigned b = p[i++];
            n |= (uint64_t)(b & 127) << shift;
            if (b < 128) break;
        }
        if (n > size - i) return WC_DATA_ERROR;
        i += (size_t)n;
        if (h >> 3 == 1) sequence = true;
        if (!start && h >> 3 == 2) delimiter = i;
    }
    if (sample->key && !sequence && r->extraSize) {
        memmove(p + delimiter + r->extraSize, p + delimiter, size - delimiter);
        memcpy(p + delimiter, r->extra, r->extraSize);
        size += r->extraSize;
        sequence = true;
    }
    if (size > MAX_UNIT) return WC_QUOTA_EXCEEDED;
    bool key = false;
    if (sequence) {
        WCStatus status = __wc_probe(p, size, info);
        if (status != WC_OK && status != WC_DATA_ERROR) return status;
        key = status == WC_OK;
    }
    sample->key = key;
    *chunk = (WCEncodedVideoChunk){key ? WC_KEY : WC_DELTA, sample->pts, sample->duration, p, size};
    return WC_OK;
}

static bool ivf(Reader *r) {
    Span s = {4, r->length};
    if (number(r, &s, 2, true)) return false;
    unsigned header = number(r, &s, 2, true);
    if (header < 32 || header > r->length || u32(r, &s) != 0x41563031) return false;
    skip(r, &s, 4);
    uint64_t rate = number(r, &s, 4, true), step = number(r, &s, 4, true);
    if (!rate || !step) return false;
    s.at = header;
    while (s.at < s.end) {
        uint64_t size = number(r, &s, 4, true), ticks = number(r, &s, 8, true);
        if (ticks > INT64_MAX) return false;
        int64_t pts = scale(r, ticks, step * 1000000, rate);
        /* IVF has no sync flags. Look past an optional temporal delimiter
           for a sequence or metadata OBU, then verify candidates on demand. */
        uint8_t b[3];
        if (size < 3 || !copy(r, s.at, b, 3)) return false;
        unsigned type = (b[0] == 0x12 && !b[1] ? b[2] : b[0]) >> 3;
        if (r->count && pts > r->samples[r->count - 1].pts)
            r->samples[r->count - 1].duration = pts - r->samples[r->count - 1].pts;
        if (!add(r, s.at, size, pts, scale(r, 1, step * 1000000, rate), type != 3 && type != 6)
            || !skip(r, &s, size)) return false;
    }
    return true;
}

/* WebM. Unknown-size segments and clusters are common in streamed files. */
static uint64_t vint(Reader *r, Span *s, bool id) {
    uint64_t v = number(r, s, 1, false);
    if (!v) return fail(r, WC_DATA_ERROR);
    unsigned n = 0;
    while (!(v & (128 >> n))) n++;
    if (id && n > 3) return fail(r, WC_DATA_ERROR);
    if (!id) v &= (128 >> n) - 1;
    v = (v << (8 * n)) | number(r, s, n, false);
    if (!id && v == (UINT64_C(1) << (7 * (n + 1))) - 1) return UINT64_MAX;
    return v;
}
static uint32_t element(Reader *r, Span *s, Span *body) {
    if (s->at == s->end || r->error) return 0;
    uint32_t id = (uint32_t)vint(r, s, true);
    uint64_t n = vint(r, s, false);
    if (n == UINT64_MAX && (id == 0x18538067 || id == 0x1f43b675)) n = s->end - s->at;
    if (r->error || !skip(r, s, n)) return 0;
    *body = (Span){s->at - n, s->at};
    return id;
}
static uint64_t value(Reader *r, Span s) {
    if (s.end - s.at > 8) return fail(r, WC_DATA_ERROR);
    return number(r, &s, (unsigned)(s.end - s.at), false);
}
typedef struct { uint64_t track, tick, duration; } WebM;

static bool webmTrack(Reader *r, Span entry, WebM *m) {
    Span data = {0}, video = {0}, s;
    bool av1 = false, encrypted = false;
    uint64_t track = 0, duration = 0;
    uint32_t id;
    while ((id = element(r, &entry, &s))) {
        switch (id) {
        case 0xd7: track = value(r, s); break;
        case 0x23e383: duration = value(r, s); break;
        case 0x86: av1 = s.end - s.at == 5 && value(r, s) == UINT64_C(0x565f415631); break;
        case 0x63a2: data = s; break;
        case 0xe0: video = s; break;
        case 0x6d80: encrypted = true; break;
        }
    }
    if (!av1 || !track || !video.end) return true;
    if (encrypted) return fail(r, WC_NOT_SUPPORTED);
    if (data.end && !privateData(r, data)) return false;
    m->track = track;
    m->duration = duration;
    while ((id = element(r, &video, &s))) {
        if (id != 0x55b0) continue;
        Span c;
        while ((id = element(r, &s, &c))) {
            if (id < 0x55b1 || id > 0x55bb) continue;
            uint64_t v = value(r, c);
            if (v >= 255) return fail(r, WC_NOT_SUPPORTED);
            if (id == 0x55b2 && v && v != 8) return fail(r, WC_NOT_SUPPORTED);
            if (id == 0x55b1) r->config.matrixPlusOne = v + 1;
            if (id == 0x55b9 && v <= 2) r->config.range = v;
            if (id == 0x55ba) r->config.transfer = v;
            if (id == 0x55bb) r->config.primaries = v;
        }
    }
    return !r->error;
}

static bool cluster(Reader *r, Span *segment, Span group, WebM m) {
    uint64_t base = 0;
    while (group.at < group.end && !r->error) {
        uint64_t before = group.at;
        Span block;
        uint32_t id = element(r, &group, &block);
        if (id == 0x1f43b675 || id == 0x1c53bb6b) {
            segment->at = before;
            break;
        }
        if (id == 0xe7) {
            base = value(r, block);
            if (base > INT64_MAX - 32768) return false;
            continue;
        }
        bool key = true;
        int64_t duration = m.duration ? (int64_t)(m.duration / 1000) : -1;
        if (id == 0xa0) {
            Span fields = block, v;
            uint32_t field;
            block = (Span){0};
            while ((field = element(r, &fields, &v))) {
                if (field == 0xa1) block = v;
                if (field == 0xfb) key = false;
                if (field == 0x9b) {
                    uint64_t ticks = value(r, v);
                    if (ticks > INT64_MAX) return false;
                    duration = scale(r, ticks, m.tick, 1000);
                }
            }
        } else if (id != 0xa3) continue;
        if (vint(r, &block, false) != m.track) continue;
        int16_t relative = (int16_t)number(r, &block, 2, false);
        unsigned flags = number(r, &block, 1, false);
        if (flags & 6) return fail(r, WC_NOT_SUPPORTED); /* laced video */
        if (id == 0xa3) key = flags & 128;
        int64_t pts = scale(r, (int64_t)base + relative, m.tick, 1000);
        if (!add(r, block.at, block.end - block.at, pts, duration, key)) return false;
    }
    return !r->error;
}
static bool webm(Reader *r) {
    Span file = {0, r->length}, segment = {0}, s, t;
    uint32_t id;
    while ((id = element(r, &file, &segment)) && id != 0x18538067) {}
    if (!id) return false;
    WebM m = {.tick = 1000000};
    Span meta = segment;
    while ((id = element(r, &meta, &s))) {
        uint32_t field;
        if (id == 0x1549a966) {
            while ((field = element(r, &s, &t)))
                if (field == 0x2ad7b1) m.tick = value(r, t);
        } else if (id == 0x1654ae6b) {
            while (!m.track && (field = element(r, &s, &t)))
                if (field == 0xae && !webmTrack(r, t, &m)) return false;
        } else if (id == 0x1f43b675 && m.track) break;
    }
    if (!m.tick || !m.track) return false;
    while ((id = element(r, &segment, &s)))
        if (id == 0x1f43b675 && !cluster(r, &segment, s, m)) return false;
    return !r->error;
}

/* ISO BMFF. Keep cursors into the tables instead of copying the moov. */
#define TAG(t) ((uint32_t)t[0] << 24 | (uint32_t)t[1] << 16 | (uint32_t)t[2] << 8 | t[3])
static uint32_t box(Reader *r, Span *s, Span *body) {
    if (s->at == s->end || r->error) return 0;
    uint64_t start = s->at, n = u32(r, s);
    uint32_t id = u32(r, s);
    if (n == 1) n = number(r, s, 8, false);
    else if (!n) n = s->end - start;
    if (r->error || n < s->at - start || n > s->end - start || !id)
        return fail(r, WC_DATA_ERROR);
    *body = (Span){s->at, start + n};
    s->at = body->end;
    return id;
}
static Span find(Reader *r, Span s, uint32_t tag) {
    Span body;
    uint32_t id;
    while ((id = box(r, &s, &body))) if (id == tag) return body;
    return (Span){0};
}
static uint32_t headerField(Reader *r, Span s) {
    unsigned version = u32(r, &s) >> 24;
    if (version > 1 || !skip(r, &s, version ? 16 : 8)) return 0;
    return u32(r, &s);
}
typedef struct { uint32_t duration, size, flags; } Defaults;
typedef struct {
    uint32_t track, scale, description;
    uint64_t time;
    int64_t shift;
    Defaults defaults;
} MP4;
static bool mp4Sample(Reader *r, MP4 *m, uint64_t at, Defaults d, int64_t offset, bool key) {
    if (m->time > INT64_MAX - (int64_t)UINT32_MAX) return false;
    int64_t pts = scale(r, (int64_t)m->time + offset, 1000000, m->scale);
    if (__builtin_add_overflow(pts, m->shift, &pts)) return false;
    m->time += d.duration;
    int64_t duration = d.duration ? scale(r, d.duration, 1000000, m->scale) : -1;
    return add(r, at, d.size, pts, duration, key);
}
typedef struct { Span table; uint32_t entries, remaining, value; } Run;
static Run runTable(Reader *r, Span s) {
    skip(r, &s, 4);
    unsigned count = u32(r, &s);
    return (Run){s, count, 0, 0};
}
static uint32_t nextValue(Reader *r, Run *run) {
    if (!run->remaining) {
        if (!run->entries) return fail(r, WC_DATA_ERROR);
        run->entries--;
        run->remaining = u32(r, &run->table);
        run->value = u32(r, &run->table);
        if (!run->remaining) return fail(r, WC_DATA_ERROR);
    }
    run->remaining--;
    return run->value;
}
static bool samples(Reader *r, Span table, MP4 *m) {
    Span sizes = find(r, table, TAG("stsz"));
    if (!sizes.end) return true; /* fragment-only track */
    skip(r, &sizes, 4);
    uint32_t fixed = u32(r, &sizes), count = u32(r, &sizes);
    if (!count) return !r->error;
    if (count > MAX_SAMPLES) return fail(r, WC_QUOTA_EXCEEDED);
    Span offsets = find(r, table, TAG("co64"));
    unsigned width = offsets.end ? 8 : 4;
    if (!offsets.end) offsets = find(r, table, TAG("stco"));
    skip(r, &offsets, 4);
    uint32_t chunks = u32(r, &offsets);
    Span sc = find(r, table, TAG("stsc"));
    skip(r, &sc, 4);
    uint32_t changes = u32(r, &sc), next = u32(r, &sc), per = 0;
    if (chunks > count || !changes || next != 1) return false;
    Run durations = runTable(r, find(r, table, TAG("stts")));
    Span composition = find(r, table, TAG("ctts"));
    bool signedTime = false;
    Run times = {0};
    if (composition.end) {
        times = runTable(r, composition);
        signedTime = (u32(r, &composition) >> 24) == 1;
    }
    Span sync = find(r, table, TAG("stss"));
    uint32_t keys = 0, key = 0;
    if (sync.end) {
        skip(r, &sync, 4);
        keys = u32(r, &sync);
        if (keys) key = u32(r, &sync);
    }
    for (unsigned chunk = 1; chunk <= chunks; chunk++) {
        if (chunk == next) {
            per = u32(r, &sc);
            if (!per || u32(r, &sc) != m->description) return false;
            next = --changes ? u32(r, &sc) : UINT32_MAX;
            if (next <= chunk) return false;
        }
        uint64_t at = number(r, &offsets, width, false);
        if (per > count - r->count) return false;
        for (unsigned i = 0; i < per; i++) {
            Defaults d = {nextValue(r, &durations), fixed ? fixed : u32(r, &sizes), 0};
            int64_t offset = composition.end ? nextValue(r, &times) : 0;
            if (signedTime) offset = (int32_t)offset;
            bool isKey = !sync.end || r->count + 1 == key;
            if (!mp4Sample(r, m, at, d, offset, isKey)) return false;
            if (sync.end && isKey && --keys) key = u32(r, &sync);
            at += d.size;
        }
    }
    return count == r->count;
}

static bool mp4Track(Reader *r, Span movie, Span track, MP4 *m) {
    Span media = find(r, track, TAG("mdia"));
    Span table = find(r, find(r, media, TAG("minf")), TAG("stbl"));
    Span entries = find(r, table, TAG("stsd"));
    if (!entries.end) return true;
    skip(r, &entries, 4);
    uint32_t count = u32(r, &entries);
    for (uint32_t i = 0; i < count; i++) {
        Span sample;
        uint32_t type = box(r, &entries, &sample);
        if (!type) return false;
        if (type != TAG("av01")) continue;
        if (!skip(r, &sample, 78) || !privateData(r, find(r, sample, TAG("av1C")))) return false;
        Span color = find(r, sample, TAG("colr"));
        if (color.end && u32(r, &color) == TAG("nclx")) {
            uint32_t p = number(r, &color, 2, false), t = number(r, &color, 2, false);
            uint32_t matrix = number(r, &color, 2, false);
            if (p > 255 || t > 255 || matrix >= 255) return fail(r, WC_NOT_SUPPORTED);
            r->config.primaries = p;
            r->config.transfer = t;
            r->config.matrixPlusOne = matrix + 1;
            r->config.range = 1 + (number(r, &color, 1, false) >> 7);
        }
        m->description = i + 1;
        m->track = headerField(r, find(r, track, TAG("tkhd")));
        m->scale = headerField(r, find(r, media, TAG("mdhd")));
        if (!m->track || !m->scale) return false;
        /* Usual single media edit, optionally preceded by empty time. */
        Span edit = find(r, find(r, track, TAG("edts")), TAG("elst"));
        if (edit.end) {
            unsigned width = (u32(r, &edit) >> 24) ? 8 : 4;
            unsigned edits = u32(r, &edit);
            if (edits > 2) return fail(r, WC_NOT_SUPPORTED);
            for (unsigned j = 0; j < edits; j++) {
                uint64_t length = number(r, &edit, width, false);
                int64_t start = number(r, &edit, width, false);
                if (width == 4) start = (int32_t)start;
                if (u32(r, &edit) != 0x10000 || start < -1 || length > INT64_MAX ||
                    (start == -1) != (j + 1 < edits)) return fail(r, WC_NOT_SUPPORTED);
                if (start == -1) {
                    uint32_t rate = headerField(r, find(r, movie, TAG("mvhd")));
                    m->shift = scale(r, length, 1000000, rate);
                } else m->shift -= scale(r, start, 1000000, m->scale);
            }
        }
        return samples(r, table, m);
    }
    return true;
}

static bool fragment(Reader *r, Span traf, uint64_t moof, uint64_t *end, MP4 *m) {
    Span head = find(r, traf, TAG("tfhd"));
    uint32_t flags = u32(r, &head);
    if (u32(r, &head) != m->track) {
        /* Unknown data length: next traf must specify its own base. */
        *end = UINT64_MAX;
        return !r->error;
    }
    uint64_t base = flags & 1 ? number(r, &head, 8, false) : (flags & 0x20000 ? moof : *end);
    if (base > r->length) return false;
    if ((flags & 2) && u32(r, &head) != m->description) return fail(r, WC_NOT_SUPPORTED);
    Defaults def = m->defaults;
    if (flags & 8) def.duration = u32(r, &head);
    if (flags & 16) def.size = u32(r, &head);
    if (flags & 32) def.flags = u32(r, &head);
    Span decode = find(r, traf, TAG("tfdt"));
    if (decode.end) {
        unsigned width = (u32(r, &decode) >> 24) ? 8 : 4;
        m->time = number(r, &decode, width, false);
    }
    uint64_t at = base;
    Span run;
    uint32_t id;
    while ((id = box(r, &traf, &run))) {
        if (id != TAG("trun")) continue;
        uint32_t f = u32(r, &run), count = u32(r, &run);
        if (count > MAX_SAMPLES - r->count) return fail(r, WC_QUOTA_EXCEEDED);
        if (f & 1) {
            int32_t delta = (int32_t)u32(r, &run);
            if (delta < 0) {
                uint64_t distance = (uint64_t)-(int64_t)delta;
                if (distance > base) return false;
                at = base - distance;
            } else at = base + (uint32_t)delta;
        }
        uint32_t first = (f & 4) ? u32(r, &run) : def.flags;
        for (unsigned i = 0; i < count; i++) {
            Defaults d = def;
            if (f & 0x100) d.duration = u32(r, &run);
            if (f & 0x200) d.size = u32(r, &run);
            if (f & 0x400) d.flags = u32(r, &run);
            else if (!i) d.flags = first;
            int64_t offset = (f & 0x800) ? u32(r, &run) : 0;
            if (f >> 24) offset = (int32_t)offset;
            if (!mp4Sample(r, m, at, d, offset, !(d.flags & 0x10000))) return false;
            at += d.size;
        }
    }
    *end = at;
    return !r->error;
}

static bool mp4(Reader *r) {
    Span file = {0, r->length}, movie = find(r, file, TAG("moov")), tracks = movie, s;
    MP4 m = {0};
    uint32_t id;
    while (!m.track && (id = box(r, &tracks, &s)))
        if (id == TAG("trak") && !mp4Track(r, movie, s, &m)) return false;
    if (!m.track) return false;
    Span extends = find(r, movie, TAG("mvex"));
    while ((id = box(r, &extends, &s))) {
        if (id != TAG("trex")) continue;
        skip(r, &s, 4);
        if (u32(r, &s) != m.track) continue;
        skip(r, &s, 4);
        m.defaults.duration = u32(r, &s);
        m.defaults.size = u32(r, &s);
        m.defaults.flags = u32(r, &s);
    }
    while (file.at < file.end) {
        uint64_t moof = file.at, end = moof;
        id = box(r, &file, &s);
        if (!id) return false;
        if (id != TAG("moof")) continue;
        Span traf;
        while ((id = box(r, &s, &traf)))
            if (id == TAG("traf") && !fragment(r, traf, moof, &end, &m)) return false;
    }
    return !r->error;
}

static void destroy(Reader *r) {
    if (r) {
        free(r->url);
        free(r->samples);
        free(r->extra);
        free(r->packet);
        free(r);
    }
}

static WCStatus open_reader(const char *url, Reader **out, WCVideoDecoderConfig *config) {
    if (!out || !config || !url) return WC_INVALID;
    *out = NULL;
    int64_t length = range(url,strlen(url),0,NULL,0);
    if (length < 8) return WC_DATA_ERROR;
    Reader *r = calloc(1, sizeof(*r));
    if (!r) return WC_QUOTA_EXCEEDED;
    r->length = length;
    r->refs=1;
    r->url = malloc(strlen(url) + 1);
    if (!r->url) {
        destroy(r);
        return WC_QUOTA_EXCEEDED;
    }
    strcpy(r->url, url);
    Span file = {0, r->length};
    uint32_t magic = u32(r, &file);
    bool ok = magic == TAG("DKIF") ? ivf(r) : magic == 0x1a45dfa3 ? webm(r) : mp4(r);
    WCStatus status = r->error;
    if (!status && (!ok || !r->count)) status = WC_DATA_ERROR;
    if (!status) {
        uint32_t info[6];
        WCEncodedVideoChunk first;
        status = packet(r, r->samples, &first, info);
        if (!status && first.type != WC_KEY) status = WC_DATA_ERROR;
        if (!status) {
            snprintf(r->codec, sizeof r->codec, "av01.%u.%02u%c.08", (unsigned)info[2],
                     (unsigned)info[3], info[4] ? 'H' : 'M');
            r->config.codec = r->codec;
            r->config.codedWidth = info[0];
            r->config.codedHeight = info[1];
            if (!__wc_supported(&r->config)) status = WC_NOT_SUPPORTED;
        }
    }
    if (status) {
        destroy(r);
        return status;
    }
    *config = r->config;
    *out = r;
    return WC_OK;
}

static int next_chunk(Reader *r, WCEncodedVideoChunk *chunk) {
    if (!r || !chunk) return -(int)WC_INVALID;
    if (r->next == r->count) return 0;
    uint32_t info[6];
    WCStatus status = packet(r, r->samples + r->next, chunk, info);
    if (status) return -(int)status;
    r->next++;
    return 1;
}

static WCStatus seek_to(Reader *r, int64_t timeUs, int64_t *actualUs) {
    if (!r) return WC_INVALID;
    for (size_t i = r->count; i-- > 0;) {
        Sample *s = r->samples + i;
        if (!s->key || (i && s->pts > timeUs)) continue;
        uint32_t info[6];
        WCEncodedVideoChunk c;
        WCStatus status = packet(r, s, &c, info);
        if (status) return status;
        if (c.type != WC_KEY) continue;
        if (actualUs) *actualUs = s->pts;
        r->next = i;
        return WC_OK;
    }
    return WC_DATA_ERROR;
}

/* Keep the range parser in sandboxed memory, on a single dedicated
   thread per rank. Only the submitting thread dispatches completions. */
typedef struct Request {
    struct Request *next;
    Reader *reader;
    char *url;
    int op;
    int64_t time;
    WCEncodedVideoChunk chunk;
    WCStatus status;
    atomic_bool done;
} Request;
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t cond = PTHREAD_COND_INITIALIZER;
static Request *head, *tail;
static bool started;
static unsigned pending;
static void *process(void *unused) {
    (void)unused;
    for (;;) {
        pthread_mutex_lock(&lock);
        while (!head)
            pthread_cond_wait(&cond, &lock);
        Request *r = head;
        head = r->next;
        if (!head)
            tail = NULL;
        pthread_mutex_unlock(&lock);
        if (!r->op) {
            WCVideoDecoderConfig config;
            r->status = open_reader(r->url, &r->reader, &config);
            free(r->url);
        } else if (r->op == 1) {
            int n = next_chunk(r->reader, &r->chunk);
            if (n < 0)
                r->status = -n;
        } else
            r->status = seek_to(r->reader, r->time, &r->time);
        atomic_store(&r->done, true);
    }
}
static void drop_reader(uintptr_t v) {
    Reader *r = (Reader *)v;
    if (!--r->refs)
        destroy(r);
}
void av1Close(Reader *r) {
    if (r) {
        r->closed = true;
        drop_reader((uintptr_t)r);
    }
}
static void drop_chunk(uintptr_t v) {
    Request *r = (Request *)v;
    drop_reader((uintptr_t)r->reader);
    free(r);
}
static bool collect(WebPromise p) {
    Request *r = (Request *)(uintptr_t)p->id;
    if (!atomic_load(&r->done))
        return false;
    pending--;
    if (r->reader && r->op) {
        r->reader->busy = false;
        if (r->reader->closed)
            r->status = WC_ABORTED;
    }
    p->id = r->status;
    if (r->status)
        __web_resolve(p, r->status == WC_ABORTED ? WEB_ABORTED : WEB_ENCODING, 0, NULL);
    else if (r->op == 0)
        __web_resolve(p, WEB_OK, (uintptr_t)r->reader, drop_reader);
    else if (r->op == 1) {
        __web_resolve(p, WEB_OK, (uintptr_t)r, drop_chunk);
        return true;
    } else
        __web_resolve(p, WEB_OK, r->time, NULL);
    if (r->op)
        drop_reader((uintptr_t)r->reader);
    free(r);
    return true;
}
static WebPromise submit(int op, Reader *reader, const char *url, int64_t time) {
    WebPromise p = __web_new(collect);
    if (!p)
        return NULL;
    WCStatus failure = WC_QUOTA_EXCEEDED;
    if (op && (!reader || reader->closed)) {
        failure = WC_INVALID;
        goto failed;
    }
    if (reader && reader->busy) {
        failure = WC_BUSY;
        goto failed;
    }
    if (pending >= 64)
        goto failed;
    if (!started) {
        pthread_t t;
        if (!range(NULL, 0, 0, NULL, 0) || pthread_create(&t, NULL, process, NULL))
            goto failed;
        pthread_detach(t);
        started = true;
    }
    Request *r = calloc(1, sizeof *r);
    if (!r)
        goto failed;
    if (!op) {
        if (!url || !(r->url = malloc(strlen(url) + 1))) {
            free(r);
            goto failed;
        }
        strcpy(r->url, url);
    }
    if (reader) {
        reader->busy = true;
        reader->refs++;
    }
    r->reader = reader;
    r->op = op;
    r->time = time;
    atomic_init(&r->done, false);
    p->id = (uintptr_t)r;
    pending++;
    pthread_mutex_lock(&lock);
    if (tail)
        tail->next = r;
    else
        head = r;
    tail = r;
    pthread_cond_signal(&cond);
    pthread_mutex_unlock(&lock);
    return p;
failed:
    p->id = failure;
    __web_resolve(p, failure == WC_BUSY ? WEB_BUSY : WEB_INVALID, 0, NULL);
    return p;
}
WebPromise av1Open(const char *url) {
    return submit(0, NULL, url, 0);
}
Reader *av1TakeReader(WebPromise p, WCVideoDecoderConfig *config) {
    Reader *r = (Reader *)__web_take(p, drop_reader);
    if (r && config)
        *config = r->config;
    return r;
}
WebPromise av1Read(Reader *r) {
    return submit(1, r, NULL, 0);
}
bool av1GetChunk(WebPromise p, WCEncodedVideoChunk *chunk) {
    if (!p || p->state != WEB_FULFILLED || p->drop != drop_chunk || !chunk)
        return false;
    *chunk = ((Request *)(uintptr_t)p->value)->chunk;
    return chunk->byteLength != 0;
}
WebPromise av1Seek(Reader *r, int64_t time) {
    return submit(2, r, NULL, time);
}
WCStatus av1Status(WebPromise p) {
    return !p ? WC_QUOTA_EXCEEDED : p->state == WEB_PENDING ? WC_BUSY : (WCStatus)p->id;
}
