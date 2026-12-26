/* The smallest cartridge: three frames, then close. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <web.h>

static int frames;
static void frame(double ms) {
    printf("frame %d at %.1f ms\n", ++frames, ms);
    fflush(stdout);
    if (frames == 3) windowClose();
    requestAnimationFrame(frame);
}
int main(void) {
    char language[16];
    navigatorLanguage(language, sizeof language);
    printf("hello from WebAssembly, language %s, %d by %d\n", language, (int)windowInnerWidth(), (int)windowInnerHeight());
    /* The console's fonts, and the start of the first one's file. */
    FontData fonts[4];
    const size_t count = queryLocalFonts(fonts, 4);
    for (size_t i = 0; i < count && i < 4; i++) {
        uint8_t tag[4] = { 0 };
        const int64_t size = fontDataBlob(i, 0, tag, sizeof tag);
        printf("font %s (%s, %s): %lld bytes, begins %02x%02x%02x%02x\n", fonts[i].postscriptName, fonts[i].family,
               fonts[i].style, (long long)size, tag[0], tag[1], tag[2], tag[3]);
    }
    /* A part of a file of the cartridge is the same bytes as in all of it. */
    size_t length;
    char *whole = fetchArrayBuffer("manifest.json", &length), part[8] = { 0 };
    const int64_t got = fetchRange("manifest.json", 2, part, 7);
    printf("manifest.json: %lld bytes, 7 from 2 \"%s\" %s, past the end %lld, missing %lld\n",
           (long long)fetchByteLength("manifest.json"), part,
           whole && got == 7 && !memcmp(whole + 2, part, 7) ? "match" : "DIFFER",
           (long long)fetchRange("manifest.json", length + 9, part, 7), (long long)fetchRange("none", 0, part, 7));
    free(whole);
    const StorageEstimate saves = storageEstimate();
    char key[8];
    keyboardLayoutMapGet(KeyQ, key, sizeof key);
    printf("saves %llu of %llu bytes, the Q key types \"%s\"\n", (unsigned long long)saves.usage,
           (unsigned long long)saves.quota, key);
    requestAnimationFrame(frame);
    return 0;
}
