/* End-to-end compressed packet throughput, including cartridge range reads,
 * callback dispatch and frame release. No presentation or color conversion. */
#include <av1.h>
#include <stdio.h>
#include <stdlib.h>
#include <web.h>

#ifndef DECODE_THREADS
#define DECODE_THREADS 0
#endif

static WCVideoDecoder decoder;
static AV1Reader *reader;
static unsigned frames, index;
static double start;
static bool flushing;
static const char *files[] = {"480.ivf", "720.ivf", "1080.ivf", "2160.ivf"};

static void check(WCStatus status, void *user) {
    if (status) {
        fprintf(stderr, "%s status %d\n", files[index], status);
        exit(1);
    }
}
static void output(WCVideoFrame f, void *user) {
    frames++;
    wcVideoFrameClose(f);
}
static void begin(void);
static void then(WebPromise p, WebCallback cb) {
    if (!webPromiseThen(p, cb, NULL)) exit(1);
    webPromiseRelease(p);
}
static void flushed(WebPromise p, void *user) {
    if (webPromiseGetError(p)) exit(1);
    double elapsed = performanceNow() - start;
    printf("%s: %u frames in %.1f ms, %.2f fps\n", files[index], frames, elapsed, frames * 1000 / elapsed);
    if (frames != 48) exit(2);
    wcVideoDecoderClose(decoder);
    av1Close(reader);
    if (++index < 4) begin();
    else {
        printf("bench complete\n");
        windowClose();
    }
}
static bool reading;
static void feed(void *user);
static void read_chunk(WebPromise p, void *user) {
    WCEncodedVideoChunk c;
    reading = false;
    check(av1Status(p), NULL);
    if (av1GetChunk(p, &c)) {
        check(wcVideoDecoderDecode(decoder, &c), NULL);
        feed(NULL);
    } else {
        flushing = true;
        then(wcVideoDecoderFlush(decoder), flushed);
    }
}
static void feed(void *user) {
    if (!flushing && !reading && wcVideoDecoderGetDecodeQueueSize(decoder) < 6) {
        reading = true;
        then(av1Read(reader), read_chunk);
    }
}
static void opened(WebPromise p, void *user) {
    WCVideoDecoderConfig config;
    check(av1Status(p), NULL);
    reader = av1TakeReader(p, &config);
    config.maxDecodeThreads = DECODE_THREADS;
    check(wcVideoDecoderConfigure(decoder, &config), NULL);
    feed(NULL);
}
static void begin(void) {
    WCVideoDecoderInit init = {output, check, feed, NULL};
    frames = 0;
    flushing = false;
    decoder = wcVideoDecoderCreate(&init);
    start = performanceNow();
    then(av1Open(files[index]), opened);
}
int main(void) {
    begin();
    return 0;
}
