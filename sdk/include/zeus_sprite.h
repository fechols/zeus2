/* Zeus sprites: rectangles of the game's own textures, drawn in a vector
 * batch (zeus_vector.h) among its drawings, in the order given. Here too are
 * the pieces a PixiJS-style layer is made of: sprite sheets, bitmap fonts,
 * nine-slice borders and a path builder (pixi.hpp for C++, zeus::pixi for
 * Rust). The canvas is 1280 by 720 whatever the texture drawn to, and
 * colours are 0xRRGGBBAA. */
#ifndef ZEUS_SPRITE_H
#define ZEUS_SPRITE_H
#include <zeus_vector.h>
#ifdef __cplusplus
extern "C" {
#endif

/* One sprite: where the unit square goes (a point (s, t) of it to
 * (a*s + c*t + x, b*s + d*t + y)), the rectangle of the texture over it,
 * from 0 to 1 across the texture, and a tint that multiplies its pixels. */
typedef struct ZeusSprite {
    float a, b, c, d, x, y;
    float u, v, w, h;
    uint32_t tint;
} ZeusSprite;

#define ZEUS_SPRITE_NEAREST 1u       /* pixels as they are, not smoothed */
#define ZEUS_SPRITE_REPEAT 2u        /* the texture again past its edge */
#define ZEUS_SPRITE_PREMULTIPLIED 4u /* colour already times alpha, as a texture this device drew */
#define ZEUS_SPRITE_NORMAL 0u
#define ZEUS_SPRITE_ADD 16u
#define ZEUS_SPRITE_MULTIPLY 32u
#define ZEUS_SPRITE_SCREEN 48u

/* The pipelines for sprites and drawings in batches of this style, made
 * before play: `style` is a batch's flags (ZEUS_VECTOR_ALIASED or 0). */
bool zeusSpritePrepare(WGPUTextureFormat format, uint32_t style);
/* Room for `count` more sprites of a texture in the batch begun with
 * zeusVectorBeginBatch, to be filled in before the next call here or in
 * zeus_vector.h. NULL if they do not fit: encode the batch and begin
 * another with ZEUS_VECTOR_LOAD. The texture is a 2D one with
 * WGPUTextureUsage_TextureBinding, other than the one drawn to, and lives
 * until the batch is submitted. */
ZeusSprite *zeusSpriteAdd(WGPUTexture texture, uint32_t flags, size_t count);
bool zeusSpriteDraw(WGPUTexture texture, uint32_t flags, const ZeusSprite *sprites, size_t count);

/* A rectangle (x, y, w, h) under the transform m = {a, b, c, d, tx, ty}. */
static inline void zeusSpritePlace(ZeusSprite *s, const float m[6], float x, float y, float w, float h) {
    s->a = m[0] * w, s->b = m[1] * w, s->c = m[2] * h, s->d = m[3] * h;
    s->x = m[0] * x + m[2] * y + m[4], s->y = m[1] * x + m[3] * y + m[5];
}
/* A rectangle with a border that keeps its size: up to nine sprites of a
 * texture's frame (u, v, w, h from 0 to 1, and its size in pixels), with
 * `left`, `top`, `right` and `bottom` pixels of it kept at the edges.
 * Returns how many were written. */
size_t zeusSpriteNineSlice(ZeusSprite out[9], const float m[6], float x, float y, float width, float height,
                           const float frame[4], float pixelWidth, float pixelHeight, float left, float top,
                           float right, float bottom, uint32_t tint);

/* ---- Sprite sheets: TexturePacker's JSON, as PixiJS reads it ------------ */
typedef struct ZeusSheetFrame {
    const char *name;
    float x, y, w, h;                         /* in the image; w and h before rotation */
    float sourceX, sourceY, sourceW, sourceH; /* where it was in the picture it was trimmed from */
    float anchorX, anchorY;                   /* -1 where none is given */
    bool rotated, trimmed;
} ZeusSheetFrame;
typedef struct ZeusSheetAnimation {
    const char *name;
    const uint32_t *frames;
    size_t count;
} ZeusSheetAnimation;
typedef struct ZeusSheet {
    const char *image; /* meta.image */
    float width, height, scale;
    const ZeusSheetFrame *frames;
    size_t frameCount;
    const ZeusSheetAnimation *animations;
    size_t animationCount;
} ZeusSheet;
const ZeusSheet *zeusSheetParse(const char *json, size_t length); /* NULL if it is not one */
void zeusSheetFree(const ZeusSheet *sheet);

/* ---- Bitmap fonts: AngelCode BMFont, text or XML ------------------------- */
typedef struct ZeusFontChar {
    uint32_t id, page;
    float x, y, width, height, xoffset, yoffset, xadvance;
} ZeusFontChar;
typedef struct ZeusFontKerning {
    uint32_t first, second;
    float amount;
} ZeusFontKerning;
typedef struct ZeusFont {
    char face[64];
    float size, lineHeight, base, scaleW, scaleH;
    const char *const *pages; /* each page's image file */
    size_t pageCount;
    const ZeusFontChar *chars; /* in order of id */
    size_t charCount;
    const ZeusFontKerning *kernings;
    size_t kerningCount;
} ZeusFont;
const ZeusFont *zeusFontParse(const char *text, size_t length);
void zeusFontFree(const ZeusFont *font);
const ZeusFontChar *zeusFontChar(const ZeusFont *font, uint32_t codepoint);
/* One character of laid out text: where it goes, and its pixels in its page. */
typedef struct ZeusGlyph {
    float x, y, w, h;
    float u, v, uw, vh;
    uint32_t page;
} ZeusGlyph;
/* Lays UTF-8 out from (0, 0), `scale` times the font's own size. Lines
 * break at '\n', and at spaces past `wrapWidth` if that is not zero.
 * `align` is 0 for left, 0.5 for centre and 1 for right. Writes up to
 * `room` glyphs and returns how many the text has. */
size_t zeusFontLayout(const ZeusFont *font, const char *text, size_t length, float scale, float letterSpacing,
                      float wrapWidth, float align, ZeusGlyph *out, size_t room, float *width, float *height);

/* ---- Graphics: shapes kept as one drawing -------------------------------- */
/* Shapes add to a path. Fill and Stroke paint it, and the next shape starts
 * a new one. Scene compiles what was painted since the last call, on this
 * thread, and gives the drawing for zeusVectorDrawTransform: 0 when there
 * is nothing, or the SVG was refused. */
typedef struct ZeusGraphics ZeusGraphics;
ZeusGraphics *zeusGraphicsCreate(void);
void zeusGraphicsDestroy(ZeusGraphics *g);
void zeusGraphicsClear(ZeusGraphics *g);
void zeusGraphicsMoveTo(ZeusGraphics *g, float x, float y);
void zeusGraphicsLineTo(ZeusGraphics *g, float x, float y);
void zeusGraphicsQuadTo(ZeusGraphics *g, float cx, float cy, float x, float y);
void zeusGraphicsCurveTo(ZeusGraphics *g, float x1, float y1, float x2, float y2, float x, float y);
void zeusGraphicsArc(ZeusGraphics *g, float x, float y, float radius, float start, float end, bool counterclockwise);
void zeusGraphicsClose(ZeusGraphics *g);
void zeusGraphicsRect(ZeusGraphics *g, float x, float y, float w, float h);
void zeusGraphicsRoundRect(ZeusGraphics *g, float x, float y, float w, float h, float radius);
void zeusGraphicsEllipse(ZeusGraphics *g, float x, float y, float rx, float ry);
void zeusGraphicsPoly(ZeusGraphics *g, const float *xy, size_t points, bool close);
void zeusGraphicsFill(ZeusGraphics *g, uint32_t color);
void zeusGraphicsStroke(ZeusGraphics *g, uint32_t color, float width);
ZeusVector zeusGraphicsScene(ZeusGraphics *g);
/* What was painted lies within x, y, width, height (all zero when empty). */
void zeusGraphicsBounds(const ZeusGraphics *g, float bounds[4]);

#ifdef __cplusplus
}
#endif
#endif
