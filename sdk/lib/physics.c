#include "promise.h"
#include <rapier/zeus_physics.h>
#include <math.h>
#include <pthread.h>

#define PHYSICS_IMPORT(name) __attribute__((import_module("zeus"), import_name(#name)))
PHYSICS_IMPORT(rapier2d_call) uint64_t zeus_rapier2d_call(uint32_t, const uint64_t *, uint32_t);
PHYSICS_IMPORT(rapier3d_call) uint64_t zeus_rapier3d_call(uint32_t, const uint64_t *, uint32_t);
PHYSICS_IMPORT(physics_next) uint32_t zeus_physics_next(void);
PHYSICS_IMPORT(physics_wait) uint32_t zeus_physics_wait(uint32_t, uint64_t *);

static _Thread_local uint32_t status;

uint64_t zeusPhysicsCall(uint32_t dim, uint32_t fn, const uint64_t *args, uint32_t count) {
    if (dim == 2) return zeus_rapier2d_call(fn, args, count);
    if (dim == 3) return zeus_rapier3d_call(fn, args, count);
    return (uint64_t)ZP_STATUS_INVALID << 32;
}
uint32_t zeusPhysicsStatus(void) { return status; }
uint32_t zeusPhysicsValue(uint32_t dim, uint32_t fn, const uint64_t *args, uint32_t count) {
    uint64_t result = zeusPhysicsCall(dim, fn, args, count);
    status = result >> 32;
    return (uint32_t)result;
}

uint32_t zeusPhysicsWait(uint32_t dim, ZpTicket ticket) {
    const uint64_t args[] = {ticket};
    for (;;) {
        uint32_t result = zeusPhysicsValue(dim, ZP_CALL_POLL, args, 1);
        if (status) return status;
        if (result != ZP_STATUS_PENDING) return result;
        __builtin_wasm_memory_atomic_wait32((int *)&status, 0, 50000);
    }
}

static ZpContact scratch;
static pthread_once_t once = PTHREAD_ONCE_INIT;
static int ready;
static void *worklet(void *arg) {
    (void)arg;
    uint64_t call[3];
    uint32_t result = 2;
    while (zeus_physics_wait(result, call)) {
        ZpHook callback = (ZpHook)(uintptr_t)call[0];
        callback((ZpContact *)(uintptr_t)call[1], (void *)(uintptr_t)call[2]);
        result = 1;
    }
    return NULL;
}
static void spawn(void) {
    pthread_t thread;
    pthread_attr_t attr;
    if (pthread_attr_init(&attr)) return;
    pthread_attr_setdetachstate(&attr, PTHREAD_CREATE_DETACHED);
    pthread_attr_setstacksize(&attr, 128 << 10);
    if (!zeus_physics_next()) { pthread_attr_destroy(&attr); return; }
    ready = !pthread_create(&thread, &attr, worklet, NULL);
    pthread_attr_destroy(&attr);
}
ZpTicket zeusPhysicsSetHook(uint32_t dim, uint32_t world, ZpHook hook, void *userdata) {
    if (hook) {
        pthread_once(&once, spawn);
        if (!ready) { status = ZP_STATUS_HOOK_FAILED; return 0; }
    }
    const uint64_t a[] = {world, (uintptr_t)hook, (uintptr_t)userdata, (uintptr_t)&scratch};
    return zeusPhysicsValue(dim, ZP_CALL_HOOK, a, 4);
}

void zeusPhysicsInterpolate(uint32_t dim, const ZpBodyState *s, float t, float p[4], float q[4]) {
    t = fminf(1, fmaxf(0, t));
    float dot = 0;
    for (int i = 0; i < 4; ++i) {
        p[i] = s->previous[i] + t * (s->p[i] - s->previous[i]);
        dot += s->rotation0[i] * s->q[i];
        q[i] = 0;
    }
    if (dim == 2) {
        q[0] = s->rotation0[0] + t * remainderf(s->q[0] - s->rotation0[0], 6.28318530718f);
    } else {
        float length = 0;
        for (int i = 0; i < 4; ++i) {
            q[i] = (1-t) * s->rotation0[i] + (dot < 0 ? -t : t) * s->q[i];
            length += q[i] * q[i];
        }
        if (length > 0) for (int i = 0; i < 4; ++i) q[i] /= sqrtf(length);
    }
}

static void drop2(uintptr_t ticket) {
    const uint64_t arg = ticket;
    zeusPhysicsCall(2, ZP_CALL_RELEASE, &arg, 1);
}
static void drop3(uintptr_t ticket) {
    const uint64_t arg = ticket;
    zeusPhysicsCall(3, ZP_CALL_RELEASE, &arg, 1);
}
static bool ready_ticket(WebPromise p) {
    const uint64_t arg = p->id;
    uint64_t result = zeusPhysicsCall(p->kind, ZP_CALL_POLL, &arg, 1);
    if (result == ZP_STATUS_PENDING) return false;
    if (result) {
        p->drop(p->id);
        __web_resolve(p, result == ZP_STATUS_BUSY ? WEB_BUSY :
            result == ZP_STATUS_CLOSED ? WEB_ABORTED : WEB_INVALID, 0, NULL);
    } else {
        __web_resolve(p, WEB_OK, p->id, p->drop);
    }
    return true;
}
WebPromise zeusPhysicsPromise(uint32_t dim, ZpTicket ticket) {
    if (dim != 2 && dim != 3) return __web_rejected(WEB_INVALID);
    if (!ticket) return __web_rejected(status == ZP_STATUS_FULL || status == ZP_STATUS_MEMORY ? WEB_QUOTA : WEB_INVALID);
    WebDrop drop = dim == 2 ? drop2 : drop3;
    WebPromise p = __web_new(ready_ticket);
    if (!p) { drop(ticket); return NULL; }
    p->id = ticket;
    p->kind = dim;
    p->drop = drop;
    return p;
}
ZpTicket zeusPhysicsTakeTicket(WebPromise promise, uint32_t dim) {
    if (dim != 2 && dim != 3) return 0;
    return (ZpTicket)__web_take(promise, dim == 2 ? drop2 : drop3);
}
