#include "promise.h"
#include <stdlib.h>
#include <string.h>

__attribute__((import_module("web.v2"), import_name("operation"))) extern uint64_t
operation(uint32_t op, uint32_t key, const void *at, size_t n, uint64_t offset, uint64_t arg);

WebBuffer webBufferCopy(const void *data, size_t n) {
    return data || !n ? operation(1, 0, data, n, 0, 0) : 0;
}
WebBuffer webBufferRetain(WebBuffer b) {
    return operation(2, b, NULL, 0, 0, 0);
}
void webBufferRelease(WebBuffer b) {
    if (b)
        operation(3, b, NULL, 0, 0, 0);
}
size_t webBufferSize(WebBuffer b) {
    return operation(4, b, NULL, 0, 0, 0);
}
size_t webBufferRead(WebBuffer b, size_t off, void *to, size_t n) {
    return to ? operation(5, b, to, n, off, 0) : 0;
}
bool webBufferAppend(WebBufferBuilder *b, const void *p, size_t n) {
    if (!n)
        return true;
    if (!p || n > SIZE_MAX - b->length)
        return false;
    size_t size = b->length + n;
    if (size > b->capacity) {
        size_t cap = size > SIZE_MAX / 2 ? size : size * 2;
        void *more = realloc(b->data, cap);
        if (!more)
            return false;
        b->capacity = cap;
        b->data = more;
    }
    memcpy((char *)b->data + b->length, p, n);
    b->length = size;
    return true;
}
void webBufferDiscard(WebBufferBuilder *b) {
    free(b->data);
    *b = (WebBufferBuilder){0};
}
WebBuffer webBufferFinish(WebBufferBuilder *b) {
    WebBuffer out = webBufferCopy(b->data, b->length);
    if (out)
        webBufferDiscard(b);
    return out;
}
static void dropBuffer(uintptr_t b) {
    webBufferRelease(b);
}
_Thread_local WebPromise __web_first;
static _Thread_local WebPromise last;
static _Thread_local bool dispatching, closing;
bool __web_defer_close(void) {
    if (dispatching)
        closing = true;
    return dispatching;
}
extern void windowClose(void);
static void enqueue(WebPromise p) {
    p->next = NULL;
    if (last)
        last->next = p;
    else
        __web_first = p;
    last = p;
}
WebPromise __web_new(WebPoll poll) {
    WebPromise p = calloc(1, sizeof *p);
    if (p) {
        p->refs = 2;
        p->poll = poll;
        enqueue(p);
    }
    return p;
}
void __web_resolve(WebPromise p, WebError error, uint64_t result, WebDrop drop) {
    p->error = error;
    p->value = result;
    p->drop = drop;
    p->ready = true;
}
static bool collect(WebPromise p) {
    uint64_t words[3] = {WEB_ABORTED, 0, 0};
    if (operation(0, p->id, words, 0, 0, 0) == 1)
        return false;
    __web_resolve(p, words[0], words[1], words[0] ? NULL : words[2] ? dropBuffer : p->drop);
    return true;
}
static bool surface_poll(WebPromise p) {
    uint64_t result = __web_prepare_call(PREP_POLL_SURFACE, &p->id, 1);
    if (!result) return false;
    __web_resolve(p, result >> 32, 0, NULL);
    return true;
}
/* Reserve the SDK reference before posting work. The upper word is an
   immediate rejection. Otherwise the host returns an owned result ticket. */
WebPromise __web_prepare(uint32_t op, const uint64_t *args, size_t count, WebDrop drop) {
    WebPromise p = __web_new(op == PREP_CONFIGURE_SURFACE ? surface_poll : collect);
    if (!p) return NULL;
    uint64_t ticket = __web_prepare_call(op, args, count);
    if (!ticket || ticket >> 32)
        __web_resolve(p, ticket ? ticket >> 32 : WEB_QUOTA, 0, NULL);
    else {
        p->kind = op;
        p->id = ticket;
        p->drop = drop;
    }
    return p;
}
WebPromise __web_rejected(WebError error) {
    WebPromise p = __web_new(NULL);
    if (p)
        __web_resolve(p, error, 0, NULL);
    return p;
}
WebPromise __web_ticket(uint32_t id) {
    WebPromise p = __web_new(collect);
    if (p) {
        p->id = id;
        if (!id)
            __web_resolve(p, WEB_QUOTA, 0, NULL);
    }
    return p;
}
WebPromise __web_submit(unsigned op, uint32_t key, const char *path, uint64_t offset, uint64_t arg) {
    WebPromise p = __web_new(collect);
    if (p) {
        p->id = operation(op, key, path, path ? strlen(path) : 0, offset, arg);
        if (!p->id)
            __web_resolve(p, WEB_QUOTA, 0, NULL);
    }
    return p;
}
uint32_t __web_stream(unsigned op, unsigned format) {
    return operation(op, format, NULL, 0, 0, 0);
}
WebPromiseState webPromiseGetState(WebPromise p) {
    return p ? p->state : WEB_REJECTED;
}
WebError webPromiseGetError(WebPromise p) {
    return !p ? WEB_QUOTA : p->state == WEB_REJECTED ? p->error : WEB_OK;
}
uint64_t webPromiseGetNumber(WebPromise p) {
    return p && p->state == WEB_FULFILLED && !p->drop ? p->value : 0;
}
uintptr_t __web_take(WebPromise p, WebDrop drop) {
    if (!p || p->state != WEB_FULFILLED || p->drop != drop)
        return 0;
    uintptr_t value = p->value;
    p->drop = NULL;
    p->value = 0;
    return value;
}
WebBuffer webPromiseTakeBuffer(WebPromise p) {
    return __web_take(p, dropBuffer);
}
bool webPromiseThen(WebPromise p, WebCallback fn, void *data) {
    if (!p || !fn || p->callback)
        return false;
    p->callback = fn;
    p->userdata = data;
    if (p->state != WEB_PENDING) {
        p->refs++;
        enqueue(p);
    }
    return true;
}
bool webPromiseCancelWait(WebPromise p) {
    if (!p || !p->passive || p->ready || p->state != WEB_PENDING) return false;
    __web_resolve(p, WEB_ABORTED, 0, NULL);
    return true;
}
void webPromiseRelease(WebPromise p) {
    if (p && !--p->refs) {
        if (p->drop)
            p->drop(p->value);
        free(p);
    }
}
extern void (*__wc_dispatch)(void);
extern void (*__wa_dispatch)(void);
extern void __web_gpu_events(void) __attribute__((weak));
extern void __web_tasks(void) __attribute__((weak));
void webProcessEvents(void) {
    if (dispatching)
        return;
    dispatching = true;
    WebPromise p = __web_first;
    __web_first = last = NULL;
    if (__web_gpu_events)
        __web_gpu_events();
    if (__wc_dispatch)
        __wc_dispatch();
    if (__wa_dispatch)
        __wa_dispatch();
    while (p) {
        WebPromise next = p->next;
        if (p->ready || (p->poll && p->poll(p))) {
            p->state = p->error ? WEB_REJECTED : WEB_FULFILLED;
            if (p->callback)
                p->callback(p, p->userdata);
            webPromiseRelease(p);
        } else
            enqueue(p);
        p = next;
    }
    if (__web_tasks)
        __web_tasks();
    dispatching = false;
    // A host close unwinds Wasm. Restore the queue first so pagehide can
    // deliver subsequent callbacks, including chained final saves.
    if (closing) {
        closing = false;
        windowClose();
    }
}
