/* The SVG Vector Graphics Co-Processor: a batch is a list of 32-bit words
 * recorded here and handed to the console in one call. Only the words in
 * use cross over, and no pointer is among them. */
#include <zeus_sprite.h>
#include <math.h>
#include <stdlib.h>
#include <string.h>
#include "webgpu_calls.h"

/* The console's own calls and a batch's commands (zeus_gpu::zeus). */
enum {
    VECTOR_PARSE = 0x100A, VECTOR_MESH, VECTOR_PART, VECTOR_RELEASE, VECTOR_ENCODE, VECTOR_PREPARE,
    CMD_DRAW = 1, CMD_OVERRIDE, CMD_PATH, CMD_LINE, CMD_SPRITES,
    VECTOR_BATCH = 1 << 20, VECTOR_SOURCE = 2 << 20
};

static _Thread_local struct {
    uint32_t *words;
    size_t used, capacity, path;
    size_t sprites; /* where the last list of sprites starts, if it ends the batch */
    bool active, failed;
    char error[256];
} batch;
static const ZeusVectorStyle defaults = ZEUS_VECTOR_STYLE_INIT;

const char *zeusVectorError(void) { return batch.error; }

static bool fail(const char *message) {
    strcpy(batch.error, message);
    batch.failed = true;
    return false;
}

ZeusVector zeusVectorFromFile(const void *bytes, size_t length) {
    if (!bytes || !length) {
        strcpy(batch.error, "no compiled drawing");
        return 0;
    }
    uint64_t args[] = {(uintptr_t)bytes, length};
    ZeusVector v = (ZeusVector)__wgpu_call(VECTOR_MESH, args, 2);
    strcpy(batch.error, v ? "" : "the compiled drawing was refused");
    return v;
}

static ZeusVector parse(ZeusVector old, const char *svg, size_t len) {
    if (!svg || !len || len > VECTOR_SOURCE) {
        strcpy(batch.error, "invalid SVG length");
        return 0;
    }
    batch.error[0] = 0;
    uint64_t args[] = {old, (uintptr_t)svg, len, (uintptr_t)batch.error, sizeof batch.error};
    ZeusVector v = (ZeusVector)__wgpu_call(VECTOR_PARSE, args, 5);
    if (!v && !batch.error[0])
        strcpy(batch.error, "SVG scene was refused");
    return v;
}
ZeusVector zeusVectorFromSVG(const char *svg, size_t len) { return parse(0, svg, len); }
bool zeusVectorReplaceSVG(ZeusVector v, const char *svg, size_t len) { return v && parse(v, svg, len) == v; }

void zeusVectorRelease(ZeusVector v) {
    uint64_t arg = v;
    if (v)
        __wgpu_call(VECTOR_RELEASE, &arg, 1);
}
uint32_t zeusVectorFindPart(ZeusVector scene, const char *id) {
    if (!id || !*id)
        return 0;
    uint64_t args[] = {scene, (uintptr_t)id, strlen(id)};
    return (uint32_t)__wgpu_call(VECTOR_PART, args, 3);
}

static uint32_t bits(float x) {
    uint32_t b;
    memcpy(&b, &x, 4);
    return b;
}
static uint32_t *space(size_t n) {
    if (!batch.active || batch.failed)
        return NULL;
    if (n > VECTOR_BATCH / 4 - batch.used) {
        fail("vector batch exceeds 1 MiB");
        return NULL;
    }
    if (batch.used + n > batch.capacity) {
        size_t cap = batch.capacity ? batch.capacity : 256;
        while (cap < batch.used + n)
            cap *= 2;
        void *p = realloc(batch.words, cap * 4);
        if (!p) {
            fail("no memory for vector batch");
            return NULL;
        }
        batch.words = p;
        batch.capacity = cap;
    }
    uint32_t *p = batch.words + batch.used;
    batch.used += n;
    return p;
}

bool zeusVectorPrepare(WGPUTextureFormat format) {
    uint64_t arg = format;
    return __wgpu_call(VECTOR_PREPARE, &arg, 1) == 1;
}
bool zeusVectorBeginBatch(const ZeusVectorStyle *style, uint32_t clear) {
    batch.active = true;
    batch.used = batch.path = batch.sprites = 0;
    batch.failed = false;
    batch.error[0] = 0;
    uint32_t *p = space(10);
    if (!p)
        return false;
    p[0] = clear;
    _Static_assert(sizeof(ZeusVectorStyle) == 32, "vector style ABI");
    memcpy(p + 1, style ? style : &defaults, 32);
    p[9] = 0;
    return true;
}
size_t zeusVectorRoom(void) { return batch.active && !batch.failed ? VECTOR_BATCH / 4 - batch.used : 0; }

bool zeusSpritePrepare(WGPUTextureFormat format, uint32_t style) {
    uint64_t args[] = {format, (style & ZEUS_VECTOR_ALIASED) | 0x100};
    return __wgpu_call(VECTOR_PREPARE, args, 2) == 1;
}
ZeusSprite *zeusSpriteAdd(WGPUTexture texture, uint32_t flags, size_t count) {
    _Static_assert(sizeof(ZeusSprite) == 44, "sprite ABI");
    if (!batch.active || batch.failed || batch.path || !texture || !count)
        return NULL;
    uint32_t *list = batch.sprites ? batch.words + batch.sprites : NULL;
    /* More of the texture just drawn joins its list. */
    bool more = list && batch.sprites + 4 + (size_t)list[3] * 11 == batch.used && list[1] == (uint32_t)(uintptr_t)texture &&
                list[2] == flags;
    size_t room = VECTOR_BATCH / 4 - batch.used;
    if (room < (more ? 0 : 4) || count > (room - (more ? 0 : 4)) / 11)
        return NULL;
    size_t at = batch.used;
    uint32_t *p = space((more ? 0 : 4) + count * 11);
    if (!p)
        return NULL;
    if (more) {
        batch.words[batch.sprites + 3] += (uint32_t)count;
        return (ZeusSprite *)p;
    }
    batch.sprites = at;
    p[0] = CMD_SPRITES;
    p[1] = (uint32_t)(uintptr_t)texture;
    p[2] = flags;
    p[3] = (uint32_t)count;
    return (ZeusSprite *)(p + 4);
}
bool zeusSpriteDraw(WGPUTexture texture, uint32_t flags, const ZeusSprite *sprites, size_t count) {
    if (!count)
        return batch.active && !batch.failed;
    ZeusSprite *to = sprites ? zeusSpriteAdd(texture, flags, count) : NULL;
    if (!to)
        return fail(batch.path ? "unfinished vector path" : "no room or no texture for sprites");
    memcpy(to, sprites, count * sizeof *to);
    return true;
}

bool zeusVectorEncode(WGPUCommandEncoder encoder, WGPUTexture target) {
    if (!batch.active || batch.failed)
        return false;
    if (batch.path)
        return fail("unfinished vector path");
    batch.active = false;
    uint64_t args[] = {(uintptr_t)encoder, (uintptr_t)target, (uintptr_t)batch.words, batch.used * 4};
    return __wgpu_call(VECTOR_ENCODE, args, 4) == 1 || fail("vector encode failed");
}

static bool transform(ZeusVector scene, uint32_t part, const ZeusVectorTransform *t, uint32_t color) {
    if (!scene || !t || batch.path)
        return fail("bad vector draw");
    uint32_t *p = space(part ? 10 : 9);
    if (!p)
        return false;
    *p++ = part ? CMD_OVERRIDE : CMD_DRAW;
    *p++ = scene;
    if (part)
        *p++ = part;
    memcpy(p, t, 24);
    p[6] = color;
    return true;
}
bool zeusVectorPart(ZeusVector scene, uint32_t part, const ZeusVectorTransform *t, uint32_t tint) {
    if (!part)
        return fail("no such vector part");
    return transform(scene, part, t, tint);
}
bool zeusVectorDrawTransform(ZeusVector scene, const ZeusVectorTransform *t, uint32_t tint) {
    return transform(scene, 0, t, tint);
}
bool zeusVectorDraw(ZeusVector scene, float x, float y, float rotation, float scale) {
    float c = cosf(rotation) * scale, s = sinf(rotation) * scale;
    ZeusVectorTransform t = {c, s, -s, c, x, y};
    return transform(scene, 0, &t, 0xffffffffu);
}
bool zeusVectorLine(float x, float y, float u, float v, float width, uint32_t color) {
    if (batch.path)
        return fail("unfinished vector path");
    uint32_t *p = space(7);
    if (!p)
        return false;
    p[0] = CMD_LINE;
    p[1] = color;
    p[2] = bits(width);
    p[3] = bits(x);
    p[4] = bits(y);
    p[5] = bits(u);
    p[6] = bits(v);
    return true;
}
bool zeusVectorPath(void) {
    if (batch.path)
        return fail("unfinished vector path");
    batch.path = batch.used;
    return space(5) != NULL;
}
static bool verb(uint32_t cmd, const float *xy, size_t n) {
    if (!batch.path)
        return fail("start a vector path first");
    uint32_t *p = space(n + 1);
    if (!p)
        return false;
    *p = cmd;
    if (n)
        memcpy(p + 1, xy, n * 4);
    return true;
}
bool zeusVectorMoveTo(float x, float y) { return verb(0, (float[]){x, y}, 2); }
bool zeusVectorLineTo(float x, float y) { return verb(1, (float[]){x, y}, 2); }
bool zeusVectorQuadTo(float x, float y, float u, float v) { return verb(2, (float[]){x, y, u, v}, 4); }
bool zeusVectorCurveTo(float x, float y, float u, float v, float a, float b) {
    return verb(3, (float[]){x, y, u, v, a, b}, 6);
}
bool zeusVectorClose(void) { return verb(4, NULL, 0); }
static bool paint(float width, uint32_t color, bool evenOdd) {
    if (!batch.path || batch.failed || !batch.active)
        return fail("missing vector path");
    uint32_t *p = batch.words + batch.path;
    p[0] = CMD_PATH;
    p[1] = color;
    p[2] = bits(width);
    p[3] = evenOdd;
    p[4] = (uint32_t)(batch.used - batch.path - 5);
    batch.path = 0;
    return true;
}
bool zeusVectorStroke(float width, uint32_t color) {
    return (width > 0 && paint(width, color, false)) || fail("invalid stroke");
}
bool zeusVectorFill(uint32_t color, bool evenOdd) { return paint(0, color, evenOdd); }
static bool points(const ZeusVectorPoint *v, size_t n) {
    if (!v || n < 2 || n > 21845)
        return fail("invalid vector points");
    if (!zeusVectorPath() || !zeusVectorMoveTo(v[0].x, v[0].y))
        return false;
    for (size_t i = 1; i < n; ++i)
        if (!zeusVectorLineTo(v[i].x, v[i].y))
            return false;
    return true;
}
bool zeusVectorPolyline(const ZeusVectorPoint *v, size_t n, float w, uint32_t color) {
    return points(v, n) && zeusVectorStroke(w, color);
}
bool zeusVectorPolygon(const ZeusVectorPoint *v, size_t n, uint32_t color) {
    return n >= 3 && points(v, n) && zeusVectorClose() && zeusVectorFill(color, false);
}
bool zeusVectorBezier(float x, float y, float a, float b, float c, float d, float u, float v, float w, uint32_t color) {
    return zeusVectorPath() && zeusVectorMoveTo(x, y) && zeusVectorCurveTo(a, b, c, d, u, v) && zeusVectorStroke(w, color);
}
bool zeusVectorCircle(float x, float y, float r, float width, uint32_t color) {
    float k = r * 0.55228475f;
    return r > 0 && zeusVectorPath() && zeusVectorMoveTo(x + r, y) &&
           zeusVectorCurveTo(x + r, y + k, x + k, y + r, x, y + r) &&
           zeusVectorCurveTo(x - k, y + r, x - r, y + k, x - r, y) &&
           zeusVectorCurveTo(x - r, y - k, x - k, y - r, x, y - r) &&
           zeusVectorCurveTo(x + k, y - r, x + r, y - k, x + r, y) && zeusVectorClose() && paint(width, color, false);
}
