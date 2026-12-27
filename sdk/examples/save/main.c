/* Checkpoint during play. The final save continues after pagehide returns. */
#include <stdio.h>
#include <web.h>
typedef struct Progress {
    uint32_t version, runs;
    double seconds;
} Progress;
static Progress progress = {.version = 1};
static double last;

static void written(WebPromise p, void *closing) {
    if (closing)
        printf("saved on pagehide: %s\n", webPromiseGetError(p) ? "NO" : "yes");
    else if (webPromiseGetError(p))
        consoleLog("checkpoint failed");
    fflush(stdout);
}
static void folder(WebPromise p, void *closing) {
    if (webPromiseGetError(p)) {
        written(p, closing);
        return;
    }
    WebBuffer bytes = webBufferCopy(&progress, sizeof progress);
    WebPromise write = createWritable("slots/1", bytes);
    webBufferRelease(bytes);
    webPromiseThen(write, written, closing);
    webPromiseRelease(write);
}
static void save(bool closing) {
    WebPromise p = getDirectoryHandle("slots");
    webPromiseThen(p, folder, closing ? &progress : NULL);
    webPromiseRelease(p);
}
static void closing(const Event *event) {
    (void)event;
    save(true);
}
static void frame(double ms) {
    progress.seconds += (ms - last) / 1000;
    last = ms;
    static int frames;
    if (++frames % 600 == 0)
        save(false);
    if (frames == 3)
        windowClose();
    requestAnimationFrame(frame);
}
static void loaded(WebPromise p, void *data) {
    (void)data;
    WebBuffer b = webPromiseTakeBuffer(p);
    Progress saved;
    if (webBufferSize(b) == sizeof saved && webBufferRead(b, 0, &saved, sizeof saved) == sizeof saved &&
        saved.version == progress.version)
        progress = saved;
    webBufferRelease(b);
    webReady(webPromiseGetError(p) != WEB_OK && webPromiseGetError(p) != WEB_NOT_FOUND);
}
void webStartup(void) {
    WebPromise p = getFile("slots/1");
    webPromiseThen(p, loaded, NULL);
    webPromiseRelease(p);
}
int main(void) {
    printf("played %u times\n", ++progress.runs);
    fflush(stdout);
    addEventListener(EVENT_PAGEHIDE, closing);
    requestAnimationFrame(frame);
    return 0;
}
