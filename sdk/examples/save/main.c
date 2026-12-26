/* Saves: read what the last run left, change it, and write it when the
 * console says the game is closing. Each player has their own copy. */
#include <stdio.h>
#include <web.h>

/* What is kept. A version first, so a later build can tell an old save. */
typedef struct Progress {
    uint32_t version;
    uint32_t runs;
    double seconds;
} Progress;
static Progress progress = { .version = 1 };
static double last;

static bool save(void) {
    /* A file in a folder needs the folder first. */
    return getDirectoryHandle("slots") && createWritable("slots/1", &progress, sizeof progress);
}
/* The game is closing (quit, restart, a time limit): there is a moment to save. */
static void closing(const Event *event) {
    (void)event;
    printf("saved on pagehide: %s\n", save() ? "yes" : "NO");
    fflush(stdout);
}
static void frame(double ms) {
    progress.seconds += (ms - last) / 1000;
    last = ms;
    /* A crash or a power cut tells nobody: checkpoint as well, now and then. */
    static int frames;
    if (++frames % 600 == 0 && !save()) consoleLog("checkpoint failed");
    if (frames == 3) windowClose();
    requestAnimationFrame(frame);
}
int main(void) {
    Progress saved;
    /* -1 is no such file: a first run. Any other size is not this build's. */
    const int64_t size = getFile("slots/1", &saved, sizeof saved);
    if (size == sizeof saved && saved.version == progress.version) progress = saved;
    else if (size >= 0) consoleLog("an older save is left alone and not read");
    progress.runs++;
    const StorageEstimate space = storageEstimate();
    printf("played %u times, %.1f seconds; saves use %llu of %llu bytes\n", progress.runs, progress.seconds,
           (unsigned long long)space.usage, (unsigned long long)space.quota);
    fflush(stdout);
    addEventListener(EVENT_PAGEHIDE, closing);
    requestAnimationFrame(frame);
    return 0;
}
