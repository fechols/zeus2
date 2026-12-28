/* What a PixiJS-style layer is made of besides the sprites themselves
 * (vector.c records those): nine-slice borders, TexturePacker sheets,
 * BMFont fonts and their layout, and shapes kept as one SVG drawing. */
#include <zeus_sprite.h>
#include <math.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

size_t zeusSpriteNineSlice(ZeusSprite out[9], const float m[6], float x, float y, float width, float height,
                           const float frame[4], float pw, float ph, float left, float top, float right,
                           float bottom, uint32_t tint) {
    if (!(pw > 0 && ph > 0 && width > 0 && height > 0))
        return 0;
    /* Borders wider than the rectangle shrink together. */
    float sx = left + right > width ? width / (left + right) : 1, sy = top + bottom > height ? height / (top + bottom) : 1;
    float xs[4] = {0, left * sx, width - right * sx, width}, ys[4] = {0, top * sy, height - bottom * sy, height};
    float us[4] = {0, left / pw, 1 - right / pw, 1}, vs[4] = {0, top / ph, 1 - bottom / ph, 1};
    size_t n = 0;
    for (int r = 0; r < 3; r++)
        for (int c = 0; c < 3; c++) {
            float w = xs[c + 1] - xs[c], h = ys[r + 1] - ys[r];
            if (!(w > 0 && h > 0))
                continue;
            ZeusSprite *s = &out[n++];
            zeusSpritePlace(s, m, x + xs[c], y + ys[r], w, h);
            s->u = frame[0] + us[c] * frame[2], s->v = frame[1] + vs[r] * frame[3];
            s->w = (us[c + 1] - us[c]) * frame[2], s->h = (vs[r + 1] - vs[r]) * frame[3];
            s->tint = tint;
        }
    return n;
}

/* ---- JSON, as much of it as a sheet has ---------------------------------- */
typedef struct {
    const char *p, *end;
    bool bad;
} Json;
static void ws(Json *j) {
    while (j->p < j->end && (*j->p == ' ' || *j->p == '\n' || *j->p == '\r' || *j->p == '\t'))
        j->p++;
}
static bool peek(Json *j, char c) {
    ws(j);
    return j->p < j->end && *j->p == c;
}
static bool eat(Json *j, char c) {
    if (!peek(j, c))
        return false;
    j->p++;
    return true;
}
static bool expect(Json *j, char c) {
    if (!eat(j, c))
        j->bad = true;
    return !j->bad;
}
static size_t utf8(char out[4], uint32_t c) {
    if (c < 0x80)
        return out[0] = (char)c, 1;
    if (c < 0x800)
        return out[0] = (char)(0xc0 | c >> 6), out[1] = (char)(0x80 | (c & 63)), 2;
    if (c < 0x10000)
        return out[0] = (char)(0xe0 | c >> 12), out[1] = (char)(0x80 | (c >> 6 & 63)), out[2] = (char)(0x80 | (c & 63)), 3;
    return out[0] = (char)(0xf0 | c >> 18), out[1] = (char)(0x80 | (c >> 12 & 63)), out[2] = (char)(0x80 | (c >> 6 & 63)),
           out[3] = (char)(0x80 | (c & 63)), 4;
}
/* The caller frees it. NULL marks the text bad. */
static char *string(Json *j) {
    if (!expect(j, '"'))
        return NULL;
    size_t room = 32, n = 0;
    char *s = malloc(room);
    while (s && j->p < j->end && *j->p != '"') {
        char piece[4] = {*j->p++};
        size_t len = 1;
        if (piece[0] == '\\' && j->p < j->end) {
            char e = *j->p++;
            uint32_t code = 0;
            if (e == 'u' && j->end - j->p >= 4) {
                for (int i = 0; i < 4; i++) {
                    char h = *j->p++;
                    code = code << 4 | (uint32_t)(h <= '9' ? h - '0' : (h | 32) - 'a' + 10) % 16;
                }
                len = utf8(piece, code);
            } else
                piece[0] = e == 'n' ? '\n' : e == 't' ? '\t' : e == 'r' ? '\r' : e == 'b' ? '\b' : e == 'f' ? '\f' : e;
        }
        if (n + len + 1 > room) {
            char *more = realloc(s, room *= 2);
            if (!more)
                free(s);
            s = more;
        }
        if (s)
            memcpy(s + n, piece, len), n += len;
    }
    if (!s || j->p >= j->end) {
        free(s);
        j->bad = true;
        return NULL;
    }
    j->p++;
    s[n] = 0;
    return s;
}
static void skip(Json *j, int depth) {
    ws(j);
    if (j->p >= j->end || depth > 32) {
        j->bad = true;
        return;
    }
    char c = *j->p;
    if (c == '"') {
        free(string(j));
    } else if (c == '{' || c == '[') {
        char close = c == '{' ? '}' : ']';
        j->p++;
        if (eat(j, close))
            return;
        do {
            if (c == '{') {
                free(string(j));
                expect(j, ':');
            }
            if (!j->bad)
                skip(j, depth + 1);
        } while (!j->bad && eat(j, ','));
        expect(j, close);
    } else {
        const char *start = j->p;
        while (j->p < j->end && !strchr(",}] \n\r\t", *j->p))
            j->p++;
        j->bad |= j->p == start;
    }
}
/* A number, or one written as a string. */
static double number(Json *j) {
    bool quoted = eat(j, '"');
    ws(j);
    char text[40];
    size_t n = 0;
    while (j->p < j->end && n < sizeof text - 1 && strchr("+-0123456789.eE", *j->p))
        text[n++] = *j->p++;
    text[n] = 0;
    if (!n || (quoted && !expect(j, '"')))
        j->bad = true;
    return n ? strtod(text, NULL) : 0;
}
static bool boolean(Json *j) {
    ws(j);
    bool yes = j->end - j->p >= 4 && !memcmp(j->p, "true", 4);
    skip(j, 0);
    return yes;
}
/* An object's members in turn: the key is freed after each. Do not break. */
static char *member(Json *j) {
    char *key = string(j);
    if (key && !expect(j, ':')) {
        free(key);
        return NULL;
    }
    return key;
}
static char *first(Json *j) { return expect(j, '{') && !eat(j, '}') ? member(j) : NULL; }
static char *next(Json *j) {
    if (j->bad)
        return NULL;
    if (eat(j, ','))
        return member(j);
    expect(j, '}');
    return NULL;
}
#define MEMBERS(j, key) for (char *key = first(j); key; free(key), key = next(j))
/* {"x": 1, "y": 2}: the members with one-letter names found in `names`. */
static void fields(Json *j, const char *names, float *out) {
    MEMBERS(j, key) {
        const char *at = key[0] && !key[1] ? strchr(names, key[0]) : NULL;
        if (at)
            out[at - names] = (float)number(j);
        else
            skip(j, 0);
    }
}

typedef struct {
    ZeusSheet s;
    struct Use {
        size_t animation;
        char *frame;
    } *uses;
    size_t useCount;
} Sheet;
static void *more(void *items, size_t count, size_t size) {
    /* Room doubles at each power of two. */
    if (count & (count - 1))
        return items;
    void *grown = realloc(items, (count ? count * 2 : 1) * size);
    if (!grown)
        abort();
    return grown;
}
static ZeusSheetFrame *add_frame(Sheet *s, char *name) {
    ZeusSheetFrame *all = more((void *)s->s.frames, s->s.frameCount, sizeof *all);
    s->s.frames = all;
    ZeusSheetFrame *f = &all[s->s.frameCount++];
    *f = (ZeusSheetFrame){.name = name, .anchorX = -1, .anchorY = -1};
    return f;
}
static void frame(Json *j, ZeusSheetFrame *f) {
    bool sized = false;
    MEMBERS(j, key) {
        float r[4] = {0};
        if (!strcmp(key, "filename")) {
            free((char *)f->name);
            f->name = string(j);
        } else if (!strcmp(key, "frame")) {
            fields(j, "xywh", r);
            f->x = r[0], f->y = r[1], f->w = r[2], f->h = r[3];
        } else if (!strcmp(key, "spriteSourceSize")) {
            fields(j, "xy", r);
            f->sourceX = r[0], f->sourceY = r[1];
        } else if (!strcmp(key, "sourceSize")) {
            fields(j, "wh", r);
            f->sourceW = r[0], f->sourceH = r[1];
            sized = true;
        } else if (!strcmp(key, "anchor") || !strcmp(key, "pivot")) {
            fields(j, "xy", r);
            f->anchorX = r[0], f->anchorY = r[1];
        } else if (!strcmp(key, "rotated"))
            f->rotated = boolean(j);
        else if (!strcmp(key, "trimmed"))
            f->trimmed = boolean(j);
        else
            skip(j, 0);
    }
    if (!sized)
        f->sourceW = f->w, f->sourceH = f->h;
}
void zeusSheetFree(const ZeusSheet *sheet) {
    Sheet *s = (Sheet *)sheet;
    if (!s)
        return;
    for (size_t i = 0; i < s->s.frameCount; i++)
        free((char *)s->s.frames[i].name);
    for (size_t i = 0; i < s->s.animationCount; i++) {
        free((char *)s->s.animations[i].name);
        free((void *)s->s.animations[i].frames);
    }
    for (size_t i = 0; i < s->useCount; i++)
        free(s->uses[i].frame);
    free((void *)s->s.frames);
    free((void *)s->s.animations);
    free((char *)s->s.image);
    free(s->uses);
    free(s);
}
const ZeusSheet *zeusSheetParse(const char *json, size_t length) {
    if (!json)
        return NULL;
    Json j = {json, json + length, false};
    Sheet *s = calloc(1, sizeof *s);
    if (!s)
        return NULL;
    s->s.scale = 1;
    MEMBERS(&j, key) {
        if (!strcmp(key, "frames") && peek(&j, '[')) {
            j.p++;
            if (!eat(&j, ']')) {
                do
                    frame(&j, add_frame(s, NULL));
                while (!j.bad && eat(&j, ','));
                expect(&j, ']');
            }
        } else if (!strcmp(key, "frames")) {
            MEMBERS(&j, name) frame(&j, add_frame(s, strdup(name)));
        } else if (!strcmp(key, "animations")) {
            MEMBERS(&j, name) {
                ZeusSheetAnimation *all = more((void *)s->s.animations, s->s.animationCount, sizeof *all);
                s->s.animations = all;
                all[s->s.animationCount++] = (ZeusSheetAnimation){.name = strdup(name)};
                if (expect(&j, '[') && !eat(&j, ']')) {
                    do {
                        s->uses = more(s->uses, s->useCount, sizeof *s->uses);
                        s->uses[s->useCount++] = (struct Use){s->s.animationCount - 1, string(&j)};
                    } while (!j.bad && eat(&j, ','));
                    expect(&j, ']');
                }
            }
        } else if (!strcmp(key, "meta")) {
            MEMBERS(&j, name) {
                float size[2] = {0};
                if (!strcmp(name, "image")) {
                    free((char *)s->s.image);
                    s->s.image = string(&j);
                } else if (!strcmp(name, "size")) {
                    fields(&j, "wh", size);
                    s->s.width = size[0], s->s.height = size[1];
                } else if (!strcmp(name, "scale"))
                    s->s.scale = (float)number(&j);
                else
                    skip(&j, 0);
            }
        } else
            skip(&j, 0);
    }
    for (size_t i = 0; i < s->s.frameCount; i++)
        j.bad |= !s->s.frames[i].name;
    if (j.bad || !(s->s.scale > 0)) {
        zeusSheetFree(&s->s);
        return NULL;
    }
    /* An animation's frames by number, in the order it names them. */
    ZeusSheetAnimation *animations = (ZeusSheetAnimation *)s->s.animations;
    for (size_t a = 0, u = 0; a < s->s.animationCount; a++) {
        size_t end = u;
        while (end < s->useCount && s->uses[end].animation == a)
            end++;
        uint32_t *frames = malloc((end - u + 1) * sizeof *frames);
        if (!frames)
            abort();
        animations[a].frames = frames;
        for (; u < end; u++)
            for (size_t f = 0; s->uses[u].frame && f < s->s.frameCount; f++)
                if (!strcmp(s->s.frames[f].name, s->uses[u].frame)) {
                    frames[animations[a].count++] = (uint32_t)f;
                    break;
                }
    }
    return &s->s;
}

/* ---- BMFont --------------------------------------------------------------- */
static int by_id(const void *a, const void *b) {
    uint32_t x = ((const ZeusFontChar *)a)->id, y = ((const ZeusFontChar *)b)->id;
    return (x > y) - (x < y);
}
static int by_pair(const void *a, const void *b) {
    const ZeusFontKerning *x = a, *y = b;
    return x->first != y->first ? (x->first > y->first) - (x->first < y->first) : (x->second > y->second) - (x->second < y->second);
}
void zeusFontFree(const ZeusFont *font) {
    ZeusFont *f = (ZeusFont *)font;
    if (!f)
        return;
    for (size_t i = 0; i < f->pageCount; i++)
        free((char *)f->pages[i]);
    free((void *)f->pages);
    free((void *)f->chars);
    free((void *)f->kernings);
    free(f);
}
/* A record is a word and then name=value pairs, to the end of the line or
 * of the tag: the text form and the XML form are both read this way. */
const ZeusFont *zeusFontParse(const char *text, size_t length) {
    static const char *const kinds[] = {"info", "common", "page", "char", "kerning"};
    ZeusFont *f = text ? calloc(1, sizeof *f) : NULL;
    if (!f)
        return NULL;
    const char *p = text, *end = text + length;
    while (p < end) {
        while (p < end && (*p == '<' || *p == ' ' || *p == '\t' || *p == '\r' || *p == '\n'))
            p++;
        const char *word = p;
        while (p < end && !strchr(" \t\r\n>/", *p))
            p++;
        size_t n = (size_t)(p - word);
        const char *stop = p;
        while (stop < end && *stop != '\n' && *stop != '>')
            stop++;
        int kind = -1;
        for (int i = 0; i < 5; i++)
            if (strlen(kinds[i]) == n && !memcmp(kinds[i], word, n))
                kind = i;
        ZeusFontChar c = {0};
        ZeusFontKerning k = {0};
        char file[96] = "";
        uint32_t page = 0;
        while (kind >= 0 && p < stop) {
            while (p < stop && strchr(" \t\r/", *p))
                p++;
            const char *key = p;
            while (p < stop && *p != '=')
                p++;
            size_t keyLength = (size_t)(p - key);
            if (p >= stop)
                break;
            p++;
            const char *value = p;
            if (*p == '"') {
                value = ++p;
                while (p < stop && *p != '"')
                    p++;
            } else
                while (p < stop && !strchr(" \t\r", *p))
                    p++;
            char v[96];
            size_t valueLength = (size_t)(p - value) < sizeof v - 1 ? (size_t)(p - value) : sizeof v - 1;
            memcpy(v, value, valueLength);
            v[valueLength] = 0;
            if (p < stop && *p == '"')
                p++;
            float number = strtof(v, NULL);
#define IS(name) (keyLength == sizeof name - 1 && !memcmp(key, name, keyLength))
            if (kind == 0 && IS("face"))
                snprintf(f->face, sizeof f->face, "%s", v);
            else if (kind == 0 && IS("size"))
                f->size = fabsf(number);
            else if (kind == 1 && IS("lineHeight"))
                f->lineHeight = number;
            else if (kind == 1 && IS("base"))
                f->base = number;
            else if (kind == 1 && IS("scaleW"))
                f->scaleW = number;
            else if (kind == 1 && IS("scaleH"))
                f->scaleH = number;
            else if (kind == 2 && IS("id"))
                page = (uint32_t)number;
            else if (kind == 2 && IS("file"))
                memcpy(file, v, sizeof file);
            else if (kind == 3 && IS("id"))
                c.id = (uint32_t)strtoul(v, NULL, 10);
            else if (kind == 3 && IS("x"))
                c.x = number;
            else if (kind == 3 && IS("y"))
                c.y = number;
            else if (kind == 3 && IS("width"))
                c.width = number;
            else if (kind == 3 && IS("height"))
                c.height = number;
            else if (kind == 3 && IS("xoffset"))
                c.xoffset = number;
            else if (kind == 3 && IS("yoffset"))
                c.yoffset = number;
            else if (kind == 3 && IS("xadvance"))
                c.xadvance = number;
            else if (kind == 3 && IS("page"))
                c.page = (uint32_t)number;
            else if (kind == 4 && IS("first"))
                k.first = (uint32_t)strtoul(v, NULL, 10);
            else if (kind == 4 && IS("second"))
                k.second = (uint32_t)strtoul(v, NULL, 10);
            else if (kind == 4 && IS("amount"))
                k.amount = number;
#undef IS
        }
        if (kind == 2 && page < 64) {
            /* Pages are numbered, and may come in any order. */
            while (f->pageCount <= page) {
                const char **pages = more((void *)f->pages, f->pageCount, sizeof *pages);
                f->pages = pages;
                pages[f->pageCount++] = strdup("");
            }
            free((char *)f->pages[page]);
            ((const char **)f->pages)[page] = strdup(file);
        } else if (kind == 3) {
            ZeusFontChar *chars = more((void *)f->chars, f->charCount, sizeof c);
            f->chars = chars;
            chars[f->charCount++] = c;
        } else if (kind == 4) {
            ZeusFontKerning *kernings = more((void *)f->kernings, f->kerningCount, sizeof k);
            f->kernings = kernings;
            kernings[f->kerningCount++] = k;
        }
        p = stop < end ? stop + 1 : end;
    }
    if (!f->charCount || !f->pageCount || !(f->lineHeight > 0) || !(f->scaleW > 0) || !(f->scaleH > 0)) {
        zeusFontFree(f);
        return NULL;
    }
    if (!(f->size > 0))
        f->size = f->lineHeight;
    qsort((void *)f->chars, f->charCount, sizeof *f->chars, by_id);
    qsort((void *)f->kernings, f->kerningCount, sizeof *f->kernings, by_pair);
    return f;
}
const ZeusFontChar *zeusFontChar(const ZeusFont *f, uint32_t codepoint) {
    ZeusFontChar key = {.id = codepoint};
    return f ? bsearch(&key, f->chars, f->charCount, sizeof key, by_id) : NULL;
}
size_t zeusFontLayout(const ZeusFont *f, const char *text, size_t length, float scale, float spacing, float wrap,
                      float align, ZeusGlyph *out, size_t room, float *width, float *height) {
    struct Line {
        size_t start;
        float width;
    } *lines = NULL;
    size_t lineCount = 0, count = 0;
    float pen = 0, widest = 0;
    /* The last space of the line: where it breaks if it grows too wide. */
    size_t breakAt = 0;
    float breakPen = 0, breakWidth = 0;
    bool canBreak = false;
    uint32_t before = 0;
    if (!f || !text)
        length = 0;
    lines = more(lines, lineCount, sizeof *lines);
    lines[lineCount++] = (struct Line){0, 0};
    for (size_t i = 0; i < length;) {
        /* UTF-8, with what is not it skipped. */
        uint32_t c = (unsigned char)text[i++];
        int extra = c >= 0xf0 ? 3 : c >= 0xe0 ? 2 : c >= 0xc0 ? 1 : 0;
        if (extra)
            c &= 0x3fu >> extra;
        for (; extra && i < length && ((unsigned char)text[i] & 0xc0) == 0x80; extra--)
            c = c << 6 | ((unsigned char)text[i++] & 0x3f);
        if (c == '\r' || extra)
            continue;
        if (c == '\n') {
            lines = more(lines, lineCount, sizeof *lines);
            lines[lineCount++] = (struct Line){count, 0};
            pen = 0, before = 0, canBreak = false;
            continue;
        }
        const ZeusFontChar *g = zeusFontChar(f, c);
        if (!g)
            continue;
        ZeusFontKerning pair = {before, c, 0};
        const ZeusFontKerning *k = before ? bsearch(&pair, f->kernings, f->kerningCount, sizeof pair, by_pair) : NULL;
        if (k)
            pen += k->amount * scale;
        struct Line *line = &lines[lineCount - 1];
        if (c == ' ') {
            breakAt = count, breakPen = pen + g->xadvance * scale + spacing, breakWidth = line->width;
            canBreak = true;
        }
        if (g->width > 0 && g->height > 0) {
            if (count < room && out)
                out[count] = (ZeusGlyph){pen + g->xoffset * scale, (float)(lineCount - 1) * f->lineHeight * scale + g->yoffset * scale,
                                         g->width * scale, g->height * scale, g->x, g->y, g->width, g->height, g->page};
            count++;
            line->width = pen + (g->xoffset + g->width) * scale;
        }
        pen += g->xadvance * scale + spacing;
        before = c;
        if (wrap > 0 && line->width > wrap && canBreak) {
            /* What follows the space starts the next line. */
            float back = breakPen;
            line->width = breakWidth;
            lines = more(lines, lineCount, sizeof *lines);
            line = &lines[lineCount++];
            *line = (struct Line){breakAt, 0};
            for (size_t n = breakAt; n < count; n++) {
                if (n < room && out) {
                    out[n].x -= back, out[n].y += f->lineHeight * scale;
                    line->width = out[n].x + out[n].w;
                }
            }
            if (count > room || !out)
                line->width = pen - back;
            pen -= back;
            canBreak = false;
        }
    }
    for (size_t l = 0; l < lineCount; l++)
        widest = lines[l].width > widest ? lines[l].width : widest;
    for (size_t l = 0; l < lineCount && align > 0; l++) {
        size_t stop = l + 1 < lineCount ? lines[l + 1].start : count;
        for (size_t n = lines[l].start; n < stop && n < room && out; n++)
            out[n].x += (widest - lines[l].width) * align;
    }
    if (width)
        *width = widest;
    if (height)
        *height = f ? (float)lineCount * f->lineHeight * scale : 0;
    free(lines);
    return count;
}

/* ---- Graphics -------------------------------------------------------------- */
typedef struct {
    char *text;
    size_t length, room;
} Text;
struct ZeusGraphics {
    Text svg, path;
    bool painted, dirty, open;
    float box[4], reach[4]; /* least x and y, greatest x and y: painted, and of the path */
    ZeusVector scene;
};
static void put(Text *t, const char *format, ...) {
    for (;;) {
        va_list args;
        va_start(args, format);
        int n = vsnprintf(t->text + t->length, t->room - t->length, format, args);
        va_end(args);
        if (n < 0)
            return;
        if ((size_t)n < t->room - t->length) {
            t->length += (size_t)n;
            return;
        }
        t->room = (t->length + (size_t)n + 1) * 2;
        t->text = realloc(t->text, t->room);
        if (!t->text)
            abort();
    }
}
static const float nowhere[4] = {INFINITY, INFINITY, -INFINITY, -INFINITY};
static void reach(float box[4], float x, float y, float pad) {
    box[0] = fminf(box[0], x - pad), box[1] = fminf(box[1], y - pad);
    box[2] = fmaxf(box[2], x + pad), box[3] = fmaxf(box[3], y + pad);
}
/* A shape after a fill or a stroke starts a new path. */
static void start(ZeusGraphics *g) {
    if (g->painted) {
        g->path.length = 0;
        g->painted = g->open = false;
        memcpy(g->reach, nowhere, sizeof nowhere);
    }
}
ZeusGraphics *zeusGraphicsCreate(void) {
    ZeusGraphics *g = calloc(1, sizeof *g);
    if (g)
        zeusGraphicsClear(g);
    return g;
}
void zeusGraphicsDestroy(ZeusGraphics *g) {
    if (!g)
        return;
    zeusVectorRelease(g->scene);
    free(g->svg.text);
    free(g->path.text);
    free(g);
}
void zeusGraphicsClear(ZeusGraphics *g) {
    g->svg.length = g->path.length = 0;
    g->painted = g->open = false;
    g->dirty = true;
    memcpy(g->box, nowhere, sizeof nowhere);
    memcpy(g->reach, nowhere, sizeof nowhere);
}
void zeusGraphicsMoveTo(ZeusGraphics *g, float x, float y) {
    start(g);
    put(&g->path, "M%g %g", x, y);
    reach(g->reach, x, y, 0);
    g->open = true;
}
void zeusGraphicsLineTo(ZeusGraphics *g, float x, float y) {
    start(g);
    put(&g->path, g->open ? "L%g %g" : "M%g %g", x, y);
    reach(g->reach, x, y, 0);
    g->open = true;
}
void zeusGraphicsQuadTo(ZeusGraphics *g, float cx, float cy, float x, float y) {
    start(g);
    if (!g->open)
        zeusGraphicsMoveTo(g, cx, cy);
    put(&g->path, "Q%g %g %g %g", cx, cy, x, y);
    reach(g->reach, cx, cy, 0);
    reach(g->reach, x, y, 0);
}
void zeusGraphicsCurveTo(ZeusGraphics *g, float a, float b, float c, float d, float x, float y) {
    start(g);
    if (!g->open)
        zeusGraphicsMoveTo(g, a, b);
    put(&g->path, "C%g %g %g %g %g %g", a, b, c, d, x, y);
    reach(g->reach, a, b, 0);
    reach(g->reach, c, d, 0);
    reach(g->reach, x, y, 0);
}
void zeusGraphicsArc(ZeusGraphics *g, float x, float y, float r, float from, float to, bool counterclockwise) {
    const float turn = 6.2831853f;
    float sweep = to - from;
    if (fabsf(sweep) >= turn)
        sweep = counterclockwise ? -turn : turn;
    else if (counterclockwise && sweep > 0)
        sweep -= turn;
    else if (!counterclockwise && sweep < 0)
        sweep += turn;
    if (!(r > 0))
        return;
    zeusGraphicsLineTo(g, x + cosf(from) * r, y + sinf(from) * r);
    /* At most a third of a turn each, so that none is ambiguous. */
    int parts = (int)ceilf(fabsf(sweep) / (turn / 3));
    for (int i = 1; i <= parts; i++) {
        float at = from + sweep * (float)i / (float)parts;
        put(&g->path, "A%g %g 0 0 %d %g %g", r, r, sweep > 0, x + cosf(at) * r, y + sinf(at) * r);
    }
    reach(g->reach, x - r, y - r, 0);
    reach(g->reach, x + r, y + r, 0);
}
void zeusGraphicsClose(ZeusGraphics *g) {
    if (g->open && !g->painted)
        put(&g->path, "Z");
}
void zeusGraphicsRect(ZeusGraphics *g, float x, float y, float w, float h) {
    start(g);
    put(&g->path, "M%g %gh%gv%gh%gZ", x, y, w, h, -w);
    reach(g->reach, x, y, 0);
    reach(g->reach, x + w, y + h, 0);
    g->open = false;
}
void zeusGraphicsRoundRect(ZeusGraphics *g, float x, float y, float w, float h, float r) {
    r = fminf(r, fminf(fabsf(w), fabsf(h)) / 2);
    if (!(r > 0)) {
        zeusGraphicsRect(g, x, y, w, h);
        return;
    }
    start(g);
    put(&g->path, "M%g %gH%gA%g %g 0 0 1 %g %gV%gA%g %g 0 0 1 %g %gH%gA%g %g 0 0 1 %g %gV%gA%g %g 0 0 1 %g %gZ", x + r, y,
        x + w - r, r, r, x + w, y + r, y + h - r, r, r, x + w - r, y + h, x + r, r, r, x, y + h - r, y + r, r, r, x + r, y);
    reach(g->reach, x, y, 0);
    reach(g->reach, x + w, y + h, 0);
    g->open = false;
}
void zeusGraphicsEllipse(ZeusGraphics *g, float x, float y, float rx, float ry) {
    if (!(rx > 0 && ry > 0))
        return;
    start(g);
    put(&g->path, "M%g %gA%g %g 0 1 1 %g %gA%g %g 0 1 1 %g %gZ", x + rx, y, rx, ry, x - rx, y, rx, ry, x + rx, y);
    reach(g->reach, x - rx, y - ry, 0);
    reach(g->reach, x + rx, y + ry, 0);
    g->open = false;
}
void zeusGraphicsPoly(ZeusGraphics *g, const float *xy, size_t points, bool close) {
    if (!xy || points < 2)
        return;
    start(g);
    for (size_t i = 0; i < points; i++) {
        put(&g->path, i ? "L%g %g" : "M%g %g", xy[i * 2], xy[i * 2 + 1]);
        reach(g->reach, xy[i * 2], xy[i * 2 + 1], 0);
    }
    if (close)
        put(&g->path, "Z");
    g->open = !close;
}
static void painted(ZeusGraphics *g, float pad) {
    reach(g->box, g->reach[0], g->reach[1], pad);
    reach(g->box, g->reach[2], g->reach[3], pad);
    g->painted = g->dirty = true;
}
void zeusGraphicsFill(ZeusGraphics *g, uint32_t color) {
    if (!g->path.length)
        return;
    put(&g->svg, "<path d=\"%s\" fill=\"#%06x\" fill-opacity=\"%g\"/>", g->path.text, (unsigned)(color >> 8),
        (double)(color & 255) / 255);
    painted(g, 0);
}
void zeusGraphicsStroke(ZeusGraphics *g, uint32_t color, float width) {
    if (!g->path.length || !(width > 0))
        return;
    put(&g->svg, "<path d=\"%s\" fill=\"none\" stroke=\"#%06x\" stroke-opacity=\"%g\" stroke-width=\"%g\"/>", g->path.text,
        (unsigned)(color >> 8), (double)(color & 255) / 255, width);
    painted(g, width / 2);
}
ZeusVector zeusGraphicsScene(ZeusGraphics *g) {
    if (!g->dirty)
        return g->scene;
    g->dirty = false;
    Text svg = {0};
    if (g->svg.length)
        put(&svg, "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1280\" height=\"720\">%s</svg>", g->svg.text);
    /* A drawing in a batch not yet encoded is replaced in place. */
    if (svg.length && g->scene && zeusVectorReplaceSVG(g->scene, svg.text, svg.length)) {
    } else {
        zeusVectorRelease(g->scene);
        g->scene = svg.length ? zeusVectorFromSVG(svg.text, svg.length) : 0;
    }
    free(svg.text);
    return g->scene;
}
void zeusGraphicsBounds(const ZeusGraphics *g, float bounds[4]) {
    bool any = g->box[2] >= g->box[0];
    bounds[0] = any ? g->box[0] : 0, bounds[1] = any ? g->box[1] : 0;
    bounds[2] = any ? g->box[2] - g->box[0] : 0, bounds[3] = any ? g->box[3] - g->box[1] : 0;
}
