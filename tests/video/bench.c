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
static void flushed(WCStatus status, void *user) {
    check(status, NULL);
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
static void feed(void *user) {
    while (!flushing && wcVideoDecoderGetDecodeQueueSize(decoder) < 6) {
        WCEncodedVideoChunk c;
        int result = av1Read(reader, &c);
        if (result < 0) check(-result, NULL);
        if (result) {
            check(wcVideoDecoderDecode(decoder, &c), NULL);
        } else {
            flushing = true;
            check(wcVideoDecoderFlush(decoder, flushed, NULL), NULL);
        }
    }
}
static void begin(void) {
    WCVideoDecoderConfig config;
    WCVideoDecoderInit init = {output, check, feed, NULL};
    frames = 0;
    flushing = false;
    decoder = wcVideoDecoderCreate(&init);
    start = performanceNow();
    check(av1Open(files[index], &reader, &config), NULL);
    config.maxDecodeThreads = DECODE_THREADS;
    check(wcVideoDecoderConfigure(decoder, &config), NULL);
    feed(NULL);
}
int main(void) {
    begin();
    return 0;
}
