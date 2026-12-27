/* Compress each format and hand its shared result directly to the decoder. */
#include <web.h>
#include <stdlib.h>
#include <string.h>
static const char text[] = "A cartridge can keep playing while bytes are compressed.";
static int remaining = 5;
static void checked(WebPromise p, void *unused) {
    (void)unused;
    char out[sizeof text];
    WebBuffer b = webPromiseTakeBuffer(p);
    if (webBufferRead(b, 0, out, sizeof out) != sizeof text || memcmp(out, text, sizeof text))
        exit(1);
    webBufferRelease(b);
    if (!--remaining) {
        consoleLog("compression: all well");
        webReady(0);
    }
}
static void packed(WebPromise p, void *user) {
    WebBuffer b = webPromiseTakeBuffer(p);
    WebPromise back = decompressArrayBuffer((CompressionFormat)(uintptr_t)user, b);
    webBufferRelease(b);
    webPromiseThen(back, checked, NULL);
    webPromiseRelease(back);
}
void webStartup(void) {
    WebBuffer b = webBufferCopy(text, sizeof text);
    for (int i = 0; i < 4; i++) {
        WebPromise p = compressArrayBuffer(i, b);
        webPromiseThen(p, packed, (void *)(uintptr_t)i);
        webPromiseRelease(p);
    }
    CompressionStream stream = compressionStream(COMPRESSION_FORMAT_ZSTD);
    WebPromise read = streamRead(stream, 4096);
    webPromiseThen(read, packed, (void *)(uintptr_t)COMPRESSION_FORMAT_ZSTD);
    webPromiseRelease(read);
    webPromiseRelease(streamWrite(stream, b));
    webPromiseRelease(streamClose(stream));
    webPromiseRelease(streamCancel(stream));
    webBufferRelease(b);
}
int main(void) {
    return 0;
}
