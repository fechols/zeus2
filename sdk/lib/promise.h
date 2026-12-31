#include <webpromise.h>
/* Optional web.v2.prepare operations. Keep in sync with runtime/src/web.rs. */
enum {
    PREP_WRITE_BUFFER = 1,
    PREP_WRITE_TEXTURE = 2,
    PREP_CONFIGURE_SURFACE = 3,
    PREP_POLL_SURFACE = 4,
    PREP_AUDIO_CONTEXT = 10,
    PREP_AUDIO_BUFFER = 11,
    PREP_PERIODIC_WAVE = 12,
    PREP_SET_IMPULSE = 13,
    PREP_WATCH_AUDIO_STATE = 14,
    PREP_SOURCE_ENDED = 15,
    PREP_RESET_GAMEPAD = 20,
    PREP_THREE_MODEL = 21,
    PREP_THREE_IMAGE = 22,
};
typedef bool (*WebPoll)(WebPromise);
typedef void (*WebDrop)(uintptr_t);
struct WebPromiseImpl {
    WebPromise next;
    WebPoll poll;
    WebCallback callback;
    void *userdata;
    uint64_t id, value;
    WebDrop drop;
    unsigned refs, kind;
    WebError error;
    WebPromiseState state;
    bool ready, passive;
};
bool __web_defer_close(void);
WebPromise __web_new(WebPoll);
void __web_resolve(WebPromise, WebError, uint64_t, WebDrop);
WebPromise __web_submit(unsigned op, uint32_t key, const char *path, uint64_t offset, uint64_t arg);
uintptr_t __web_take(WebPromise, WebDrop);
WebPromise __web_ticket(uint32_t id);
WebPromise __web_rejected(WebError);
extern _Thread_local WebPromise __web_first;
__attribute__((import_module("web.v2"), import_name("prepare")))
uint64_t __web_prepare_call(uint32_t op, const uint64_t *args, uint32_t count);
WebPromise __web_prepare(uint32_t op, const uint64_t *args, size_t count, WebDrop drop);
