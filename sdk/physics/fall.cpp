#include <turbo.h>
#include <rapier.hpp>
#include <cstdio>

#define CHECK(x) do { if (!(x)) { consoleLog("failed " #x); webReady(1); co_return; } } while (0)

static zeus::Task load() {
    using namespace zeus::physics;
    zeus::rapier2d::World w;
    zeus::rapier3d::World v;
    Command edits[4]{};
    edits[0].op = ZP_OP_GRAVITY;
    edits[0].p[1] = -10;
    edits[1].op = ZP_OP_BODY;
    edits[1].id = 1;
    edits[1].p[1] = 4;
    edits[2].op = ZP_OP_COLLIDER;
    edits[2].kind = ZP_KIND_BALL;
    edits[2].a = 1;
    edits[2].params[0] = 0.5f;
    edits[3].op = ZP_OP_DEBUG;
    edits[3].a = 1;
    auto a = w.submit(edits, {}, 60);
    auto b = v.submit(edits, {}, 60);
    edits[1].p[1] = 100;
    auto x = co_await std::move(a);
    auto y = co_await std::move(b);
    ResultRecord results[4];
    CHECK(x && y && x->results(results) == 4 && !results[2].status);
    Frame f;
    BodyState s[1];
    char msg[64];
    CHECK(w.read(f, s) == 1 && f.tick == 60 && f.lines);
    std::snprintf(msg, sizeof msg, "Physics sample 2 %.5f", s[0].p[1]);
    consoleLog(msg);
    CHECK(v.read(f, s) == 1 && f.tick == 60 && f.lines);
    std::snprintf(msg, sizeof msg, "Physics sample 3 %.5f", s[0].p[1]);
    consoleLog(msg);
    auto saved = co_await w.snapshot();
    CHECK(saved);
    auto copy = saved->restore();
    CHECK(copy && (co_await copy.step()));
    CHECK(copy.read(f, s) == 1 && f.tick == 61);
    consoleLog("Physics CPP OK");
    webReady(0);
}
extern "C" void webStartup() { load(); }
int main() {
    if (turboCount() == 1) windowClose();
    return 0;
}
