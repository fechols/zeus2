// Run with tools/check-languages.py. The input can leave scope before decode.
#include <zeus.hpp>
#include <cassert>

static std::future<zeus::Result<zeus::Buffer>> file;
static zeus::Task check() {
    zeus::AudioContext context(waAudioContextCreate());
    assert(context);
    file = zeus::fetch("tone.opus").into_std_future();
    auto input = co_await zeus::fetch("tone.opus");
    assert(input);
    zeus::Buffer copy = *input;
    auto pending = zeus::decode(context, copy);
    copy = {};
    input = std::unexpected(WEB_ABORTED);
    auto sound = co_await std::move(pending);
    assert(sound && waAudioBufferGetLength(sound->get()));
    sound = std::unexpected(WEB_ABORTED);
    assert(co_await zeus::suspend(context));
    assert(co_await zeus::resume(context));
    assert(co_await zeus::close(context));
    // Both reads went through the same ordered asset queue.
    assert(file.wait_for(std::chrono::seconds(0)) == std::future_status::ready);
    auto original = file.get();
    assert(original);
    auto compressed = co_await zeus::compress(COMPRESSION_FORMAT_ZSTD, *original);
    assert(compressed);
    auto result = co_await zeus::decompress(COMPRESSION_FORMAT_ZSTD, *compressed);
    assert(result && result->bytes() == original->bytes());
    auto write = zeus::save("test", *original);
    original = std::unexpected(WEB_ABORTED);
    assert(co_await std::move(write));
    auto saved = co_await zeus::read_file("test");
    assert(saved && saved->bytes() == result->bytes());
    auto missing = co_await zeus::read_file("missing");
    assert(!missing && missing.error() == WEB_NOT_FOUND);
    consoleLog("owned results passed");
    webReady(0);
}
extern "C" void webStartup() {
    check();
}
int main() {
    return 0;
}
