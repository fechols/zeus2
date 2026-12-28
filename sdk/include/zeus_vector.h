/* Zeus SVG Vector Graphics Co-Processor. Coordinates are in a 1280 by
 * 720 canvas, right and down from the top left. Colours are 0xRRGGBBAA. */
#ifndef ZEUS_VECTOR_H
#define ZEUS_VECTOR_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <webgpu/webgpu.h>
#ifdef __cplusplus
extern "C" {
#endif

typedef uint32_t ZeusVector;
typedef struct {
    float a, b, c, d, x, y;
} ZeusVectorTransform; /* ax+cy+x, bx+dy+y */
typedef struct {
    float x, y;
} ZeusVectorPoint;
typedef struct {
    uint32_t flags, seed;
    float width, intensity, persistence, bloom, jitter, falloff;
} ZeusVectorStyle;

#define ZEUS_VECTOR_STYLE_INIT {0, 0, 1, 1, 0, 0, 0, 0}
#define ZEUS_VECTOR_ADDITIVE 1u
#define ZEUS_VECTOR_LOAD 2u  /* composite over the existing texture */
#define ZEUS_VECTOR_RESET 4u /* clear phosphor history */
/* One sample a pixel, straight into the texture: no antialiasing, and with
 * LOAD no copy of the picture either. For batches that are mostly sprites. */
#define ZEUS_VECTOR_ALIASED 8u
#define ZEUS_VECTOR_RGB 0u
#define ZEUS_VECTOR_GREEN 16u
#define ZEUS_VECTOR_AMBER 32u
#define ZEUS_VECTOR_WHITE 48u

/* FromFile takes a drawing the packer compiled from SVG (a .zvg file of
 * the cartridge, fetched like any other): it is immutable. FromSVG copies
 * and compiles UTF-8 now. ReplaceSVG keeps the last valid drawing on
 * failure. Zero means failure, and zeusVectorError says why. */
ZeusVector zeusVectorFromFile(const void *bytes, size_t length);
ZeusVector zeusVectorFromSVG(const char *svg, size_t length);
bool zeusVectorReplaceSVG(ZeusVector scene, const char *svg, size_t length);
const char *zeusVectorError(void);
void zeusVectorRelease(ZeusVector scene);
uint32_t zeusVectorFindPart(ZeusVector scene, const char *id);

/* A batch is drawn into a texture of the game's, in the game's encoder.
 * Prepare once before play, for each format drawn to. BeginBatch starts a
 * list on the calling thread. Encode records it into an encoder with no
 * open pass, without submitting or presenting. */
bool zeusVectorPrepare(WGPUTextureFormat format);
bool zeusVectorBeginBatch(const ZeusVectorStyle *style, uint32_t clear);
bool zeusVectorEncode(WGPUCommandEncoder encoder, WGPUTexture destination);
/* The words left in the batch of at most 1 MiB. A draw takes 9, a part 10,
 * a line 7, and a path 5 and what its points take. */
size_t zeusVectorRoom(void);

/* Part transforms are in SVG viewport coordinates. Set before the next
 * draw of that scene. Tint multiplies RGBA, zero alpha hides the part. */
bool zeusVectorPart(ZeusVector scene, uint32_t part, const ZeusVectorTransform *transform, uint32_t tint);
bool zeusVectorDrawTransform(ZeusVector scene, const ZeusVectorTransform *transform, uint32_t tint);
bool zeusVectorDraw(ZeusVector scene, float x, float y, float radians, float scale);
bool zeusVectorLine(float x1, float y1, float x2, float y2, float width, uint32_t color);
bool zeusVectorPolyline(const ZeusVectorPoint *points, size_t count, float width, uint32_t color);
bool zeusVectorPolygon(const ZeusVectorPoint *points, size_t count, uint32_t color);
bool zeusVectorCircle(float x, float y, float radius, float width, uint32_t color); /* zero width fills */
bool zeusVectorBezier(float x0, float y0, float x1, float y1, float x2, float y2, float x3, float y3, float width,
                      uint32_t color);
bool zeusVectorPath(void);
bool zeusVectorMoveTo(float x, float y);
bool zeusVectorLineTo(float x, float y);
bool zeusVectorQuadTo(float cx, float cy, float x, float y);
bool zeusVectorCurveTo(float x1, float y1, float x2, float y2, float x, float y);
bool zeusVectorClose(void);
bool zeusVectorStroke(float width, uint32_t color);
bool zeusVectorFill(uint32_t color, bool evenOdd);

#ifdef __cplusplus
}
#endif
#endif
