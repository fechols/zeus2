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
static WebPromise promise, bad;
static unsigned delivered, turn;
static bool submitted;
static void frame(double ms);

static void rejected(WebPromise p, void *user) {
    CHECK(turn && user == &bad && p==bad);
    CHECK(webPromiseGetState(p) == WEB_REJECTED && webPromiseGetError(p)==WEB_ENCODING);
    webPromiseRelease(bad);
    ++delivered;
    requestAnimationFrame(frame);
}

static void decoded(WebPromise p, void *user) {
    WAAudioBuffer buffer=webPromiseTakeAudioBuffer(p);
    CHECK(submitted && !delivered && user == &context);
    CHECK(waAudioBufferGetNumberOfChannels(buffer) == 2);
    CHECK(waAudioBufferGetSampleRate(buffer) == 48000 && waAudioBufferGetLength(buffer) == 9600);
    waRelease(buffer);
    ++delivered;
    WebBuffer b=webBufferCopy("bad",3);
    bad = waBaseAudioContextDecodeAudioData(context, b);
    webBufferRelease(b);
    CHECK(webPromiseThen(bad,rejected,&bad));
    CHECK(bad && webPromiseGetState(bad) == WEB_PENDING);
    webProcessEvents(); /* A nested dispatch cannot call rejected on this stack. */
    CHECK(delivered == 1);
    turn++;
}

#ifdef ZEUS_TURBO
static void wait_for_peer(double ms) {
    (void)ms;
    unsigned done = 0;
    // The other rank may need another animation turn to finish decoding.
    // Blocking the presenter here also blocks those future turns.
    int result = turboTryRecv(1, 3, &done, sizeof done, NULL);
    if (result == TURBO_AGAIN) {
        requestAnimationFrame(wait_for_peer);
        return;
    }
    CHECK(result == TURBO_OK && done == 1);
    windowClose();
}
#endif

static void frame(double ms) {
    (void)ms;
    if (delivered != 2 || webPromiseGetState(promise) == WEB_PENDING) {
        requestAnimationFrame(frame);
        return;
    }
    CHECK(webPromiseGetState(promise) == WEB_FULFILLED);
    WAAudioBuffer buffer = webPromiseTakeAudioBuffer(promise);
    CHECK(buffer && !webPromiseTakeAudioBuffer(promise));
    webPromiseRelease(promise);
    CHECK(waAudioBufferGetLength(buffer) == 9600);
    waRelease(buffer);
    printf("audio passed on rank %u\n", turboRank());
#ifdef ZEUS_TURBO
    unsigned done = 1;
    if (turboRank()) {
        CHECK(!turboSend(0, 3, &done, sizeof done));
        return;
    }
    if (turboCount() > 1) {
        wait_for_peer(ms);
        return;
    }
#else
    /* A released context is gone at once: the next can be made. */
    for (int i = 0; i < 8; i++) {
        waRelease(context);
        CHECK((context = waAudioContextCreate()));
    }
#endif
    windowClose();
}

static void loaded(WebPromise input, void *user) {
    (void)user;
    WebBuffer data=webPromiseTakeBuffer(input);
    CHECK(context && data);
    WebPromise p = waBaseAudioContextDecodeAudioData(context, data);
    CHECK(webPromiseThen(p, decoded, &context));
    CHECK(p && !delivered && webPromiseGetState(p) == WEB_PENDING);
    webPromiseRelease(p);
    promise = waBaseAudioContextDecodeAudioData(context, data);
    CHECK(promise && !webPromiseTakeAudioBuffer(promise));
    webBufferRelease(data);
    submitted=true;
}
int main(void) {
    if (!turboRank()) context = waAudioContextCreate();
#ifdef ZEUS_TURBO
    CHECK(!turboBroadcast(0, 2, &context, sizeof context));
#endif
    WebPromise input=fetchArrayBuffer("tone.opus");
    CHECK(webPromiseThen(input,loaded,NULL));
    webPromiseRelease(input);
    /* No animation or input listeners keep this rank active. The SDK must
     * still dispatch decode completions after main returns. */
    return 0;
}
