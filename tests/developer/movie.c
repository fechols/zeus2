/* Exercise the shared C, C++ and Rust movie library on either Wasm ABI. */
#include <av1.h>
#include <string.h>
#include <web.h>

static ZeusFilm *movie;
static unsigned frames;
static bool subtitle;

static void update(double timestamp) {
    (void)timestamp;
    WCVideoFrame frame;
    if (zeusFilmUpdate(movie, &frame) != WC_OK) {
        consoleLog("Movie update failed");
        windowClose();
        return;
    }
    if (frame) {
        ++frames;
        wcVideoFrameClose(frame);
    }
    const char *text = zeusFilmSubtitle(movie, 0);
    if (text && !strcmp(text, "Zeus")) subtitle = true;
    if (!zeusFilmEnded(movie)) {
        requestAnimationFrame(update);
        return;
    }
    const char *language = zeusFilmLanguage(movie, false, 1);
    if (language && !strcmp(language, "es") && subtitle && frames && zeusFilmPosition(movie) >= 0.9)
        consoleLog("Native movie passed");
    zeusFilmClose(movie);
    windowClose();
}

static void loaded(WebPromise p, void *unused) {
    (void)unused;
    movie = zeusFilmTake(p);
    if (!movie) {
        consoleLog("Movie open failed");
        windowClose();
        return;
    }
    zeusFilmPlay(movie);
    requestAnimationFrame(update);
}

int main(void) {
    ZeusGpuMemory info;
    if (!zeusGpuMemory(&info) || !info.budget || info.available > info.budget) return 1;
    WebPromise p = zeusFilmOpen(waAudioContextCreate(), "movie.mkv", 1);
    webPromiseThen(p, loaded, NULL);
    webPromiseRelease(p);
    return 0;
}
