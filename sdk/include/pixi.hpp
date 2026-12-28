#pragma once
// PixiJS's API for C++23, over the console's sprite and vector devices
// (zeus_sprite.h). Names, defaults and what is asynchronous follow PixiJS 8,
// so that a game written for it ports line by line:
//
//     const app = new Application();          static Application app;
//     await app.init({ background: 0x1099bb });   co_await app.init({.background = 0x1099bb});
//     const t = await Assets.load("a.png");   auto t = co_await Assets::load("a.ktx2");
//     const s = app.stage.addChild(new Sprite(t));  auto s = app.stage->addChild(new Sprite(t));
//     s.anchor.set(0.5);                      s->anchor.set(0.5f);
//     app.ticker.add(t => s.rotation += 0.1 * t.deltaTime);
//                                             app.ticker.add([=](Ticker &t) { s->rotation += 0.1f * t.deltaTime; });
//
// Objects are made with `new` and kept by Ref, which counts who holds them:
// one nobody holds is deleted. Textures are KTX2 files of the manifest.
// Not here: Text from system fonts, filters, masks, and pointer events on
// objects (the keyboard, pointer and pads are web.h's).
#include <zeus.hpp>
#include <zeus_sprite.h>
#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <initializer_list>
#include <unordered_map>

namespace pixi {
struct Container;
struct Texture;
struct Spritesheet;
struct BitmapFont;
struct Renderer;
struct Ticker;

namespace detail {
[[noreturn]] inline void fatal(const char *what, WebError error = WEB_OK);
template <class T> struct Return {
    typename zeus::Future<T>::promise_type inner;
    void return_value(T value) { inner.return_value(std::move(value)); }
    void return_value(std::unexpected<WebError> why) { inner.return_value(why); }
};
template <> struct Return<void> {
    zeus::Future<void>::promise_type inner;
    void return_void() { inner.return_value({}); }
};
constexpr bool same(const char *a, const char *b) {
    while (*a && *a == *b)
        ++a, ++b;
    return *a == *b;
}
} // namespace detail

// What an asynchronous call returns. `co_await` gives its value, and a
// rejection ends the game with a message, as an exception nobody catches
// would. A coroutine may return one. `result()` gives the zeus::Future, to
// await for a zeus::Result and handle a failure.
template <class T> class Promise {
    zeus::Future<T> future;

  public:
    struct promise_type : detail::Return<T> {
        Promise get_return_object() { return Promise(this->inner.get_return_object()); }
        std::suspend_never initial_suspend() noexcept { return {}; }
        std::suspend_never final_suspend() noexcept { return {}; }
        void unhandled_exception() { std::terminate(); }
    };
    Promise(zeus::Future<T> f) : future(std::move(f)) {}
    bool await_ready() const noexcept { return future.await_ready(); }
    void await_suspend(std::coroutine_handle<> h) noexcept { future.await_suspend(h); }
    T await_resume() {
        auto r = future.await_resume();
        if (!r)
            detail::fatal("a promise was rejected", r.error());
        if constexpr (!std::is_void_v<T>)
            return std::move(*r);
    }
    zeus::Future<T> result() && { return std::move(future); }
    template <class F> void then(F fn) && {
        std::move(future).then([fn = std::move(fn)](zeus::Result<T> r) mutable {
            if (!r)
                detail::fatal("a promise was rejected", r.error());
            if constexpr (std::is_void_v<T>)
                fn();
            else
                fn(std::move(*r));
        });
    }
};

// ---- Who holds what -------------------------------------------------------
struct Object {
    uint32_t refs = 0;
    Object() = default;
    Object(const Object &) = delete;
    virtual ~Object() = default;
};
template <class T> class Ref {
    T *p = nullptr;
    void drop() {
        if (p && --p->refs == 0)
            delete p;
    }

  public:
    Ref() = default;
    Ref(std::nullptr_t) {}
    Ref(T *raw) : p(raw) {
        if (p)
            ++p->refs;
    }
    Ref(const Ref &o) : Ref(o.p) {}
    template <class U> Ref(const Ref<U> &o) : Ref(o.get()) {}
    Ref(Ref &&o) noexcept : p(std::exchange(o.p, nullptr)) {}
    Ref &operator=(Ref o) noexcept {
        std::swap(p, o.p);
        return *this;
    }
    ~Ref() { drop(); }
    T *operator->() const { return p; }
    T &operator*() const { return *p; }
    T *get() const { return p; }
    operator T *() const { return p; }
};

// ---- Values ----------------------------------------------------------------
struct Point {
    float x = 0, y = 0;
    constexpr Point() = default;
    constexpr Point(float both) : x(both), y(both) {}
    constexpr Point(float x, float y) : x(x), y(y) {}
    Point &set(float both = 0) { return set(both, both); }
    Point &set(float nx, float ny) {
        x = nx, y = ny;
        return *this;
    }
    Point &copyFrom(const Point &p) { return set(p.x, p.y); }
    bool equals(const Point &p) const { return x == p.x && y == p.y; }
    Point clone() const { return *this; }
};
using ObservablePoint = Point;
struct Rectangle {
    float x = 0, y = 0, width = 0, height = 0;
    constexpr Rectangle() = default;
    constexpr Rectangle(float x, float y, float width, float height) : x(x), y(y), width(width), height(height) {}
    float left() const { return x; }
    float right() const { return x + width; }
    float top() const { return y; }
    float bottom() const { return y + height; }
    bool contains(float px, float py) const { return px >= x && px < x + width && py >= y && py < y + height; }
};
struct Matrix {
    float a = 1, b = 0, c = 0, d = 1, tx = 0, ty = 0;
    Point apply(Point p) const { return {a * p.x + c * p.y + tx, b * p.x + d * p.y + ty}; }
    Point applyInverse(Point p) const {
        float id = 1 / (a * d - c * b);
        return {d * id * p.x - c * id * p.y + (ty * c - tx * d) * id, a * id * p.y - b * id * p.x + (tx * b - ty * a) * id};
    }
    // This, and then what it is applied to goes through `m` first.
    Matrix &append(const Matrix &m) {
        float a1 = a, b1 = b, c1 = c, d1 = d;
        a = m.a * a1 + m.b * c1, b = m.a * b1 + m.b * d1;
        c = m.c * a1 + m.d * c1, d = m.c * b1 + m.d * d1;
        tx = m.tx * a1 + m.ty * c1 + tx, ty = m.tx * b1 + m.ty * d1 + ty;
        return *this;
    }
    Matrix &translate(float x, float y) {
        tx += x, ty += y;
        return *this;
    }
    Matrix &scale(float x, float y) {
        a *= x, c *= x, tx *= x, b *= y, d *= y, ty *= y;
        return *this;
    }
    Matrix &rotate(float angle) {
        float cs = std::cos(angle), sn = std::sin(angle), a1 = a, c1 = c, x1 = tx;
        a = a1 * cs - b * sn, b = a1 * sn + b * cs;
        c = c1 * cs - d * sn, d = c1 * sn + d * cs;
        tx = x1 * cs - ty * sn, ty = x1 * sn + ty * cs;
        return *this;
    }
    Matrix &identity() { return *this = Matrix(); }
    Matrix clone() const { return *this; }
};
// 0xRRGGBB, or "#rrggbb" or "#rgb".
struct Color {
    uint32_t value = 0xffffff;
    constexpr Color() = default;
    constexpr Color(uint32_t rgb) : value(rgb & 0xffffff) {}
    template <size_t N> constexpr Color(const char (&hex)[N]) {
        uint32_t v = 0;
        size_t digits = 0;
        for (size_t i = hex[0] == '#' ? 1 : 0; i < N - 1; i++, digits++) {
            char ch = hex[i];
            v = v << 4 | uint32_t(ch <= '9' ? ch - '0' : (ch | 32) - 'a' + 10) % 16;
        }
        value = digits == 3 ? (v >> 8) * 0x110000 | (v >> 4 & 15) * 0x1100 | (v & 15) * 0x11 : v & 0xffffff;
    }
    constexpr operator uint32_t() const { return value; }
};
// "normal", "add", "multiply", "screen" or "inherit". Sprites blend; shapes are always normal.
struct BlendMode {
    uint8_t value = 4;
    constexpr BlendMode() = default;
    template <size_t N>
    constexpr BlendMode(const char (&name)[N])
        : value(detail::same(name, "normal") ? 0 : detail::same(name, "add") ? 1 : detail::same(name, "multiply") ? 2 : detail::same(name, "screen") ? 3 : 4) {}
    constexpr bool operator==(const BlendMode &) const = default;
};
// "linear" or "nearest".
struct ScaleMode {
    bool nearest = false;
    constexpr ScaleMode() = default;
    template <size_t N> constexpr ScaleMode(const char (&name)[N]) : nearest(detail::same(name, "nearest")) {}
};
// "clamp-to-edge" or "repeat".
struct AddressMode {
    bool repeat = false;
    constexpr AddressMode() = default;
    template <size_t N> constexpr AddressMode(const char (&name)[N]) : repeat(detail::same(name, "repeat")) {}
};
// A member that reads and writes through its owner, as a JavaScript accessor does.
template <class Owner, auto Get, auto Set> struct Property {
    Owner *owner;
    operator float() const { return (owner->*Get)(); }
    Property &operator=(float v) {
        (owner->*Set)(v);
        return *this;
    }
    Property &operator=(const Property &o) { return *this = float(o); }
    Property &operator+=(float v) { return *this = float(*this) + v; }
    Property &operator-=(float v) { return *this = float(*this) - v; }
    Property &operator*=(float v) { return *this = float(*this) * v; }
    Property &operator/=(float v) { return *this = float(*this) / v; }
};

// ---- Ticker ------------------------------------------------------------------
enum UPDATE_PRIORITY { UPDATE_PRIORITY_INTERACTION = 50, UPDATE_PRIORITY_HIGH = 25, UPDATE_PRIORITY_NORMAL = 0, UPDATE_PRIORITY_LOW = -25, UPDATE_PRIORITY_UTILITY = -50 };
struct Ticker {
    float deltaTime = 1;    // frames of a sixtieth of a second since the last update
    float deltaMS = 1000 / 60.f;
    float elapsedMS = 1000 / 60.f;
    double lastTime = -1;
    float speed = 1, FPS = 60, minFPS = 10, maxFPS = 0;
    bool started = false, autoStart = false;

    Ticker() = default;
    Ticker(const Ticker &) = delete;
    ~Ticker();
    // The listener takes the ticker, or nothing. `context` only says whose it is, for `remove`.
    template <class F> Ticker &add(F fn, const void *context = nullptr, int priority = UPDATE_PRIORITY_NORMAL) { return listen(wrap(std::move(fn)), context, priority, false); }
    template <class F> Ticker &addOnce(F fn, const void *context = nullptr, int priority = UPDATE_PRIORITY_NORMAL) { return listen(wrap(std::move(fn)), context, priority, true); }
    Ticker &remove(const void *context);
    void start();
    void stop();
    void update(double now = performanceNow());
    static Ticker &shared();

  private:
    struct Listener {
        std::function<void(Ticker &)> fn;
        const void *context;
        int priority;
        bool once, alive = true;
    };
    std::vector<std::shared_ptr<Listener>> listeners;
    double lastFrame = -1;
    template <class F> static std::function<void(Ticker &)> wrap(F fn) {
        if constexpr (std::is_invocable_v<F &, Ticker &>)
            return [fn = std::move(fn)](Ticker &t) mutable { (void)fn(t); };
        else
            return [fn = std::move(fn)](Ticker &) mutable { (void)fn(); };
    }
    Ticker &listen(std::function<void(Ticker &)> fn, const void *context, int priority, bool once);
};

// ---- Textures ----------------------------------------------------------------
struct TextureSource : Object {
    zeus::gpu::Texture gpu;
    float width = 1, height = 1; // pixels
    ScaleMode scaleMode = "linear";
    AddressMode addressMode = "clamp-to-edge";
    bool premultiplied = false;  // one a RenderTexture drew
    void destroy() { gpu = zeus::gpu::Texture(); }
};
struct Texture : Object {
    struct Options {
        Ref<TextureSource> source;
        Rectangle frame, orig, trim;
        Point defaultAnchor;
        int rotate = 0; // 2: turned a quarter clockwise in its source, as TexturePacker turns one
    };
    Ref<TextureSource> source;
    Rectangle frame; // its pixels in the source
    Rectangle orig;  // its size before trimming
    Rectangle trim;  // where its pixels sit in that, if `trimmed`
    bool trimmed = false;
    Point defaultAnchor;
    int rotate = 0;
    float width = 0, height = 0;

    Texture() = default;
    Texture(Ref<TextureSource> s) : Texture(Options{s, {}, {}, {}, {}, 0}) {}
    Texture(Options o) : source(o.source), frame(o.frame), orig(o.orig), trim(o.trim), defaultAnchor(o.defaultAnchor), rotate(o.rotate) {
        if (source && !(frame.width > 0))
            frame = {0, 0, source->width, source->height};
        if (!(orig.width > 0))
            orig = rotate ? Rectangle(0, 0, frame.height, frame.width) : Rectangle(0, 0, frame.width, frame.height);
        trimmed = trim.width > 0;
        width = orig.width, height = orig.height;
    }
    void destroy(bool destroySource = false) {
        if (destroySource && source)
            source->destroy();
        source = nullptr;
    }
    // One that Assets has loaded, by the name it was loaded under.
    static Ref<Texture> from(const std::string &id);
    static Ref<Texture> WHITE, EMPTY;
};
inline Ref<Texture> Texture::WHITE, Texture::EMPTY = new Texture;
struct RenderTexture : Texture {
    struct Options {
        int width = 100, height = 100;
    };
    using Texture::Texture;
    // The device exists once `app.init()` has resolved.
    static Ref<RenderTexture> create(Options o);
};
struct Spritesheet : Object {
    Ref<Texture> texture;
    std::string data; // TexturePacker's JSON
    std::unordered_map<std::string, Ref<Texture>> textures;
    std::unordered_map<std::string, std::vector<Ref<Texture>>> animations;
    Spritesheet(Ref<Texture> texture, std::string data) : texture(texture), data(std::move(data)) {}
    Promise<void> parse();
};
struct BitmapFont : Object {
    const ZeusFont *font = nullptr;
    std::vector<Ref<Texture>> pages;
    std::string fontFamily;
    ~BitmapFont() { zeusFontFree(font); }
};
struct Assets {
    struct Entry {
        std::string alias, src;
    };
    static void add(Entry e);
    // A Texture from "name.ktx2", a Spritesheet from its ".json" (whose
    // image is read with ".ktx2" in place of its extension), a BitmapFont
    // from its ".fnt". Loaded once: again gives the same one.
    template <class T = Texture> static Promise<Ref<T>> load(std::string id);
    // Each by its extension, for `get`, `Texture::from` and `Sprite::from`.
    static Promise<void> load(std::initializer_list<const char *> ids);
    template <class T = Texture> static Ref<T> get(const std::string &id);
    static Promise<void> unload(std::string id);
};

// ---- The scene ---------------------------------------------------------------
struct Bounds {
    float minX = INFINITY, minY = INFINITY, maxX = -INFINITY, maxY = -INFINITY;
    void add(const Matrix &m, const Rectangle &r) {
        for (int i = 0; i < 4; i++) {
            Point p = m.apply({r.x + (i & 1 ? r.width : 0), r.y + (i & 2 ? r.height : 0)});
            minX = std::min(minX, p.x), minY = std::min(minY, p.y), maxX = std::max(maxX, p.x), maxY = std::max(maxY, p.y);
        }
    }
    Rectangle rectangle() const { return maxX >= minX ? Rectangle(minX, minY, maxX - minX, maxY - minY) : Rectangle(); }
};
struct Container : Object {
    struct Options {
        Point position, scale = 1, pivot, skew;
        float rotation = 0, alpha = 1;
        Color tint;
        bool visible = true;
        int zIndex = 0;
        bool sortableChildren = false;
        std::string label;
    };
    Point position, scale = 1, pivot, skew;
    float rotation = 0; // radians
    float alpha = 1;
    Color tint;
    bool visible = true, renderable = true;
    int zIndex = 0;
    bool sortableChildren = false;
    BlendMode blendMode = "inherit";
    std::string label;
    Container *parent = nullptr;
    std::vector<Ref<Container>> children;
    Matrix localTransform, worldTransform; // as of the last render
    float worldAlpha = 1;
    float &x = position.x, &y = position.y;

    float getAngle() const { return rotation * 57.29577951f; }
    void setAngle(float degrees) { rotation = degrees / 57.29577951f; }
    virtual float getWidth() { return std::abs(scale.x) * getLocalBounds().width; }
    virtual float getHeight() { return std::abs(scale.y) * getLocalBounds().height; }
    virtual void setWidth(float v) {
        float w = getLocalBounds().width;
        if (w != 0)
            scale.x = (scale.x < 0 ? -v : v) / w;
    }
    virtual void setHeight(float v) {
        float h = getLocalBounds().height;
        if (h != 0)
            scale.y = (scale.y < 0 ? -v : v) / h;
    }
    Property<Container, &Container::getAngle, &Container::setAngle> angle{this};
    Property<Container, &Container::getWidth, &Container::setWidth> width{this};
    Property<Container, &Container::getHeight, &Container::setHeight> height{this};

    Container() = default;
    Container(const Options &o) { apply(o); }
    ~Container() override {
        for (auto &c : children)
            c->parent = nullptr;
    }
    template <class T> Ref<T> addChild(T *child) { return addChildAt(child, children.size()); }
    template <class T> Ref<T> addChild(const Ref<T> &child) { return addChild(child.get()); }
    template <class T> Ref<T> addChildAt(T *child, size_t index) {
        Ref<T> keep(child);
        if (child->parent)
            child->parent->detach(child);
        child->parent = this;
        children.insert(children.begin() + std::min(index, children.size()), Ref<Container>(child));
        return keep;
    }
    template <class T> Ref<T> removeChild(T *child) {
        Ref<T> keep(child);
        if (child && child->parent == this) {
            detach(child);
            child->parent = nullptr;
        }
        return keep;
    }
    template <class T> Ref<T> removeChild(const Ref<T> &child) { return removeChild(child.get()); }
    Ref<Container> removeChildAt(size_t index) { return index < children.size() ? removeChild(children[index].get()) : nullptr; }
    void removeChildren() {
        for (auto &c : children)
            c->parent = nullptr;
        children.clear();
    }
    void removeFromParent() {
        if (parent)
            parent->removeChild(this);
    }
    Ref<Container> getChildAt(size_t index) const { return index < children.size() ? children[index] : nullptr; }
    int getChildIndex(const Container *child) const {
        for (size_t i = 0; i < children.size(); i++)
            if (children[i].get() == child)
                return int(i);
        return -1;
    }
    void setChildIndex(Container *child, size_t index) {
        if (child && child->parent == this)
            addChildAt(child, index);
    }
    Ref<Container> getChildByLabel(const std::string &name, bool deep = false) const {
        for (auto &c : children)
            if (c->label == name)
                return c;
        for (auto &c : children)
            if (auto found = deep ? c->getChildByLabel(name, true) : nullptr)
                return found;
        return nullptr;
    }
    // Out of its parent, and its children out of it. Whoever still holds it keeps it.
    void destroy() {
        Ref<Container> self(this);
        removeFromParent();
        removeChildren();
    }
    Point getGlobalPosition() { return parent ? parent->world().apply(position) : position; }
    Point toGlobal(Point p) { return world().apply(p); }
    Point toLocal(Point p, Container *from = nullptr) { return world().applyInverse(from ? from->toGlobal(p) : p); }
    Rectangle getLocalBounds() {
        Bounds b;
        bounds(Matrix(), b);
        return b.rectangle();
    }
    Rectangle getBounds() {
        Bounds b;
        bounds(world(), b);
        return b.rectangle();
    }
    struct Size {
        float width, height;
    };
    Size getSize() { return {getWidth(), getHeight()}; }
    void setSize(float w, float h) { setWidth(w), setHeight(h); }

    // What the renderer asks of an object.
    virtual Rectangle content() { return {}; }
    virtual void draw(Renderer &, uint32_t rgba, uint8_t blend) { (void)rgba, (void)blend; }
    void render(Renderer &r, const Matrix &within, float alphaWithin, uint32_t tintWithin, uint8_t blendWithin);
    void updateLocalTransform() {
        if (rotation != turned || skew.x != skewed.x || skew.y != skewed.y) {
            turned = rotation, skewed = skew;
            cx = std::cos(rotation + skew.y), sx = std::sin(rotation + skew.y);
            cy = -std::sin(rotation - skew.x), sy = std::cos(rotation - skew.x);
        }
        Matrix &m = localTransform;
        m.a = cx * scale.x, m.b = sx * scale.x, m.c = cy * scale.y, m.d = sy * scale.y;
        m.tx = position.x - (pivot.x * m.a + pivot.y * m.c), m.ty = position.y - (pivot.x * m.b + pivot.y * m.d);
    }

  protected:
    void apply(const Options &o) {
        position = o.position, scale = o.scale, pivot = o.pivot, skew = o.skew, rotation = o.rotation, alpha = o.alpha;
        tint = o.tint, visible = o.visible, zIndex = o.zIndex, sortableChildren = o.sortableChildren, label = o.label;
    }

  private:
    float turned = 0, cx = 1, sx = 0, cy = 0, sy = 1;
    Point skewed;
    void detach(Container *child) {
        for (size_t i = 0; i < children.size(); i++)
            if (children[i].get() == child) {
                children.erase(children.begin() + i);
                return;
            }
    }
    Matrix world() {
        Matrix m = parent ? parent->world() : Matrix();
        updateLocalTransform();
        return m.append(localTransform);
    }
    void bounds(const Matrix &m, Bounds &b) {
        Rectangle own = content();
        if (own.width > 0 && own.height > 0)
            b.add(m, own);
        for (auto &c : children)
            if (c->visible) {
                c->updateLocalTransform();
                c->bounds(m.clone().append(c->localTransform), b);
            }
    }
};

struct Sprite : Container {
    struct Options {
        Ref<Texture> texture;
        Point anchor = NAN;
        Point position, scale = 1;
        float rotation = 0, alpha = 1;
        Color tint;
        float x = NAN, y = NAN, width = NAN, height = NAN;
    };
    Ref<Texture> texture;
    Point anchor;
    Sprite(Ref<Texture> t = Texture::EMPTY) : texture(t ? t : Texture::EMPTY), anchor(texture->defaultAnchor) {}
    Sprite(const Options &o) : Sprite(o.texture) {
        position = o.position, scale = o.scale, rotation = o.rotation, alpha = o.alpha, tint = o.tint;
        if (!std::isnan(o.anchor.x))
            anchor = o.anchor;
        if (!std::isnan(o.x))
            x = o.x;
        if (!std::isnan(o.y))
            y = o.y;
        if (!std::isnan(o.width))
            setWidth(o.width);
        if (!std::isnan(o.height))
            setHeight(o.height);
    }
    static Ref<Sprite> from(const std::string &id) { return new Sprite(Texture::from(id)); }
    static Ref<Sprite> from(Ref<Texture> t) { return new Sprite(t); }
    // A sprite's size is its texture's, scaled, whatever its children are.
    float getWidth() override { return std::abs(scale.x) * texture->orig.width; }
    float getHeight() override { return std::abs(scale.y) * texture->orig.height; }
    void setWidth(float v) override {
        if (texture->orig.width != 0)
            scale.x = (scale.x < 0 ? -v : v) / texture->orig.width;
    }
    void setHeight(float v) override {
        if (texture->orig.height != 0)
            scale.y = (scale.y < 0 ? -v : v) / texture->orig.height;
    }
    Rectangle content() override { return {-anchor.x * texture->orig.width, -anchor.y * texture->orig.height, texture->orig.width, texture->orig.height}; }
    void draw(Renderer &r, uint32_t rgba, uint8_t blend) override;
};

struct AnimatedSprite : Sprite {
    std::vector<Ref<Texture>> textures;
    float animationSpeed = 1; // frames of it a ticker frame
    bool loop = true, playing = false;
    int currentFrame = 0;
    std::function<void()> onComplete, onLoop;
    std::function<void(int)> onFrameChange;
    AnimatedSprite(std::vector<Ref<Texture>> frames) : Sprite(frames.empty() ? Texture::EMPTY : frames[0]), textures(std::move(frames)) {}
    ~AnimatedSprite() override { stop(); }
    int totalFrames() const { return int(textures.size()); }
    void play() {
        if (playing || textures.empty())
            return;
        playing = true;
        Ticker::shared().add([this](Ticker &t) { update(t); }, this, UPDATE_PRIORITY_HIGH);
    }
    void stop() {
        if (playing)
            Ticker::shared().remove(this);
        playing = false;
    }
    void gotoAndStop(int frame) {
        stop();
        show(float(frame));
    }
    void gotoAndPlay(int frame) {
        show(float(frame));
        play();
    }
    void update(Ticker &t) {
        float next = time + animationSpeed * t.deltaTime, n = float(textures.size());
        if (!loop && (next < 0 || next >= n)) {
            gotoAndStop(next < 0 ? 0 : int(n) - 1);
            if (onComplete)
                onComplete();
            return;
        }
        bool around = next < 0 || next >= n;
        show(next - std::floor(next / n) * n);
        if (around && onLoop)
            onLoop();
    }

  private:
    float time = 0;
    void show(float at) {
        time = at;
        int frame = std::clamp(int(at), 0, std::max(0, int(textures.size()) - 1));
        if (frame != currentFrame && !textures.empty()) {
            currentFrame = frame;
            texture = textures[frame];
            if (onFrameChange)
                onFrameChange(frame);
        }
    }
};

// A whole texture repeated over a rectangle. (Not a frame of a sheet: a GPU repeats only whole textures.)
struct TilingSprite : Container {
    struct Options {
        Ref<Texture> texture;
        float width = 256, height = 256;
        Point tilePosition, tileScale = 1, anchor;
    };
    Ref<Texture> texture;
    Point tilePosition, tileScale = 1, anchor;
    TilingSprite(const Options &o) : texture(o.texture ? o.texture : Texture::EMPTY), tilePosition(o.tilePosition), tileScale(o.tileScale), anchor(o.anchor), w(o.width), h(o.height) {}
    float getWidth() override { return w; }
    float getHeight() override { return h; }
    void setWidth(float v) override { w = v; }
    void setHeight(float v) override { h = v; }
    Rectangle content() override { return {-anchor.x * w, -anchor.y * h, w, h}; }
    void draw(Renderer &r, uint32_t rgba, uint8_t blend) override;

  private:
    float w, h;
};

// A texture whose border keeps its size as the middle stretches.
struct NineSliceSprite : Container {
    struct Options {
        Ref<Texture> texture;
        float leftWidth = 10, topHeight = 10, rightWidth = 10, bottomHeight = 10;
        float width = NAN, height = NAN;
        Point anchor;
    };
    Ref<Texture> texture;
    float leftWidth, topHeight, rightWidth, bottomHeight;
    Point anchor;
    NineSliceSprite(const Options &o)
        : texture(o.texture ? o.texture : Texture::EMPTY), leftWidth(o.leftWidth), topHeight(o.topHeight), rightWidth(o.rightWidth), bottomHeight(o.bottomHeight), anchor(o.anchor),
          w(std::isnan(o.width) ? texture->width : o.width), h(std::isnan(o.height) ? texture->height : o.height) {}
    float getWidth() override { return w; }
    float getHeight() override { return h; }
    void setWidth(float v) override { w = v; }
    void setHeight(float v) override { h = v; }
    Rectangle content() override { return {-anchor.x * w, -anchor.y * h, w, h}; }
    void draw(Renderer &r, uint32_t rgba, uint8_t blend) override;

  private:
    float w, h;
};

// Many light sprites with no children of their own.
struct Particle : Object {
    struct Options {
        Ref<Texture> texture;
        float x = 0, y = 0, scaleX = 1, scaleY = 1, anchorX = 0, anchorY = 0, rotation = 0, alpha = 1;
        Color tint;
    };
    Ref<Texture> texture;
    float x = 0, y = 0, scaleX = 1, scaleY = 1, anchorX = 0, anchorY = 0, rotation = 0, alpha = 1;
    Color tint;
    Particle(Ref<Texture> t) : texture(t) {}
    Particle(const Options &o) : texture(o.texture), x(o.x), y(o.y), scaleX(o.scaleX), scaleY(o.scaleY), anchorX(o.anchorX), anchorY(o.anchorY), rotation(o.rotation), alpha(o.alpha), tint(o.tint) {}
};
struct ParticleContainer : Container {
    struct Options {
        // Accepted for PixiJS's sake: here everything may change each frame.
        struct {
            bool vertex = false, position = true, rotation = false, uvs = false, color = false;
        } dynamicProperties;
    };
    std::vector<Ref<Particle>> particleChildren;
    ParticleContainer() = default;
    ParticleContainer(const Options &) {}
    Ref<Particle> addParticle(Particle *p) {
        particleChildren.emplace_back(p);
        return p;
    }
    Ref<Particle> removeParticle(Particle *p) {
        Ref<Particle> keep(p);
        std::erase_if(particleChildren, [p](const Ref<Particle> &q) { return q.get() == p; });
        return keep;
    }
    void removeParticles() { particleChildren.clear(); }
    void draw(Renderer &r, uint32_t rgba, uint8_t blend) override;
};

// Shapes, kept as one drawing of the vector device and compiled when they change.
struct Graphics : Container {
    struct FillStyle {
        Color color;
        float alpha = 1;
    };
    struct StrokeStyle {
        Color color;
        float width = 1, alpha = 1;
    };
    Graphics() = default;
    ~Graphics() override { zeusGraphicsDestroy(g); }
    Graphics &clear() { return zeusGraphicsClear(g), *this; }
    Graphics &moveTo(float px, float py) { return zeusGraphicsMoveTo(g, px, py), *this; }
    Graphics &lineTo(float px, float py) { return zeusGraphicsLineTo(g, px, py), *this; }
    Graphics &quadraticCurveTo(float cpx, float cpy, float px, float py) { return zeusGraphicsQuadTo(g, cpx, cpy, px, py), *this; }
    Graphics &bezierCurveTo(float x1, float y1, float x2, float y2, float px, float py) { return zeusGraphicsCurveTo(g, x1, y1, x2, y2, px, py), *this; }
    Graphics &arc(float px, float py, float radius, float start, float end, bool counterclockwise = false) { return zeusGraphicsArc(g, px, py, radius, start, end, counterclockwise), *this; }
    Graphics &closePath() { return zeusGraphicsClose(g), *this; }
    Graphics &rect(float px, float py, float w, float h) { return zeusGraphicsRect(g, px, py, w, h), *this; }
    Graphics &roundRect(float px, float py, float w, float h, float radius = 20) { return zeusGraphicsRoundRect(g, px, py, w, h, radius), *this; }
    Graphics &circle(float px, float py, float radius) { return zeusGraphicsEllipse(g, px, py, radius, radius), *this; }
    Graphics &ellipse(float px, float py, float rx, float ry) { return zeusGraphicsEllipse(g, px, py, rx, ry), *this; }
    Graphics &poly(std::initializer_list<float> xy, bool close = true) { return zeusGraphicsPoly(g, xy.begin(), xy.size() / 2, close), *this; }
    Graphics &poly(const std::vector<Point> &points, bool close = true) { return zeusGraphicsPoly(g, &points.data()->x, points.size(), close), *this; }
    Graphics &fill(Color color = {}) { return fill(FillStyle{color}); }
    Graphics &fill(FillStyle s) { return zeusGraphicsFill(g, rgba(s.color, s.alpha)), *this; }
    Graphics &stroke(Color color = {}) { return stroke(StrokeStyle{color}); }
    Graphics &stroke(StrokeStyle s) { return zeusGraphicsStroke(g, rgba(s.color, s.alpha), s.width), *this; }
    Rectangle content() override {
        float b[4];
        zeusGraphicsBounds(g, b);
        return {b[0], b[1], b[2], b[3]};
    }
    void draw(Renderer &r, uint32_t rgba, uint8_t blend) override;

  private:
    ZeusGraphics *g = zeusGraphicsCreate();
    static uint32_t rgba(Color c, float alpha) { return c.value << 8 | uint32_t(std::clamp(alpha, 0.f, 1.f) * 255 + 0.5f); }
};

// Text in a bitmap font that Assets loaded, by the font's face name.
struct BitmapText : Container {
    struct Style {
        std::string fontFamily;
        float fontSize = 0; // the font's own size if zero
        Color fill;
        float letterSpacing = 0;
        bool wordWrap = false;
        float wordWrapWidth = 100;
        // "left", "center" or "right"
        std::string align = "left";
    };
    struct Options {
        std::string text;
        Style style;
        Point anchor, position;
    };
    std::string text;
    Style style;
    Point anchor;
    BitmapText(const Options &o) : text(o.text), style(o.style), anchor(o.anchor) { position = o.position; }
    Rectangle content() override {
        layout();
        return {-anchor.x * laidWidth, -anchor.y * laidHeight, laidWidth, laidHeight};
    }
    void draw(Renderer &r, uint32_t rgba, uint8_t blend) override;

  private:
    std::string laidText;
    Style laid;
    std::vector<ZeusGlyph> glyphs;
    Ref<BitmapFont> font;
    float laidWidth = 0, laidHeight = 0;
    bool fresh = false;
    void layout();
};

// ---- Renderer and Application ------------------------------------------------
struct Renderer {
    struct Background {
        Color color = 0x000000;
        float alpha = 1;
    } background;
    struct Options {
        Container *container = nullptr;
        Ref<RenderTexture> target;
        bool clear = true;
    };
    float width = 0, height = 0;
    Rectangle screen;
    bool antialias = false;
    // Onto the screen, and shown. With a target, into that texture.
    void render(Container *container);
    void render(const Options &o);
    void resize(int w, int h);

    // For objects drawing themselves: room for sprites of a texture, with
    // a sprite list's flags, and where a rectangle under a transform goes.
    static uint32_t flags(const TextureSource &source, uint8_t blend) {
        return (source.scaleMode.nearest ? ZEUS_SPRITE_NEAREST : 0) | (source.addressMode.repeat ? ZEUS_SPRITE_REPEAT : 0) | (source.premultiplied ? ZEUS_SPRITE_PREMULTIPLIED : 0) | uint32_t(blend) << 4;
    }
    ZeusSprite *sprites(const TextureSource &source, uint32_t flags, size_t count);
    void place(ZeusSprite *s, const Matrix &m, float x, float y, float w, float h) const {
        s->a = m.a * w * sx, s->b = m.b * w * sy, s->c = m.c * h * sx, s->d = m.d * h * sy;
        s->x = (m.a * x + m.c * y + m.tx) * sx, s->y = (m.b * x + m.d * y + m.ty) * sy;
    }
    void drawing(ZeusVector scene, const Matrix &m, uint32_t rgba);
    zeus::gpu::Surface surface;
    float sx = 1, sy = 1; // canvas units a pixel of the target

  private:
    WGPUCommandEncoder encoder = nullptr;
    WGPUTexture target = nullptr;
    ZeusVectorStyle style = ZEUS_VECTOR_STYLE_INIT;
    bool resizing = false;
    void pass(Container *c, WGPUTexture to, float w, float h, uint32_t clear, bool keep);
    void flush();
};
struct ApplicationOptions {
    Color background = 0x000000;
    float backgroundAlpha = 1;
    // The console's suggested picture if zero, followed as it changes.
    int width = 0, height = 0;
    // Smooth edges for shapes, at four samples a pixel. Sprites do not need it.
    bool antialias = false;
    bool autoStart = true;
};
struct Application {
    using Options = ApplicationOptions;
    Ref<Container> stage = new Container;
    Renderer renderer;
    Ticker ticker;
    Rectangle &screen = renderer.screen;
    Application() = default;
    Application(const Application &) = delete;
    Promise<void> init(Options o = {});
    void render();
    void start() { ticker.start(); }
    void stop() { ticker.stop(); }

  private:
    bool follow = false;
};

// ---- What is shared ----------------------------------------------------------
namespace detail {
struct State {
    zeus::gpu::Instance instance;
    zeus::gpu::Adapter adapter;
    zeus::gpu::Device device;
    zeus::gpu::Queue queue;
    bool requesting = false, ready = false, playing = false, requested = false, resized = false;
    std::vector<std::coroutine_handle<>> waiters;
    std::vector<Ticker *> tickers;
    std::unordered_map<std::string, std::string> aliases;
    std::unordered_map<std::string, Ref<Texture>> textures;
    std::unordered_map<std::string, Ref<Spritesheet>> sheets;
    std::unordered_map<std::string, Ref<BitmapFont>> fonts, faces;
};
inline State &state() {
    static State *s = new State; // never destroyed: objects may outlive `main`
    return *s;
}
[[noreturn]] inline void fatal(const char *what, WebError error) {
    std::fprintf(stderr, "pixi: %s (error %d)\n", what, int(error));
    if (!state().ready)
        webReady(1);
    std::exit(1);
}
inline void schedule();
inline void frame(double ms) {
    State &s = state();
    s.requested = false;
    auto all = s.tickers; // a listener may start or stop one
    for (Ticker *t : all)
        if (std::find(s.tickers.begin(), s.tickers.end(), t) != s.tickers.end() && t->started)
            t->update(ms);
    schedule();
}
inline void schedule() {
    State &s = state();
    if (s.playing && !s.requested && std::any_of(s.tickers.begin(), s.tickers.end(), [](Ticker *t) { return t->started; }))
        s.requested = requestAnimationFrame(frame) != 0;
}
// The device, asked for once and shared by all that load or draw.
inline Promise<void> gpu() {
    State &s = state();
    if (s.device)
        co_return;
    if (s.requesting) {
        struct Wait {
            bool await_ready() { return bool(state().device); }
            void await_suspend(std::coroutine_handle<> h) { state().waiters.push_back(h); }
            void await_resume() {}
        };
        co_await Wait{};
        co_return;
    }
    s.requesting = true;
    s.instance = zeus::gpu::Instance(wgpuCreateInstance(nullptr));
    auto adapter = co_await zeus::gpu::request_adapter(s.instance);
    if (!adapter)
        fatal("no GPU adapter", adapter.error());
    s.adapter = std::move(*adapter);
    // Whichever compressed formats this console's GPU reads.
    WGPUFeatureName wanted[3];
    size_t count = 0;
    for (auto f : {WGPUFeatureName_TextureCompressionBC, WGPUFeatureName_TextureCompressionETC2, WGPUFeatureName_TextureCompressionASTC})
        if (wgpuAdapterHasFeature(s.adapter.get(), f))
            wanted[count++] = f;
    WGPUDeviceDescriptor desc = WGPU_DEVICE_DESCRIPTOR_INIT;
    desc.requiredFeatureCount = count;
    desc.requiredFeatures = wanted;
    desc.uncapturedErrorCallbackInfo.callback = [](WGPUDevice const *, WGPUErrorType, WGPUStringView message, void *, void *) {
        std::fprintf(stderr, "WebGPU: %.*s\n", int(message.length), message.data);
    };
    auto device = co_await zeus::gpu::request_device(s.adapter, &desc);
    if (!device)
        fatal("no GPU device", device.error());
    s.queue = zeus::gpu::Queue(wgpuDeviceGetQueue(device->get()));
    // One white pixel, for rectangles of plain colour.
    WGPUTextureDescriptor one = WGPU_TEXTURE_DESCRIPTOR_INIT;
    one.usage = WGPUTextureUsage_TextureBinding | WGPUTextureUsage_CopyDst;
    one.format = WGPUTextureFormat_RGBA8Unorm;
    one.size = {1, 1, 1};
    auto source = new TextureSource;
    source->gpu = zeus::gpu::Texture(wgpuDeviceCreateTexture(device->get(), &one));
    Texture::WHITE = new Texture(source);
    WGPUTexelCopyTextureInfo to = WGPU_TEXEL_COPY_TEXTURE_INFO_INIT;
    to.texture = source->gpu.get();
    WGPUTexelCopyBufferLayout layout = WGPU_TEXEL_COPY_BUFFER_LAYOUT_INIT;
    layout.bytesPerRow = 4;
    layout.rowsPerImage = 1;
    const uint32_t white = 0xffffffff;
    auto wrote = co_await zeus::gpu::write_texture_async(s.queue, to, zeus::Buffer::copy(std::as_bytes(std::span(&white, 1))), layout, {1, 1, 1});
    if (!wrote)
        fatal("cannot write a texture", wrote.error());
    s.device = std::move(*device);
    for (auto h : std::exchange(s.waiters, {}))
        h.resume();
}
inline std::string resolve(const std::string &id) {
    auto alias = state().aliases.find(id);
    return alias == state().aliases.end() ? id : alias->second;
}
// "art/sheet.json" and "sheet.png": "art/sheet.ktx2".
inline std::string beside(const std::string &file, const std::string &image) {
    auto slash = file.find_last_of('/');
    auto dot = image.find_last_of('.');
    return (slash == std::string::npos ? "" : file.substr(0, slash + 1)) + image.substr(0, dot) + ".ktx2";
}
inline zeus::Future<std::string> text(std::string url) {
    auto bytes = co_await zeus::fetch(url);
    if (!bytes) {
        std::fprintf(stderr, "pixi: cannot fetch %s\n", url.c_str());
        co_return std::unexpected(bytes.error());
    }
    std::string s(bytes->size(), 0);
    bytes->read(std::as_writable_bytes(std::span(s)));
    co_return s;
}
inline zeus::Future<Ref<Texture>> load(std::string id, Texture *) {
    State &s = state();
    if (auto found = s.textures.find(id); found != s.textures.end())
        co_return found->second;
    std::string url = resolve(id);
    co_await gpu();
    auto record = co_await zeus::fetch(url + "?info");
    TextureInfo info{};
    if (!record || record->read(std::as_writable_bytes(std::span(&info, 1))) != sizeof info) {
        std::fprintf(stderr, "pixi: %s is not a texture of the manifest\n", url.c_str());
        co_return std::unexpected(record ? WEB_INVALID : record.error());
    }
    WGPUTextureDescriptor desc = WGPU_TEXTURE_DESCRIPTOR_INIT;
    desc.usage = WGPUTextureUsage_TextureBinding | WGPUTextureUsage_CopyDst;
    desc.format = WGPUTextureFormat(info.format);
    desc.size = {info.width, info.height, 1};
    desc.mipLevelCount = info.mipLevelCount;
    Ref<TextureSource> source = new TextureSource;
    source->gpu = zeus::gpu::Texture(wgpuDeviceCreateTexture(s.device.get(), &desc));
    source->width = float(info.width), source->height = float(info.height);
    const bool blocks = info.format >= WGPUTextureFormat_BC1RGBAUnorm;
    for (uint32_t level = 0; level < info.mipLevelCount; level++) {
        auto image = co_await zeus::fetch(url + "?level=" + std::to_string(level));
        if (!image)
            co_return std::unexpected(image.error());
        uint32_t w = std::max(info.width >> level, 1u), h = std::max(info.height >> level, 1u);
        // Blocks are 4 by 4 texels, and a part of one is a whole one.
        uint32_t across = blocks ? (w + 3) / 4 : w, down = blocks ? (h + 3) / 4 : h;
        WGPUTexelCopyTextureInfo to = WGPU_TEXEL_COPY_TEXTURE_INFO_INIT;
        to.texture = source->gpu.get();
        to.mipLevel = level;
        WGPUTexelCopyBufferLayout layout = WGPU_TEXEL_COPY_BUFFER_LAYOUT_INIT;
        layout.bytesPerRow = uint32_t(image->size() / down);
        layout.rowsPerImage = down;
        auto wrote = co_await zeus::gpu::write_texture_async(s.queue, to, *image, layout, {blocks ? across * 4 : w, blocks ? down * 4 : h, 1});
        if (!wrote)
            co_return std::unexpected(wrote.error());
    }
    Ref<Texture> texture = new Texture(source);
    s.textures[id] = texture;
    co_return texture;
}
inline zeus::Future<Ref<Spritesheet>> load(std::string id, Spritesheet *) {
    State &s = state();
    if (auto found = s.sheets.find(id); found != s.sheets.end())
        co_return found->second;
    std::string url = resolve(id);
    auto json = co_await text(url);
    if (!json)
        co_return std::unexpected(json.error());
    const ZeusSheet *parsed = zeusSheetParse(json->data(), json->size());
    if (!parsed || !parsed->image) {
        std::fprintf(stderr, "pixi: %s is not a sprite sheet\n", url.c_str());
        zeusSheetFree(parsed);
        co_return std::unexpected(WEB_INVALID);
    }
    std::string image = beside(url, parsed->image);
    zeusSheetFree(parsed);
    auto texture = co_await load(image, static_cast<Texture *>(nullptr));
    if (!texture)
        co_return std::unexpected(texture.error());
    Ref<Spritesheet> sheet = new Spritesheet(*texture, std::move(*json));
    co_await sheet->parse();
    s.sheets[id] = sheet;
    co_return sheet;
}
inline zeus::Future<Ref<BitmapFont>> load(std::string id, BitmapFont *) {
    State &s = state();
    if (auto found = s.fonts.find(id); found != s.fonts.end())
        co_return found->second;
    std::string url = resolve(id);
    auto file = co_await text(url);
    if (!file)
        co_return std::unexpected(file.error());
    Ref<BitmapFont> font = new BitmapFont;
    font->font = zeusFontParse(file->data(), file->size());
    if (!font->font) {
        std::fprintf(stderr, "pixi: %s is not a bitmap font\n", url.c_str());
        co_return std::unexpected(WEB_INVALID);
    }
    for (size_t i = 0; i < font->font->pageCount; i++) {
        auto page = co_await load(beside(url, font->font->pages[i]), static_cast<Texture *>(nullptr));
        if (!page)
            co_return std::unexpected(page.error());
        font->pages.push_back(*page);
    }
    font->fontFamily = font->font->face;
    s.fonts[id] = s.faces[font->fontFamily] = font;
    co_return font;
}
inline bool ends(const std::string &s, const char *with) {
    size_t n = std::strlen(with);
    return s.size() >= n && !s.compare(s.size() - n, n, with);
}
inline uint32_t multiply(uint32_t a, uint32_t b) {
    return ((a >> 16) * (b >> 16) / 255) << 16 | ((a >> 8 & 255) * (b >> 8 & 255) / 255) << 8 | (a & 255) * (b & 255) / 255;
}
// The game's own start: `co_await`s above all, as a module's top level.
inline void startup(Promise<void> game) {
    std::move(game).then([] {
        state().ready = true;
        webReady(0);
    });
}
inline int run() {
    State &s = state();
    s.playing = true;
    for (Ticker *t : s.tickers)
        t->lastTime = -1;
    schedule();
    return 0;
}
} // namespace detail

// The game is `Promise<void> game()`: what a PixiJS module does at its top
// level. Play starts when it returns.
#define PIXI_MAIN(game)                                                                                                \
    extern "C" void webStartup() { pixi::detail::startup(game()); }                                                    \
    int main() { return pixi::detail::run(); }

// ---- Ticker ------------------------------------------------------------------
inline Ticker::~Ticker() { stop(); }
inline Ticker &Ticker::shared() {
    static Ticker *t = [] {
        auto made = new Ticker;
        made->autoStart = true;
        return made;
    }();
    return *t;
}
inline Ticker &Ticker::listen(std::function<void(Ticker &)> fn, const void *context, int priority, bool once) {
    auto at = std::find_if(listeners.begin(), listeners.end(), [=](auto &l) { return l->priority < priority; });
    listeners.insert(at, std::make_shared<Listener>(Listener{std::move(fn), context, priority, once}));
    if (autoStart)
        start();
    return *this;
}
inline Ticker &Ticker::remove(const void *context) {
    std::erase_if(listeners, [=](auto &l) { return l->context == context && !(l->alive = false); });
    return *this;
}
inline void Ticker::start() {
    if (started)
        return;
    started = true;
    lastTime = -1;
    auto &all = detail::state().tickers;
    if (std::find(all.begin(), all.end(), this) == all.end())
        all.push_back(this);
    detail::schedule();
}
inline void Ticker::stop() {
    started = false;
    std::erase(detail::state().tickers, this);
}
inline void Ticker::update(double now) {
    if (lastTime < 0)
        lastTime = lastFrame = now;
    float elapsed = float(now - lastTime);
    if (maxFPS > 0) {
        // No more often than asked, without drifting off the display's beat.
        float least = 1000 / maxFPS, since = float(now - lastFrame);
        if (since + 0.5f < least)
            return;
        lastFrame = now - std::fmod(since, least);
    }
    FPS = elapsed > 0 ? 1000 / elapsed : FPS;
    elapsedMS = std::min(elapsed, minFPS > 0 ? 1000 / minFPS : elapsed);
    deltaMS = elapsedMS * speed;
    deltaTime = deltaMS * 0.06f;
    lastTime = now;
    auto all = listeners; // a listener may add or remove one
    for (auto &l : all) {
        if (!l->alive)
            continue;
        if (l->once) {
            l->alive = false;
            std::erase(listeners, l);
        }
        l->fn(*this);
    }
}

// ---- Assets ------------------------------------------------------------------
inline void Assets::add(Entry e) { detail::state().aliases[e.alias] = e.src; }
template <class T> Promise<Ref<T>> Assets::load(std::string id) { return detail::load(std::move(id), static_cast<T *>(nullptr)); }
inline Promise<void> Assets::load(std::initializer_list<const char *> ids) {
    std::vector<std::string> all(ids.begin(), ids.end());
    for (auto &id : all) {
        std::string url = detail::resolve(id);
        if (detail::ends(url, ".json"))
            co_await load<Spritesheet>(id);
        else if (detail::ends(url, ".fnt") || detail::ends(url, ".xml"))
            co_await load<BitmapFont>(id);
        else
            co_await load<Texture>(id);
    }
}
template <> inline Ref<Texture> Assets::get<Texture>(const std::string &id) {
    auto &all = detail::state().textures;
    auto found = all.find(id);
    return found == all.end() ? nullptr : found->second;
}
template <> inline Ref<Spritesheet> Assets::get<Spritesheet>(const std::string &id) {
    auto &all = detail::state().sheets;
    auto found = all.find(id);
    return found == all.end() ? nullptr : found->second;
}
template <> inline Ref<BitmapFont> Assets::get<BitmapFont>(const std::string &id) {
    auto &all = detail::state().fonts;
    auto found = all.find(id);
    return found == all.end() ? nullptr : found->second;
}
inline Promise<void> Assets::unload(std::string id) {
    auto &s = detail::state();
    if (auto sheet = s.sheets.find(id); sheet != s.sheets.end()) {
        for (auto &[name, texture] : sheet->second->textures)
            s.textures.erase(name);
        s.sheets.erase(sheet);
    }
    if (auto font = s.fonts.find(id); font != s.fonts.end()) {
        s.faces.erase(font->second->fontFamily);
        s.fonts.erase(font);
    }
    s.textures.erase(id);
    co_return;
}
inline Ref<Texture> Texture::from(const std::string &id) {
    if (auto found = Assets::get<Texture>(id))
        return found;
    std::fprintf(stderr, "pixi: Texture.from(\"%s\") before Assets.load\n", id.c_str());
    return EMPTY;
}
inline Promise<void> Spritesheet::parse() {
    const ZeusSheet *sheet = zeusSheetParse(data.data(), data.size());
    if (!sheet || !texture)
        detail::fatal("not a sprite sheet", WEB_INVALID);
    std::vector<Ref<Texture>> made;
    for (size_t i = 0; i < sheet->frameCount; i++) {
        const ZeusSheetFrame &f = sheet->frames[i];
        float k = 1 / sheet->scale;
        Texture::Options o;
        o.source = texture->source;
        o.frame = f.rotated ? Rectangle(f.x, f.y, f.h, f.w) : Rectangle(f.x, f.y, f.w, f.h);
        o.orig = {0, 0, f.sourceW * k, f.sourceH * k};
        if (f.trimmed)
            o.trim = {f.sourceX * k, f.sourceY * k, f.w * k, f.h * k};
        if (f.anchorX >= 0)
            o.defaultAnchor = {f.anchorX, f.anchorY};
        o.rotate = f.rotated ? 2 : 0;
        made.push_back(new Texture(o));
        textures[f.name] = detail::state().textures[f.name] = made.back();
    }
    for (size_t i = 0; i < sheet->animationCount; i++) {
        auto &frames = animations[sheet->animations[i].name];
        for (size_t n = 0; n < sheet->animations[i].count; n++)
            frames.push_back(made[sheet->animations[i].frames[n]]);
    }
    zeusSheetFree(sheet);
    co_return;
}
inline Ref<RenderTexture> RenderTexture::create(Options o) {
    auto &s = detail::state();
    if (!s.device)
        detail::fatal("RenderTexture.create before app.init");
    WGPUTextureDescriptor desc = WGPU_TEXTURE_DESCRIPTOR_INIT;
    desc.usage = WGPUTextureUsage_TextureBinding | WGPUTextureUsage_RenderAttachment;
    desc.format = WGPUTextureFormat_RGBA8Unorm;
    desc.size = {uint32_t(std::max(o.width, 1)), uint32_t(std::max(o.height, 1)), 1};
    Ref<TextureSource> source = new TextureSource;
    source->gpu = zeus::gpu::Texture(wgpuDeviceCreateTexture(s.device.get(), &desc));
    source->width = float(desc.size.width), source->height = float(desc.size.height);
    source->premultiplied = true;
    return new RenderTexture(source);
}

// ---- Drawing -------------------------------------------------------------------
inline void Container::render(Renderer &r, const Matrix &within, float alphaWithin, uint32_t tintWithin, uint8_t blendWithin) {
    if (!visible)
        return;
    updateLocalTransform();
    worldTransform = within;
    worldTransform.append(localTransform);
    worldAlpha = alphaWithin * alpha;
    if (!(worldAlpha > 0))
        return;
    uint32_t colour = tint.value == 0xffffff ? tintWithin : detail::multiply(tintWithin, tint.value);
    uint8_t blend = blendMode.value == 4 ? blendWithin : blendMode.value;
    if (renderable)
        draw(r, colour << 8 | uint32_t(std::min(worldAlpha, 1.f) * 255 + 0.5f), blend);
    auto before = [](const Ref<Container> &a, const Ref<Container> &b) { return a->zIndex < b->zIndex; };
    if (sortableChildren && !std::is_sorted(children.begin(), children.end(), before))
        std::stable_sort(children.begin(), children.end(), before);
    for (auto &c : children)
        c->render(r, worldTransform, worldAlpha, colour, blend);
}
inline void Sprite::draw(Renderer &r, uint32_t rgba, uint8_t blend) {
    const Texture &t = *texture;
    if (!t.source || !t.source->gpu)
        return;
    float w = t.trimmed ? t.trim.width : t.orig.width, h = t.trimmed ? t.trim.height : t.orig.height;
    float left = (t.trimmed ? t.trim.x : 0) - anchor.x * t.orig.width, top = (t.trimmed ? t.trim.y : 0) - anchor.y * t.orig.height;
    ZeusSprite *s = r.sprites(*t.source, Renderer::flags(*t.source, blend), 1);
    if (t.rotate) {
        // The source holds it turned a quarter clockwise: its columns are our rows, upwards.
        Matrix m = worldTransform;
        m.tx += m.c * (top + h) + m.a * left, m.ty += m.d * (top + h) + m.b * left;
        std::swap(m.a, m.c), std::swap(m.b, m.d);
        m.a = -m.a, m.b = -m.b;
        r.place(s, m, 0, 0, h, w);
    } else
        r.place(s, worldTransform, left, top, w, h);
    s->u = t.frame.x / t.source->width, s->v = t.frame.y / t.source->height;
    s->w = t.frame.width / t.source->width, s->h = t.frame.height / t.source->height;
    s->tint = rgba;
}
inline void TilingSprite::draw(Renderer &r, uint32_t rgba, uint8_t blend) {
    const TextureSource *source = texture->source.get();
    if (!source || !source->gpu || !(w > 0 && h > 0))
        return;
    float tw = source->width * tileScale.x, th = source->height * tileScale.y;
    ZeusSprite *s = r.sprites(*source, Renderer::flags(*source, blend) | ZEUS_SPRITE_REPEAT, 1);
    r.place(s, worldTransform, -anchor.x * w, -anchor.y * h, w, h);
    s->u = -tilePosition.x / tw, s->v = -tilePosition.y / th, s->w = w / tw, s->h = h / th;
    s->tint = rgba;
}
inline void NineSliceSprite::draw(Renderer &r, uint32_t rgba, uint8_t blend) {
    const Texture &t = *texture;
    if (!t.source || !t.source->gpu)
        return;
    ZeusSprite cells[9];
    const Matrix &m = worldTransform;
    const float world[6] = {m.a * r.sx, m.b * r.sy, m.c * r.sx, m.d * r.sy, m.tx * r.sx, m.ty * r.sy};
    const float frame[4] = {t.frame.x / t.source->width, t.frame.y / t.source->height, t.frame.width / t.source->width, t.frame.height / t.source->height};
    size_t n = zeusSpriteNineSlice(cells, world, -anchor.x * w, -anchor.y * h, w, h, frame, t.orig.width, t.orig.height, leftWidth, topHeight, rightWidth, bottomHeight, rgba);
    if (n)
        std::memcpy(r.sprites(*t.source, Renderer::flags(*t.source, blend), n), cells, n * sizeof *cells);
}
inline void ParticleContainer::draw(Renderer &r, uint32_t rgba, uint8_t blend) {
    const Matrix &m = worldTransform;
    size_t i = 0, n = particleChildren.size();
    while (i < n) {
        const TextureSource *source = particleChildren[i]->texture ? particleChildren[i]->texture->source.get() : nullptr;
        size_t end = i + 1;
        while (end < n && end - i < 4096 && particleChildren[end]->texture && particleChildren[end]->texture->source.get() == source)
            end++;
        if (!source || !source->gpu) {
            i = end;
            continue;
        }
        ZeusSprite *s = r.sprites(*source, Renderer::flags(*source, blend), end - i);
        for (; i < end; i++, s++) {
            const Particle &p = *particleChildren[i];
            const Texture &t = *p.texture;
            Matrix local;
            if (p.rotation != 0) {
                float cs = std::cos(p.rotation), sn = std::sin(p.rotation);
                local = {cs * p.scaleX, sn * p.scaleX, -sn * p.scaleY, cs * p.scaleY, p.x, p.y};
            } else
                local = {p.scaleX, 0, 0, p.scaleY, p.x, p.y};
            Matrix world = m;
            world.append(local);
            r.place(s, world, -p.anchorX * t.orig.width, -p.anchorY * t.orig.height, t.orig.width, t.orig.height);
            s->u = t.frame.x / source->width, s->v = t.frame.y / source->height;
            s->w = t.frame.width / source->width, s->h = t.frame.height / source->height;
            uint32_t colour = p.tint.value == 0xffffff ? rgba >> 8 : detail::multiply(rgba >> 8, p.tint.value);
            s->tint = colour << 8 | uint32_t(float(rgba & 255) * std::clamp(p.alpha, 0.f, 1.f) + 0.5f);
        }
    }
}
inline void Graphics::draw(Renderer &r, uint32_t rgba, uint8_t) {
    if (ZeusVector scene = zeusGraphicsScene(g))
        r.drawing(scene, worldTransform, rgba);
}
inline void BitmapText::layout() {
    auto &faces = detail::state().faces;
    auto face = faces.find(style.fontFamily);
    Ref<BitmapFont> now = face == faces.end() ? nullptr : face->second;
    bool same = fresh && now.get() == font.get() && text == laidText && style.fontSize == laid.fontSize && style.letterSpacing == laid.letterSpacing &&
                style.wordWrap == laid.wordWrap && style.wordWrapWidth == laid.wordWrapWidth && style.align == laid.align;
    if (same)
        return;
    fresh = true, font = now, laidText = text, laid = style;
    glyphs.clear();
    laidWidth = laidHeight = 0;
    if (!font)
        return;
    float scale = style.fontSize > 0 ? style.fontSize / font->font->size : 1;
    float align = style.align == "center" ? 0.5f : style.align == "right" ? 1 : 0;
    float wrap = style.wordWrap ? style.wordWrapWidth : 0;
    glyphs.resize(text.size());
    size_t n = zeusFontLayout(font->font, text.data(), text.size(), scale, style.letterSpacing, wrap, align, glyphs.data(), glyphs.size(), &laidWidth, &laidHeight);
    glyphs.resize(std::min(n, glyphs.size()));
}
inline void BitmapText::draw(Renderer &r, uint32_t rgba, uint8_t blend) {
    layout();
    if (!font)
        return;
    uint32_t colour = style.fill.value == 0xffffff ? rgba : detail::multiply(rgba >> 8, style.fill.value) << 8 | (rgba & 255);
    float left = -anchor.x * laidWidth, top = -anchor.y * laidHeight;
    for (const ZeusGlyph &g : glyphs) {
        if (g.page >= font->pages.size() || !font->pages[g.page]->source->gpu)
            continue;
        const TextureSource &page = *font->pages[g.page]->source;
        ZeusSprite *s = r.sprites(page, Renderer::flags(page, blend), 1);
        r.place(s, worldTransform, left + g.x, top + g.y, g.w, g.h);
        s->u = g.u / page.width, s->v = g.v / page.height, s->w = g.uw / page.width, s->h = g.vh / page.height;
        s->tint = colour;
    }
}

// ---- Renderer ------------------------------------------------------------------
inline ZeusSprite *Renderer::sprites(const TextureSource &source, uint32_t flags, size_t count) {
    ZeusSprite *room = zeusSpriteAdd(source.gpu.get(), flags, count);
    if (!room) {
        flush();
        room = zeusSpriteAdd(source.gpu.get(), flags, count);
        if (!room)
            detail::fatal("no room for sprites in an empty batch");
    }
    return room;
}
inline void Renderer::drawing(ZeusVector scene, const Matrix &m, uint32_t rgba) {
    if (zeusVectorRoom() < 9)
        flush();
    const ZeusVectorTransform t = {m.a * sx, m.b * sy, m.c * sx, m.d * sy, m.tx * sx, m.ty * sy};
    zeusVectorDrawTransform(scene, &t, rgba);
}
// A batch holds a megabyte: what is recorded is drawn, and the next goes over it.
inline void Renderer::flush() {
    if (!zeusVectorEncode(encoder, target))
        std::fprintf(stderr, "pixi: %s\n", zeusVectorError());
    style.flags |= ZEUS_VECTOR_LOAD;
    zeusVectorBeginBatch(&style, 0);
}
inline void Renderer::pass(Container *c, WGPUTexture to, float w, float h, uint32_t clear, bool keep) {
    auto &s = detail::state();
    zeus::gpu::CommandEncoder made(wgpuDeviceCreateCommandEncoder(s.device.get(), nullptr));
    encoder = made.get(), target = to, sx = 1280 / w, sy = 720 / h;
    style = ZEUS_VECTOR_STYLE_INIT;
    style.flags = (antialias ? 0 : ZEUS_VECTOR_ALIASED) | (keep ? ZEUS_VECTOR_LOAD : 0);
    zeusVectorBeginBatch(&style, clear);
    if (c)
        c->render(*this, Matrix(), 1, 0xffffff, 0);
    if (!zeusVectorEncode(encoder, target))
        std::fprintf(stderr, "pixi: %s\n", zeusVectorError());
    zeus::gpu::CommandBuffer commands(wgpuCommandEncoderFinish(made.get(), nullptr));
    WGPUCommandBuffer raw = commands.get();
    wgpuQueueSubmit(s.queue.get(), 1, &raw);
    encoder = nullptr, target = nullptr;
}
inline void Renderer::render(Container *container) {
    if (!surface)
        return;
    WGPUSurfaceTexture current = WGPU_SURFACE_TEXTURE_INIT;
    wgpuSurfaceGetCurrentTexture(surface.get(), &current);
    zeus::gpu::Texture picture(current.texture);
    if (!picture)
        return;
    pass(container, picture.get(), width, height, background.color.value << 8 | uint32_t(std::clamp(background.alpha, 0.f, 1.f) * 255 + 0.5f), false);
    wgpuSurfacePresent(surface.get());
}
inline void Renderer::render(const Options &o) {
    if (!o.target)
        return render(o.container);
    const TextureSource &to = *o.target->source;
    pass(o.container, to.gpu.get(), to.width, to.height, 0, !o.clear);
}
inline void Renderer::resize(int w, int h) {
    if (resizing || (float(w) == width && float(h) == height) || w <= 0 || h <= 0)
        return;
    resizing = true;
    WGPUSurfaceConfiguration config = WGPU_SURFACE_CONFIGURATION_INIT;
    config.device = detail::state().device.get();
    config.format = WGPUTextureFormat_RGBA8Unorm;
    config.width = uint32_t(w), config.height = uint32_t(h);
    // The old picture size is drawn until the new surface is ready.
    zeus::gpu::configure_async(surface, config).then([this, w, h](zeus::Result<void> done) {
        resizing = false;
        if (done)
            width = float(w), height = float(h), screen = {0, 0, width, height};
    });
}

// ---- Application ---------------------------------------------------------------
inline Promise<void> Application::init(Options o) {
    co_await detail::gpu();
    auto &s = detail::state();
    renderer.background = {o.background, o.backgroundAlpha};
    renderer.antialias = o.antialias;
    follow = o.width <= 0 || o.height <= 0;
    int w = follow ? windowInnerWidth() : o.width, h = follow ? windowInnerHeight() : o.height;
    WGPUSurfaceDescriptor made = WGPU_SURFACE_DESCRIPTOR_INIT;
    renderer.surface = zeus::gpu::Surface(wgpuInstanceCreateSurface(s.instance.get(), &made));
    WGPUSurfaceConfiguration config = WGPU_SURFACE_CONFIGURATION_INIT;
    config.device = s.device.get();
    config.format = WGPUTextureFormat_RGBA8Unorm;
    config.width = uint32_t(w), config.height = uint32_t(h);
    auto configured = co_await zeus::gpu::configure_async(renderer.surface, config);
    if (!configured)
        detail::fatal("cannot configure the screen", configured.error());
    renderer.width = float(w), renderer.height = float(h), renderer.screen = {0, 0, float(w), float(h)};
    if (!zeusSpritePrepare(config.format, o.antialias ? 0 : ZEUS_VECTOR_ALIASED))
        detail::fatal("the sprite device is missing");
    if (follow)
        addEventListener(EVENT_RESIZE, [](const Event *) { detail::state().resized = true; });
    ticker.add([this] { render(); }, this, UPDATE_PRIORITY_LOW);
    if (o.autoStart)
        ticker.start();
}
inline void Application::render() {
    if (follow && std::exchange(detail::state().resized, false))
        renderer.resize(windowInnerWidth(), windowInnerHeight());
    renderer.render(stage);
}
} // namespace pixi
