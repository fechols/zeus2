/* Exercise the public Web Audio binding through a real frame loop. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <web.h>
#include <webaudio.h>
#ifdef ZEUS_TURBO
#include <turbo.h>
#else
static unsigned turboRank(void) { return 0; }
#endif

#define CHECK(test) do { if (!(test)) { fprintf(stderr, "audio line %d: %s\n", __LINE__, #test); exit(1); } } while (0)
static WAAudioContext context;
static WADecodePromise promise, bad;
static unsigned delivered, turn;
static bool submitted;
static void frame(double ms);

static void rejected(const char *name, void *user) {
    CHECK(turn && user == &bad && !strcmp(name, "EncodingError"));
    CHECK(waDecodePromiseGetState(bad) == WADecodePromise_Rejected);
    CHECK(!strcmp(waDecodePromiseGetError(bad), name));
    waDecodePromiseRelease(bad);
    ++delivered;
    requestAnimationFrame(frame);
}

static void decoded(WAAudioBuffer buffer, void *user) {
    CHECK(submitted && !delivered && user == &context);
    CHECK(waAudioBufferGetNumberOfChannels(buffer) == 2);
    CHECK(waAudioBufferGetSampleRate(buffer) == 48000 && waAudioBufferGetLength(buffer) == 9600);
    waRelease(buffer);
    ++delivered;
    bad = waBaseAudioContextDecodeAudioData(context, "bad", 3, NULL, rejected, &bad);
    CHECK(bad && waDecodePromiseGetState(bad) == WADecodePromise_Pending);
    waProcessEvents(); /* A nested dispatch cannot call rejected on this stack. */
    CHECK(delivered == 1);
    turn++;
}

static void frame(double ms) {
    (void)ms;
    if (delivered != 2 || waDecodePromiseGetState(promise) == WADecodePromise_Pending) {
        requestAnimationFrame(frame);
        return;
    }
    CHECK(waDecodePromiseGetState(promise) == WADecodePromise_Fulfilled);
    WAAudioBuffer buffer = waDecodePromiseTakeBuffer(promise);
    CHECK(buffer && !waDecodePromiseTakeBuffer(promise));
    waDecodePromiseRelease(promise);
    CHECK(waAudioBufferGetLength(buffer) == 9600);
    waRelease(buffer);
    printf("audio passed on rank %u\n", turboRank());
#ifdef ZEUS_TURBO
    unsigned done = 1;
    if (turboRank()) {
        CHECK(!turboSend(0, 3, &done, sizeof done));
        return;
    }
    if (turboCount() > 1) CHECK(!turboRecv(1, 3, &done, sizeof done, NULL));
#endif
    windowClose();
}

int main(void) {
    if (!turboRank()) context = waAudioContextCreate();
#ifdef ZEUS_TURBO
    CHECK(!turboBroadcast(0, 2, &context, sizeof context));
#endif
    size_t size;
    void *data = fetchArrayBuffer("tone.opus", &size);
    CHECK(context && data);
    WAAudioBuffer sync = waBaseAudioContextDecodeAudioData(context, data, size);
    CHECK(sync && waAudioBufferGetLength(sync) == 9600);
    waRelease(sync);
    WADecodePromise p = waBaseAudioContextDecodeAudioData(context, data, size, decoded, NULL, &context);
    CHECK(p && !delivered && waDecodePromiseGetState(p) == WADecodePromise_Pending);
    waDecodePromiseRelease(p);
    promise = waBaseAudioContextDecodeAudioData(context, data, size, NULL, NULL, NULL);
    CHECK(promise && !waDecodePromiseTakeBuffer(promise));
    memset(data, 0, size);
    free(data);
    /* No animation or input listeners keep this rank active. The SDK must
     * still dispatch decode completions after main returns. */
    submitted = true;
    return 0;
}
