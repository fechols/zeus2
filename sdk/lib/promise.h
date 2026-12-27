#include <webpromise.h>
typedef bool (*WebPoll)(WebPromise);
typedef void (*WebDrop)(uintptr_t);
struct WebPromiseImpl {
    WebPromise next;
    WebPoll poll;
    WebCallback callback;
    void *userdata;
    uint64_t id, value;
    WebDrop drop;
    unsigned refs;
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
