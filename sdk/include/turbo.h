#ifndef ZEUS_TURBO_H
#define ZEUS_TURBO_H
#include <stdint.h>
#include <string.h>
#ifdef __cplusplus
extern "C" {
#endif

/* One program per physical core. Buffers are byte ranges in this rank.
 * Only the rank's main thread can issue messages. See sdk/README.md. */
#define TURBO_IMPORT(name) __attribute__((import_module("zeus"), import_name(name)))
TURBO_IMPORT("rank") unsigned turboRank(void);
TURBO_IMPORT("ranks") unsigned turboCount(void);
TURBO_IMPORT("frame_rank") int turboSetFrameRank(unsigned rank);
TURBO_IMPORT("turbo") int32_t zeus_turbo(uint32_t, uint32_t, uint32_t, void *, uint32_t, void *);
#undef TURBO_IMPORT

enum {
    TURBO_OK = 0, TURBO_AGAIN = -1, TURBO_INVALID = -2,
    TURBO_SIZE = -3, TURBO_CLOSED = -4, TURBO_LIMIT = -5,
    TURBO_FAULT = -6, TURBO_COMPLETED = 1, TURBO_SMALL = 4096, TURBO_SLOTS = 256
};
typedef int32_t turboRequest;
typedef struct { uint32_t peer, port, size; } turboStatus;

/* The peer is an exact CPU number. A successful try_send copies the
 * message before returning. A short receive leaves it in the queue. */
static inline int turboTrySend(unsigned dst, unsigned port, const void *p, uint32_t n) {
    return zeus_turbo(1, dst, port, (void *)p, n, NULL);
}
static inline int turboTryRecv(unsigned src, unsigned port, void *p, uint32_t n, turboStatus *s) {
    return zeus_turbo(2, src, port, p, n, s);
}
static inline int turboProbe(unsigned src, unsigned port, turboStatus *s) {
    return zeus_turbo(3, src, port, NULL, 0, s);
}

/* Positive request on success. Leave a send buffer unchanged and a
 * receive buffer untouched until its request completes. */
static inline turboRequest turboISend(unsigned dst, unsigned port, const void *p, uint32_t n) {
    return zeus_turbo(4, dst, port, (void *)p, n, NULL);
}
static inline turboRequest turboIRecv(unsigned src, unsigned port, void *p, uint32_t n) {
    return zeus_turbo(5, src, port, p, n, NULL);
}
/* Successful completion or a completed error consumes the request.
 * TURBO_AGAIN from test leaves it live. Status may be NULL. */
static inline int turboTest(turboRequest r, turboStatus *s) {
    return r <= 0 ? TURBO_INVALID : zeus_turbo(6, r, 0, NULL, 0, s);
}
static inline int turboRequestWait(turboRequest r, turboStatus *s) {
    return r <= 0 ? TURBO_INVALID : zeus_turbo(7, r, 0, NULL, 0, s);
}
static inline int turboWaitAny(const turboRequest *r, unsigned count, unsigned *index, turboStatus *s) {
    int i = zeus_turbo(8, 0, 0, (void *)r, count, NULL);
    if (i < 0) return i;
    *index = (unsigned)i;
    return turboRequestWait(r[i], s);
}
static inline int turboWaitAll(const turboRequest *r, unsigned count, turboStatus *s) {
    int first = 0;
    for (unsigned i = 0; i < count; i++) {
        int e = turboRequestWait(r[i], s ? s+i : NULL);
        if (e && !first) first = e;
    }
    return first;
}
static inline int turboBarrier(void) {
    return zeus_turbo(9, 0, 0, NULL, 0, NULL);
}
/* Cancel an unmatched request: TURBO_OK, and its buffer was not used. One
 * already matched is collected instead: TURBO_COMPLETED, or its error. */
static inline int turboCancel(turboRequest r) {
    int e = zeus_turbo(11, r, 0, NULL, 0, NULL);
    if (e != TURBO_AGAIN) return e;
    e = turboRequestWait(r, NULL);
    return e ? e : TURBO_COMPLETED;
}
static inline int turboSend(unsigned dst, unsigned port, const void *p, uint32_t n) {
    if (n <= TURBO_SMALL) return zeus_turbo(10, dst, port, (void *)p, n, NULL);
    turboRequest r = zeus_turbo(12, dst, port, (void *)p, n, NULL);
    return r < 0 ? r : turboRequestWait(r, NULL);
}
static inline int turboRecv(unsigned src, unsigned port, void *p, uint32_t n, turboStatus *s) {
    turboRequest r = turboIRecv(src, port, p, n);
    return r < 0 ? r : turboRequestWait(r, s);
}
static inline int turboSendRecv(unsigned dst, unsigned out_port, const void *out, uint32_t n,
                                unsigned src, unsigned in_port, void *in, uint32_t room, turboStatus *s) {
    turboRequest rx = turboIRecv(src, in_port, in, room);
    if (rx < 0) return rx;
    turboRequest tx = turboISend(dst, out_port, out, n);
    if (tx < 0) { turboCancel(rx); return tx; }
    int e = turboRequestWait(rx, s);
    if (e) { turboCancel(tx); return e; }
    return turboRequestWait(tx, NULL);
}

/* All ranks participate with the same root, port and byte count.
 * Use a separate port for each concurrent collective. */
static inline int turboBroadcast(unsigned root, unsigned port, void *data, uint32_t n) {
    if (root != turboRank()) return turboRecv(root, port, data, n, NULL);
    for (unsigned i = 0; i < turboCount(); i++) if (i != root) {
        int e = turboSend(i, port, data, n);
        if (e) return e;
    }
    return 0;
}
static inline int turboScatter(unsigned root, unsigned port, const void *all, void *part, uint32_t n) {
    if (n > UINT32_MAX / turboCount()) return TURBO_SIZE;
    if (root != turboRank()) return turboRecv(root, port, part, n, NULL);
    for (unsigned i = 0; i < turboCount(); i++) {
        const uint8_t *p = (const uint8_t *)all + i*n;
        if (i == root) memmove(part, p, n);
        else { int e = turboSend(i, port, p, n); if (e) return e; }
    }
    return 0;
}
static inline int turboGather(unsigned root, unsigned port, const void *part, void *all, uint32_t n) {
    if (n > UINT32_MAX / turboCount()) return TURBO_SIZE;
    if (root != turboRank()) return turboSend(root, port, part, n);
    for (unsigned i = 0; i < turboCount(); i++) {
        uint8_t *p = (uint8_t *)all + i*n;
        if (i == root) memmove(p, part, n);
        else { int e = turboRecv(i, port, p, n, NULL); if (e) return e; }
    }
    return 0;
}
/* Root's value first, then other ranks in increasing order. Only the
 * root needs a scratch buffer (n bytes) and a combine function. */
static inline int turboReduce(unsigned root, unsigned port, void *value, void *scratch, uint32_t n,
                              void (*combine)(void *, const void *, uint32_t)) {
    if (root != turboRank()) return turboSend(root, port, value, n);
    for (unsigned i = 0; i < turboCount(); i++) if (i != root) {
        int e = turboRecv(i, port, scratch, n, NULL);
        if (e) return e;
        combine(value, scratch, n);
    }
    return 0;
}
#ifdef __cplusplus
}
#endif
#endif
