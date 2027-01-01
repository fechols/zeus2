#pragma once
// C++23 bindings. A Future has one consumer and never waits in its destructor.
#include <web.h>
#include <webgpu_ext.h>
#include <webaudio.h>
#include <av1.h>
#include <turbo.h>
#include <coroutine>
#include <expected>
#include <functional>
#include <future>
#include <memory>
#include <optional>
#include <span>
#include <string>
#include <utility>
#include <type_traits>
#include <vector>

namespace zeus {
inline bool is_attract_mode() { return zeusIsAttractMode(); }
inline ZeusGpuMemory gpu_memory() { ZeusGpuMemory out{}; zeusGpuMemory(&out); return out; }
inline void loading_progress(float fraction) { zeusLoadingProgress(fraction); }
inline bool set_scaling(ZeusScaling mode) { return zeusSetScaling(mode); }
template <class T> using Result = std::expected<T, WebError>;
template <class H, auto Release> class Handle {
    H value{};

  public:
    Handle() = default;
    explicit Handle(H owned) : value(owned) {}
    Handle(Handle &&h) noexcept : value(std::exchange(h.value, {})) {}
    Handle &operator=(Handle &&h) noexcept {
        std::swap(value, h.value);
        return *this;
    }
    ~Handle() {
        if (value)
            Release(value);
    }
    explicit operator bool() const { return value != H{}; }
    H get() const { return value; }
    H detach() noexcept { return std::exchange(value, {}); }
};
class Buffer : public Handle<WebBuffer, webBufferRelease> {
    using Base = Handle<WebBuffer, webBufferRelease>;

  public:
    using Base::Base;
    Buffer(const Buffer &b) : Base(webBufferRetain(b.get())) {}
    Buffer(Buffer &&) noexcept = default;
    Buffer &operator=(Buffer b) noexcept {
        Base::operator=(std::move(b));
        return *this;
    }
    static Buffer copy(std::span<const std::byte> bytes) { return Buffer(webBufferCopy(bytes.data(), bytes.size())); }
    size_t size() const { return webBufferSize(get()); }
    size_t read(std::span<std::byte> out, size_t off = 0) const {
        return webBufferRead(get(), off, out.data(), out.size());
    }
    std::vector<std::byte> bytes() const {
        std::vector<std::byte> v(size());
        read(v);
        return v;
    }
};
class Subscription {
    EventType type;
    EventListener fn;

  public:
    Subscription(EventType type, EventListener fn) : type(type), fn(fn) { addEventListener(type, fn); }
    Subscription(const Subscription &) = delete;
    Subscription(Subscription &&s) noexcept : type(s.type), fn(std::exchange(s.fn, nullptr)) {}
    ~Subscription() {
        if (fn)
            removeEventListener(type, fn);
    }
};
using AudioContext = Handle<WAAudioContext, waRelease>;
using AudioNode = Handle<WAAudioNode, waRelease>;
using PeriodicWave = Handle<WAPeriodicWave, waRelease>;
using AudioBuffer = Handle<WAAudioBuffer, waRelease>;
// One stereo input and one stereo output, each in 128-sample planes.
template <class Process> AudioNode worklet(const AudioContext &c, Process process) {
    auto state = std::make_unique<Process>(std::move(process));
    auto node = waAudioWorkletNodeCreateOwned(
        c.get(), nullptr,
        [](const float *in, float *out, const WAAudioWorkletGlobalScope *scope, void *state) {
            return bool((*static_cast<Process *>(state))(std::span(in, 256), std::span(out, 256), *scope));
        },
        state.get(), [](void *state) { delete static_cast<Process *>(state); });
    if (node)
        state.release();
    return AudioNode(node);
}
using VideoFrame = Handle<WCVideoFrame, wcVideoFrameClose>;
using VideoDecoder = Handle<WCVideoDecoder, wcVideoDecoderClose>;
using Film = Handle<ZeusFilm *, zeusFilmClose>;
using Movie = Handle<AV1Reader *, av1Close>;
struct Task {
    struct promise_type {
        Task get_return_object() noexcept { return {}; }
        std::suspend_never initial_suspend() noexcept { return {}; }
        std::suspend_never final_suspend() noexcept { return {}; }
        void return_void() noexcept {}
        void unhandled_exception() { std::terminate(); }
    };
};

template <class T> class [[nodiscard]] Future {
    using Callback = std::function<void(Result<T>)>;
    struct State {
        std::optional<Result<T>> result;
        Callback callback;
        std::coroutine_handle<> waiter;
        WebPromise pending{};
        void detach() {
            waiter = {};
            if (!callback && pending) webPromiseCancelWait(pending);
        }
        void finish(Result<T> r) {
            if (callback) {
                auto cb = std::move(callback);
                cb(std::move(r));
                return;
            }
            result.emplace(std::move(r));
            if (waiter)
                std::exchange(waiter, {}).resume();
        }
    };
    using Ref = std::shared_ptr<State>;
    Ref state = std::make_shared<State>();
    explicit Future(Ref made) : state(std::move(made)) {}

  public:
    // A coroutine may return a Future: it runs until its first wait, and
    // `co_return` gives the result, or std::unexpected with why not.
    struct promise_type {
        Ref state = std::make_shared<State>();
        Future get_return_object() { return Future(state); }
        std::suspend_never initial_suspend() noexcept { return {}; }
        std::suspend_never final_suspend() noexcept { return {}; }
        void return_value(Result<T> result) { state->finish(std::move(result)); }
        void unhandled_exception() { std::terminate(); }
    };
    Future() = default;
    Future(Future &&) = default;
    Future &operator=(Future &&other) noexcept {
        if (this != &other) {
            if (state)
                state->detach();
            state = std::move(other.state);
        }
        return *this;
    }
    Future(const Future &) = delete;
    ~Future() {
        if (state)
            state->detach();
    }
    using Take = Result<T> (*)(WebPromise);
    Future(WebPromise p, Take take) : Future() {
        using Context = std::pair<Ref, Take>;
        auto ctx = std::make_unique<Context>(state, take);
        if (webPromiseThen(
                p,
                [](WebPromise p, void *v) {
                    std::unique_ptr<Context> context(static_cast<Context *>(v));
                    context->first->pending = nullptr;
                    if (auto error = webPromiseGetError(p); error != WEB_OK)
                        context->first->finish(std::unexpected(error));
                    else
                        context->first->finish(context->second(p));
                },
                ctx.get())) {
            state->pending = p;
            ctx.release();
        } else
            state->finish(std::unexpected(WEB_QUOTA));
        webPromiseRelease(p);
    }
    bool await_ready() const noexcept { return state->result.has_value(); }
    void await_suspend(std::coroutine_handle<> h) noexcept { state->waiter = h; }
    Result<T> await_resume() { return std::move(try_get().value()); }
    std::optional<Result<T>> try_get() { return std::exchange(state->result, std::nullopt); }
    template <class F> void then(F cb) && {
        if (auto r = try_get())
            cb(std::move(*r));
        else
            state->callback = [fn = std::make_shared<F>(std::move(cb))](Result<T> r) { (*fn)(std::move(r)); };
    }
    std::future<Result<T>> into_std_future() && {
        auto promise = std::make_shared<std::promise<Result<T>>>();
        auto future = promise->get_future();
        std::move(*this).then([p = std::move(promise)](Result<T> r) mutable { p->set_value(std::move(r)); });
        return future;
    }
    template <class Submit> static Future gpu(Submit submit) {
        Future f;
        auto ctx = std::make_unique<Ref>(f.state);
        if (submit(ctx.get()).id)
            ctx.release();
        else
            f.state->finish(std::unexpected(WEB_BUSY));
        return f;
    }
    static void finish_gpu(void *v, Result<T> value) {
        std::unique_ptr<Ref> ref(static_cast<Ref *>(v));
        (*ref)->finish(std::move(value));
    }
};
inline Future<Buffer> bytes(WebPromise p) {
    return {p, [](WebPromise p) -> Result<Buffer> { return Buffer(webPromiseTakeBuffer(p)); }};
}
inline Future<uint64_t> number(WebPromise p) {
    return {p, [](WebPromise p) -> Result<uint64_t> { return webPromiseGetNumber(p); }};
}
inline Future<void> done(WebPromise p) {
    return {p, [](WebPromise) -> Result<void> { return {}; }};
}
inline auto fetch(const std::string &url) {
    return bytes(fetchArrayBuffer(url.c_str()));
}
inline auto range(const std::string &url, uint64_t offset, size_t n) {
    return bytes(fetchRange(url.c_str(), offset, n));
}
inline auto byte_length(const std::string &url) {
    return number(fetchByteLength(url.c_str()));
}
inline auto read_file(const std::string &path) {
    return bytes(getFile(path.c_str()));
}
inline auto save(const std::string &path, const Buffer &data) {
    return done(createWritable(path.c_str(), data.get()));
}
inline auto mkdir(const std::string &path) {
    return done(getDirectoryHandle(path.c_str()));
}
inline auto remove(const std::string &path, bool recursive = false) {
    return done(removeEntry(path.c_str(), recursive));
}
inline auto keys(const std::string &path) {
    return bytes(directoryKeys(path.c_str()));
}
inline Future<StorageEstimate> estimate() {
    return {storageEstimate(), [](WebPromise p) -> Result<StorageEstimate> { return webPromiseGetEstimate(p); }};
}
inline auto compress(CompressionFormat f, const Buffer &input) {
    return bytes(compressArrayBuffer(f, input.get()));
}
inline auto decompress(CompressionFormat f, const Buffer &input) {
    return bytes(decompressArrayBuffer(f, input.get()));
}
inline auto fonts() {
    return bytes(queryLocalFonts());
}
inline auto font(size_t index) {
    return bytes(fontDataBlob(index));
}
inline auto key_label(uint32_t key) {
    return bytes(keyboardLayoutMapGet(key));
}
inline auto pointer_lock() {
    return done(requestPointerLock());
}
inline Future<double> next_animation_frame() {
    return {webNextAnimationFrame(), [](WebPromise p) -> Result<double> { return webPromiseGetTimestamp(p); }};
}
inline auto gamepad_reset(int pad) { return number(gamepadReset(pad)); }
inline auto play_effect(int pad, GamepadHapticEffectType type, const GamepadEffectParameters &p) {
    return number(gamepadPlayEffect(pad, type, &p));
}
class Stream : public Handle<uint32_t, [](uint32_t id) { webPromiseRelease(streamCancel(id)); }> {
  public:
    explicit Stream(CompressionFormat f, bool decode = false)
        : Handle(decode ? decompressionStream(f) : compressionStream(f)) {}
    auto read(size_t size) { return bytes(streamRead(get(), size)); }
    auto write(const Buffer &b) { return number(streamWrite(get(), b.get())); }
    auto close() { return done(streamClose(get())); }
    auto cancel() && { return done(streamCancel(detach())); }
};
inline Future<AudioNode> open_stream(const AudioContext &c, const std::string &url, uint32_t track = 0) {
    return {zeusStreamOpen(c.get(), url.c_str(), track),
            [](WebPromise p) -> Result<AudioNode> { return AudioNode(zeusStreamTake(p)); }};
}
inline Future<Film> open_film(const AudioContext &c, const std::string &url, uint32_t track = 0) {
    return {zeusFilmOpen(c.get(), url.c_str(), track),
            [](WebPromise p) -> Result<Film> { return Film(zeusFilmTake(p)); }};
}
inline Future<AudioContext> create_audio_context_async() {
    return {waAudioContextCreateAsync(),
            [](WebPromise p) -> Result<AudioContext> { return AudioContext(webPromiseTakeAudioContext(p)); }};
}
inline Future<AudioBuffer> create_buffer_async(const AudioContext &c, uint32_t channels, uint32_t frames, float rate) {
    return {waBaseAudioContextCreateBufferAsync(c.get(), channels, frames, rate),
            [](WebPromise p) -> Result<AudioBuffer> { return AudioBuffer(webPromiseTakeAudioBuffer(p)); }};
}
inline Future<PeriodicWave> create_periodic_wave_async(const AudioContext &c, std::span<const float> re,
                                                      std::span<const float> im, bool disable = false) {
    auto n = re.empty() ? im.size() : re.size();
    if (!im.empty() && im.size() != n) n = 0;
    return {waBaseAudioContextCreatePeriodicWaveAsync(c.get(), re.empty() ? nullptr : re.data(),
                                                     im.empty() ? nullptr : im.data(), n, disable),
            [](WebPromise p) -> Result<PeriodicWave> { return PeriodicWave(webPromiseTakePeriodicWave(p)); }};
}
inline auto set_buffer_async(const AudioNode &node, const AudioBuffer &impulse) {
    return done(waConvolverNodeSetBufferAsync(node.get(), impulse.get()));
}
inline auto ended(const AudioNode &node) { return done(waAudioScheduledSourceNodeEnded(node.get())); }
inline void on_state_change(const AudioContext &c, WAEventHandler callback, void *data = nullptr) {
    waBaseAudioContextSetOnStateChange(c.get(), callback, data);
}
inline Future<AudioBuffer> decode(const AudioContext &c, const Buffer &b) {
    return {waBaseAudioContextDecodeAudioData(c.get(), b.get()),
            [](WebPromise p) -> Result<AudioBuffer> { return AudioBuffer(webPromiseTakeAudioBuffer(p)); }};
}
inline auto suspend(const AudioContext &c) {
    return done(waAudioContextSuspend(c.get()));
}
inline auto resume(const AudioContext &c) {
    return done(waAudioContextResume(c.get()));
}
inline auto close(const AudioContext &c) {
    return done(waAudioContextClose(c.get()));
}
inline Result<VideoDecoder> decoder(const WCVideoDecoderConfig &config) {
    VideoDecoder d(wcVideoDecoderCreateQueued());
    if (!d) return std::unexpected(WEB_QUOTA);
    if (wcVideoDecoderConfigure(d.get(), &config)) return std::unexpected(WEB_INVALID);
    return d;
}
inline Future<std::optional<VideoFrame>> next_frame_async(const VideoDecoder &d) {
    return {wcVideoDecoderNextFrameAsync(d.get()), [](WebPromise p) -> Result<std::optional<VideoFrame>> {
        if (auto frame = webPromiseTakeVideoFrame(p)) return VideoFrame(frame);
        return std::optional<VideoFrame>{};
    }};
}
inline auto decode_ready(const VideoDecoder &d) { return done(wcVideoDecoderDecodeReady(d.get())); }
inline auto flush(const VideoDecoder &d) {
    return done(wcVideoDecoderFlush(d.get()));
}
inline auto pixels(const VideoFrame &f, WCVideoPixelFormat format) {
    return bytes(wcVideoFrameCopyTo(f.get(), format));
}
inline auto supported(const WCVideoDecoderConfig &c) {
    return number(wcVideoDecoderIsConfigSupported(&c));
}
inline auto upload(const VideoFrame &f, WGPUQueue q, const WGPUTexelCopyTextureInfo &d) {
    return done(wcVideoFrameCopyToTexture(f.get(), q, &d));
}
inline auto upload_plane(const VideoFrame &f, unsigned plane, WGPUQueue q, const WGPUTexelCopyTextureInfo &d) {
    return done(wcVideoFrameCopyPlaneToTexture(f.get(), plane, q, &d));
}
struct Video {
    Movie reader;
    WCVideoDecoderConfig config;
};
inline Future<Video> open_video(const std::string &name) {
    return {av1Open(name.c_str()), [](WebPromise p) -> Result<Video> {
                WCVideoDecoderConfig c{};
                Movie r(av1TakeReader(p, &c));
                return Video{std::move(r), c};
            }};
}
inline auto seek(const Movie &m, int64_t time) {
    return number(av1Seek(m.get(), time));
}
struct Chunk {
    std::vector<uint8_t> data;
    WCEncodedVideoChunkType type;
    int64_t timestamp, duration;
};
inline Future<std::optional<Chunk>> read(const Movie &m) {
    return {av1Read(m.get()), [](WebPromise p) -> Result<std::optional<Chunk>> {
                WCEncodedVideoChunk c{};
                if (!av1GetChunk(p, &c))
                    return std::nullopt;
                auto first = static_cast<const uint8_t *>(c.data);
                return Chunk{{first, first + c.byteLength}, c.type, c.timestamp, c.duration};
            }};
}
namespace gpu {
using Adapter = Handle<WGPUAdapter, wgpuAdapterRelease>;
using BindGroup = Handle<WGPUBindGroup, wgpuBindGroupRelease>;
using BindGroupLayout = Handle<WGPUBindGroupLayout, wgpuBindGroupLayoutRelease>;
using Buffer = Handle<WGPUBuffer, wgpuBufferRelease>;
using CommandBuffer = Handle<WGPUCommandBuffer, wgpuCommandBufferRelease>;
using CommandEncoder = Handle<WGPUCommandEncoder, wgpuCommandEncoderRelease>;
using ComputePassEncoder = Handle<WGPUComputePassEncoder, wgpuComputePassEncoderRelease>;
using ComputePipeline = Handle<WGPUComputePipeline, wgpuComputePipelineRelease>;
using Device = Handle<WGPUDevice, wgpuDeviceRelease>;
using ExternalTexture = Handle<WGPUExternalTexture, wgpuExternalTextureRelease>;
using Instance = Handle<WGPUInstance, wgpuInstanceRelease>;
using PipelineLayout = Handle<WGPUPipelineLayout, wgpuPipelineLayoutRelease>;
using QuerySet = Handle<WGPUQuerySet, wgpuQuerySetRelease>;
using Queue = Handle<WGPUQueue, wgpuQueueRelease>;
using RenderBundle = Handle<WGPURenderBundle, wgpuRenderBundleRelease>;
using RenderBundleEncoder = Handle<WGPURenderBundleEncoder, wgpuRenderBundleEncoderRelease>;
using RenderPassEncoder = Handle<WGPURenderPassEncoder, wgpuRenderPassEncoderRelease>;
using RenderPipeline = Handle<WGPURenderPipeline, wgpuRenderPipelineRelease>;
using Sampler = Handle<WGPUSampler, wgpuSamplerRelease>;
using ShaderModule = Handle<WGPUShaderModule, wgpuShaderModuleRelease>;
using Surface = Handle<WGPUSurface, wgpuSurfaceRelease>;
using Texture = Handle<WGPUTexture, wgpuTextureRelease>;
using TextureView = Handle<WGPUTextureView, wgpuTextureViewRelease>;
inline auto write_buffer_async(const Queue &q, const Buffer &dest, uint64_t offset,
                               const zeus::Buffer &source, size_t start, size_t size) {
    return done(webQueueWriteBufferAsync(q.get(), dest.get(), offset, source.get(), start, size));
}
inline auto write_texture_async(const Queue &q, const WGPUTexelCopyTextureInfo &to, const zeus::Buffer &source,
                                const WGPUTexelCopyBufferLayout &layout, const WGPUExtent3D &extent) {
    return done(webQueueWriteTextureAsync(q.get(), &to, source.get(), &layout, &extent));
}
inline auto configure_async(const Surface &s, const WGPUSurfaceConfiguration &config) {
    return done(webSurfaceConfigureAsync(s.get(), &config));
}
inline Future<WGPUDeviceLostReason> lost(const Device &owner) {
    return {webDeviceLost(owner.get()), [](WebPromise p) -> Result<WGPUDeviceLostReason> {
                return static_cast<WGPUDeviceLostReason>(webPromiseGetNumber(p));
            }};
}
inline Future<Adapter> request_adapter(const Instance &owner, const WGPURequestAdapterOptions *desc = nullptr) {
    using F = Future<Adapter>;
    return F::gpu([&](void *ctx) {
        WGPURequestAdapterCallbackInfo cb{};
        cb.mode = WGPUCallbackMode_AllowProcessEvents;
        cb.userdata1 = ctx;
        cb.callback = [](auto status, auto value, WGPUStringView, void *p, void *) {
            if (int(status) == 1)
                F::finish_gpu(p, Adapter(value));
            else
                F::finish_gpu(p, std::unexpected(WEB_REFUSED));
        };
        return wgpuInstanceRequestAdapter(owner.get(), desc, cb);
    });
}
inline Future<Device> request_device(const Adapter &owner, const WGPUDeviceDescriptor *desc = nullptr) {
    using F = Future<Device>;
    return F::gpu([&](void *ctx) {
        WGPURequestDeviceCallbackInfo cb{};
        cb.mode = WGPUCallbackMode_AllowProcessEvents;
        cb.userdata1 = ctx;
        cb.callback = [](auto status, auto value, WGPUStringView, void *p, void *) {
            if (int(status) == 1)
                F::finish_gpu(p, Device(value));
            else
                F::finish_gpu(p, std::unexpected(WEB_REFUSED));
        };
        return wgpuAdapterRequestDevice(owner.get(), desc, cb);
    });
}
inline Future<RenderPipeline> render_pipeline(const Device &owner, const WGPURenderPipelineDescriptor &desc) {
    using F = Future<RenderPipeline>;
    return F::gpu([&](void *ctx) {
        WGPUCreateRenderPipelineAsyncCallbackInfo cb{};
        cb.mode = WGPUCallbackMode_AllowProcessEvents;
        cb.userdata1 = ctx;
        cb.callback = [](auto status, auto value, WGPUStringView, void *p, void *) {
            if (int(status) == 1)
                F::finish_gpu(p, RenderPipeline(value));
            else
                F::finish_gpu(p, std::unexpected(WEB_REFUSED));
        };
        return wgpuDeviceCreateRenderPipelineAsync(owner.get(), &desc, cb);
    });
}
inline Future<ComputePipeline> compute_pipeline(const Device &owner, const WGPUComputePipelineDescriptor &desc) {
    using F = Future<ComputePipeline>;
    return F::gpu([&](void *ctx) {
        WGPUCreateComputePipelineAsyncCallbackInfo cb{};
        cb.mode = WGPUCallbackMode_AllowProcessEvents;
        cb.userdata1 = ctx;
        cb.callback = [](auto status, auto value, WGPUStringView, void *p, void *) {
            if (int(status) == 1)
                F::finish_gpu(p, ComputePipeline(value));
            else
                F::finish_gpu(p, std::unexpected(WEB_REFUSED));
        };
        return wgpuDeviceCreateComputePipelineAsync(owner.get(), &desc, cb);
    });
}
inline Future<void> map(const Buffer &owner, WGPUMapMode mode, size_t off, size_t size) {
    using F = Future<void>;
    return F::gpu([&](void *ctx) {
        WGPUBufferMapCallbackInfo cb{};
        cb.mode = WGPUCallbackMode_AllowProcessEvents;
        cb.userdata1 = ctx;
        cb.callback = [](auto status, WGPUStringView, void *p, void *) {
            if (int(status) == 1)
                F::finish_gpu(p, {});
            else
                F::finish_gpu(p, std::unexpected(WEB_REFUSED));
        };
        return wgpuBufferMapAsync(owner.get(), mode, off, size, cb);
    });
}
inline Future<void> submitted(const Queue &owner) {
    using F = Future<void>;
    return F::gpu([&](void *ctx) {
        WGPUQueueWorkDoneCallbackInfo cb{};
        cb.mode = WGPUCallbackMode_AllowProcessEvents;
        cb.userdata1 = ctx;
        cb.callback = [](auto status, WGPUStringView, void *p, void *) {
            if (int(status) == 1)
                F::finish_gpu(p, {});
            else
                F::finish_gpu(p, std::unexpected(WEB_REFUSED));
        };
        return wgpuQueueOnSubmittedWorkDone(owner.get(), cb);
    });
}
inline Future<WGPUErrorType> pop_error_scope(const Device &owner) {
    using F = Future<WGPUErrorType>;
    return F::gpu([&](void *ctx) {
        WGPUPopErrorScopeCallbackInfo cb{};
        cb.mode = WGPUCallbackMode_AllowProcessEvents;
        cb.userdata1 = ctx;
        cb.callback = [](auto status, auto value, WGPUStringView, void *p, void *) {
            if (int(status) == 1)
                F::finish_gpu(p, WGPUErrorType(value));
            else
                F::finish_gpu(p, std::unexpected(WEB_REFUSED));
        };
        return wgpuDevicePopErrorScope(owner.get(), cb);
    });
}
inline Future<size_t> compilation_info(const ShaderModule &owner) {
    using F = Future<size_t>;
    return F::gpu([&](void *ctx) {
        WGPUCompilationInfoCallbackInfo cb{};
        cb.mode = WGPUCallbackMode_AllowProcessEvents;
        cb.userdata1 = ctx;
        cb.callback = [](auto status, auto value, void *p, void *) {
            if (int(status) == 1)
                F::finish_gpu(p, value->messageCount);
            else
                F::finish_gpu(p, std::unexpected(WEB_REFUSED));
        };
        return wgpuShaderModuleGetCompilationInfo(owner.get(), cb);
    });
}
} // namespace gpu
} // namespace zeus
