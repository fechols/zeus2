/* Keep the wasm import metadata in the same object as the calls. */
#include <turbo.h>

unsigned zeus_rank(void) { return turboRank(); }
unsigned zeus_ranks(void) { return turboCount(); }
int zeus_frame_rank(unsigned rank) { return turboSetFrameRank(rank); }
int32_t zeus_message(uint32_t op, uint32_t peer, uint32_t port, void *bytes, uint32_t len, void *status) {
    return zeus_turbo(op, peer, port, bytes, len, status);
}
