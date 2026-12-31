/* Input has event logging but no picture. Draw Spin so the console can
 * map window locations into cartridge pixels before dispatching clicks. */
#define main input_main
#define frame input_frame
#include "input/main.c"
#undef main
#undef frame
#define main spin_main
#include "spin/main.c"
#undef main
#include <string.h>

/* The live test window can also receive real keyboard input. Only log the
 * probe's expected key, and never record unrelated text. */
static void probe_key(const Event *event) {
    if (event->keyboard.code == KeyA && !strcmp(event->keyboard.key, "a"))
        key(event);
}

int main(void) {
    printf("Zeus input probe started\n");
    addEventListener(EVENT_KEYDOWN, probe_key);
    addEventListener(EVENT_KEYUP, probe_key);
    addEventListener(EVENT_POINTERDOWN, pointer);
    addEventListener(EVENT_POINTERUP, pointer);
    return spin_main();
}
