// Replace main.cpp in a C++ starter. Run twice with the same save slot.
#include <zeus.hpp>
#include <cstdio>

static zeus::Buffer checkpoint;
static std::optional<zeus::Subscription> save_on_exit;

static void closing(const Event *) {
    zeus::save("runs", checkpoint).then([](zeus::Result<void> result) {
        consoleLog(result ? "Checkpoint committed" : "Checkpoint failed");
    });
}

static zeus::Task load() {
    uint32_t runs = 0;
    auto previous = co_await zeus::read_file("runs");
    if (previous) {
        auto word = std::as_writable_bytes(std::span(&runs, 1));
        if (previous->size() != word.size() || previous->read(word) != word.size()) {
            webReady(1);
            co_return;
        }
    } else if (previous.error() != WEB_NOT_FOUND) {
        webReady(1);
        co_return;
    }
    if (runs < UINT32_MAX) ++runs;
    std::printf("Run %u\n", runs);
    checkpoint = zeus::Buffer::copy(std::as_bytes(std::span(&runs, 1)));
    save_on_exit.emplace(EVENT_PAGEHIDE, closing);
    webReady(checkpoint ? 0 : 1);
}

extern "C" void webStartup() { load(); }
int main() {
    windowClose();
    return 0;
}
