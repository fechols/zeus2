// Run with tools/check-languages.py. The input can leave scope before decode.
#include <zeus.hpp>
#include <cassert>

static std::future<zeus::Result<zeus::Buffer>> file;
static int transitions;
static void changed(void *) { ++transitions; }

static zeus::Task check() {
    auto created = co_await zeus::create_audio_context_async();
    assert(created);
    auto context = std::move(*created);
    auto impulse = co_await zeus::create_buffer_async(context, 1, 4096, 48000);
    zeus::AudioNode conv(waBaseAudioContextCreateConvolver(context.get()));
    assert(impulse && conv);
    assert(co_await zeus::set_buffer_async(conv, *impulse));
    const float im[] = {0, 1};
    auto wave = co_await zeus::create_periodic_wave_async(context, {}, im);
    assert(wave);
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
    zeus::on_state_change(context, changed);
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
    assert(transitions == 3);
    consoleLog("owned results passed");
    webReady(0);
}
extern "C" void webStartup() {
    check();
}
int main() {
    return 0;
}
