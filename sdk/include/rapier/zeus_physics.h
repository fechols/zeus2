#pragma once
#include "records.h"
#include <stddef.h>
#include <webpromise.h>
#ifdef __cplusplus
extern "C" {
#endif
/* Handles are scoped to the calling address space. Error is thread-local. */
typedef uint32_t ZpTicket;
typedef void (*ZpHook)(ZpContact *contact, void *userdata);
uint64_t zeusPhysicsCall(uint32_t dim, uint32_t fn, const uint64_t *args, uint32_t count);
uint32_t zeusPhysicsStatus(void);
uint32_t zeusPhysicsValue(uint32_t dim, uint32_t fn, const uint64_t *args, uint32_t n);
/* Transfers the ticket to the promise. Take it once on success. */
WebPromise zeusPhysicsPromise(uint32_t dim, ZpTicket ticket);
ZpTicket zeusPhysicsTakeTicket(WebPromise promise, uint32_t dim);
uint32_t zeusPhysicsWait(uint32_t dim, ZpTicket ticket);
ZpTicket zeusPhysicsSetHook(uint32_t dim, uint32_t world, ZpHook hook, void *userdata);
void zeusPhysicsInterpolate(uint32_t dim, const ZpBodyState *state, float alpha, float p[4], float q[4]);
#ifdef __cplusplus
}
#endif
