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
static int waiting;
static void loaded(WebPromise p,void *data) {
    WebBuffer b=webPromiseTakeBuffer(p);
    printf("%s: %llu\n",(const char*)data,(unsigned long long)(b?webBufferSize(b):webPromiseGetNumber(p)));
    webBufferRelease(b);
    if (!--waiting) webReady(0);
}
static void observe(WebPromise p,const char *name) {
    waiting++;
    if (!webPromiseThen(p,loaded,(void*)name)) exit(1);
    webPromiseRelease(p);
}
void webStartup(void) {
    observe(queryLocalFonts(),"font records");
    observe(fontDataBlob(0),"Noto Sans");
    observe(fetchByteLength("manifest.json"),"manifest size");
    observe(fetchRange("manifest.json",2,7),"range");
    observe(fetchArrayBuffer("manifest.json"),"manifest");
    observe(storageEstimate(),"storage used");
    observe(keyboardLayoutMapGet(KeyQ),"Q key label");
}
int main(void) {
    char language[16];
    navigatorLanguage(language, sizeof language);
    printf("hello from WebAssembly, language %s, %d by %d\n", language, (int)windowInnerWidth(), (int)windowInnerHeight());
    requestAnimationFrame(frame);
    return 0;
}
