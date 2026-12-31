#include <turbo.h>
#include <rapier/rapier2d.h>
#include <rapier/rapier3d.h>
#include <stdatomic.h>
#include <stdio.h>
#include <web.h>

static atomic_uint calls;
static void filter(ZpContact *c, void *arg) {
    if (arg == &calls) atomic_fetch_add(&calls, 1);
    c->accept = 0;
}

#define CHECK(x) do { if (!(x)) { consoleLog("failed " #x); return 1; } } while (0)
int main(void) {
    ZpCommand edits[] = {
        {.op=ZP_OP_GRAVITY, .p={0,-10}},
        {.op=ZP_OP_BODY, .id=1, .p={0,4}},
        {.op=ZP_OP_COLLIDER, .a=1, .kind=ZP_KIND_BALL, .params={0.5f}},
        {.op=ZP_OP_DEBUG, .a=1}
    };
    R2World *w = r2NewWorld();
    R3World *other = r3NewWorld();
    CHECK(w && other);
    ZpTicket a = r2ZeusSubmit(w, edits, 4, NULL, 0, 60);
    ZpTicket b = r3ZeusSubmit(other, edits, 4, NULL, 0, 60);
    edits[1].p[1] = 100;
    CHECK(a && b && !r2ZeusWait(a) && !r3ZeusWait(b));
    ZpResultRecord results[4];
    CHECK(r2ZeusResults(a, results, 4) == 4 && !results[2].status);
    CHECK(!r2ZeusRelease(a) && !r3ZeusRelease(b));
    ZpFrame frame;
    ZpBodyState s;
    char msg[64];
    CHECK(r2ZeusRead(w, &frame, &s, 1) == 1 && frame.tick == 60 && frame.lines);
    snprintf(msg, sizeof msg, "Physics sample 2 %.5f", s.p[1]);
    consoleLog(msg);
    CHECK(r3ZeusRead(other, &frame, &s, 1) == 1 && frame.tick == 60 && frame.lines);
    snprintf(msg, sizeof msg, "Physics sample 3 %.5f", s.p[1]);
    consoleLog(msg);
    WebPromise promise = r3ZeusPromise(r3ZeusCapture(other));
    CHECK(promise);
    while (webPromiseGetState(promise) == WEB_PENDING) webProcessEvents();
    CHECK(webPromiseGetState(promise) == WEB_FULFILLED);
    b = r3ZeusTakeTicket(promise);
    CHECK(b && !r3ZeusTakeTicket(promise));
    webPromiseRelease(promise);
    R3World *copy = r3ZeusRestore(b);
    CHECK(copy && !r3ZeusRelease(b));
    b = r3ZeusTicks(copy, 1);
    CHECK(b && !r3ZeusWait(b) && !r3ZeusRelease(b));
    CHECK(r3ZeusRead(copy, &frame, &s, 1) == 1 && frame.tick == 61);
    CHECK(!r3FreeWorld(copy) && !r3FreeWorld(other));

    a = r2ZeusSetHook(w, filter, &calls);
    CHECK(a && !r2ZeusWait(a) && !r2ZeusRelease(a));
    ZpCommand obstacle = {.op=ZP_OP_COLLIDER, .kind=ZP_KIND_BALL,
                          .flags=ZP_FLAG_HOOKS, .p={0,-1.5f}, .params={1}};
    a = r2ZeusSubmit(w, &obstacle, 1, NULL, 0, 1);
    CHECK(a && !r2ZeusWait(a) && !r2ZeusRelease(a));
    CHECK(atomic_load(&calls));
    a = r2ZeusSetHook(w, NULL, NULL);
    CHECK(a && !r2ZeusWait(a) && !r2ZeusRelease(a));
    CHECK(!r2FreeWorld(w));
    consoleLog("Physics C OK");
    if (turboCount() == 1) windowClose();
    return 0;
}
