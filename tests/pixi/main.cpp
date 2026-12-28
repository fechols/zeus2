// What the PixiJS layer answers, checked against what PixiJS answers.
// Packed with the Sprites example's files.
#include <pixi.hpp>
using namespace pixi;

static_assert(Color("#ff8800") == 0xff8800 && Color("#f80") == 0xff8800 && Color(0x1ff8800) == 0xff8800);
static Application app;
static int failures;
static void check(bool ok, const char *what) {
    if (!ok) {
        std::fprintf(stderr, "FAILED: %s\n", what);
        failures++;
    }
}
static bool near(float a, float b) { return std::abs(a - b) < 0.01f; }
static bool near(Point p, float x, float y) { return near(p.x, x) && near(p.y, y); }
static bool near(Rectangle r, float x, float y, float w, float h) { return near(r.x, x) && near(r.y, y) && near(r.width, w) && near(r.height, h); }

static Promise<void> game() {
    co_await app.init({.width = 640, .height = 360, .autoStart = false});
    check(near(app.screen, 0, 0, 640, 360), "the screen is the size asked for");

    // Transforms, as PixiJS composes them.
    Ref<Container> parent = new Container();
    parent->position.set(100, 50);
    parent->scale.set(2);
    parent->angle = 90;
    auto child = parent->addChild(new Container());
    child->x = 10;
    check(near(child->toGlobal({0, 0}), 100, 70), "toGlobal");
    check(near(child->toLocal({100, 70}), 0, 0), "toLocal");
    check(near(child->getGlobalPosition(), 100, 70), "getGlobalPosition");
    check(near(parent->rotation, 1.5708f), "angle sets rotation");
    Ref<Container> pivoted = new Container();
    pivoted->pivot.set(10, 20);
    pivoted->position.set(5, 5);
    check(near(pivoted->toGlobal({10, 20}), 5, 5), "the pivot lands on the position");

    // A sprite's size is its texture's.
    Ref<Sprite> lamp = new Sprite(Texture::WHITE);
    lamp->anchor.set(0.5f);
    lamp->position.set(10, 10);
    lamp->width = 36;
    lamp->height = 14;
    check(near(lamp->scale.x, 36) && near(lamp->width, 36), "width scales a sprite");
    check(near(lamp->getBounds(), -8, 3, 36, 14), "getBounds of an anchored sprite");
    lamp->scale.x = -2;
    lamp->width = 10;
    check(near(lamp->scale.x, -10), "width keeps the sign of the scale");
    Ref<Container> group = new Container();
    group->addChild(lamp.get());
    lamp->scale.set(4, 2);
    lamp->position.set(0, 0);
    check(near(group->getLocalBounds(), -2, -1, 4, 2) && near(group->width, 4), "a container is as large as its children");
    group->width = 8;
    check(near(group->scale.x, 2), "width scales a container");

    // Children.
    Ref<Container> list = new Container();
    auto a = list->addChild(new Container()), b = list->addChild(new Container()), c = list->addChildAt(new Container(), 0);
    c->label = "c";
    b->addChild(new Container())->label = "deep";
    check(list->getChildIndex(c) == 0 && list->getChildIndex(a) == 1 && list->children.size() == 3, "addChildAt");
    list->setChildIndex(c, 2);
    check(list->getChildIndex(c) == 2 && list->getChildAt(0) == a, "setChildIndex");
    check(list->getChildByLabel("c") == c && !list->getChildByLabel("deep") && list->getChildByLabel("deep", true), "getChildByLabel");
    Ref<Container> other = new Container();
    other->addChild(a);
    check(a->parent == other && list->children.size() == 2, "a child has one parent");
    other->removeChild(a);
    check(!a->parent && other->children.empty(), "removeChild");
    b->removeFromParent();
    check(list->children.size() == 1, "removeFromParent");

    // A ticker calls by priority, once where asked, and never what was removed.
    Ticker ticker;
    std::string order;
    int context = 0;
    ticker.add([&] { order += 'n'; });
    ticker.add([&] { order += 'h'; }, nullptr, UPDATE_PRIORITY_HIGH);
    ticker.addOnce([&] { order += 'o'; });
    ticker.add([&] { order += 'x'; }, &context);
    ticker.remove(&context);
    ticker.update(1000);
    ticker.update(1000 + 1000 / 60.0);
    check(order == "hnohn", "ticker order");
    check(near(ticker.deltaTime, 1) && near(ticker.deltaMS, 16.667f) && near(ticker.FPS, 60), "deltaTime is in sixtieths of a second");
    ticker.speed = 2;
    ticker.update(1000 + 3000 / 60.0);
    check(near(ticker.deltaTime, 4) && near(ticker.elapsedMS, 33.333f), "speed");
    ticker.update(9000);
    check(near(ticker.elapsedMS, 100), "minFPS caps a long frame");
    // At most 20 a second, on a beat of 50 ms, from a display that shows one every 20 ms.
    ticker.speed = 1, ticker.maxFPS = 20;
    ticker.update(10000);
    order.clear();
    for (int i = 1; i <= 6; i++)
        ticker.update(10000 + i * 20);
    check(order == "hnhn" && near(ticker.deltaMS, 40), "maxFPS skips frames");

    // The sheet: trimmed and rotated frames, anchors and animations.
    auto sheet = co_await Assets::load<Spritesheet>("sheet.json");
    check(sheet == (co_await Assets::load<Spritesheet>("sheet.json")).get(), "an asset is loaded once");
    auto coin = sheet->textures["coin.png"], star = sheet->textures["star.png"], mote = Texture::from("mote0.png");
    check(coin && near(coin->width, 40) && coin->trimmed && near(coin->trim, 6, 6, 28, 28) && near(coin->frame, 202, 2, 28, 28), "a trimmed frame");
    check(star && star->rotate && near(star->width, 40) && near(star->height, 24) && near(star->frame, 52, 52, 24, 40), "a rotated frame");
    check(mote == sheet->textures["mote0.png"] && near((new Sprite(mote))->anchor, 0.5f, 1), "a frame's anchor");
    check(near(Sprite::from("coin.png")->getBounds(), 0, 0, 40, 40), "a trimmed sprite keeps its size");
    Assets::add({.alias = "tile", .src = "tile.ktx2"});
    auto tile = co_await Assets::load("tile");
    check(near(tile->width, 64) && Assets::get("tile") == tile, "an alias");
    co_await Assets::unload("tile");
    check(!Assets::get("tile"), "unload");

    // An animation plays on the shared ticker and stops at its end.
    Ref<AnimatedSprite> hop = new AnimatedSprite(sheet->animations["hop"]);
    int changes = 0, completed = 0;
    hop->loop = false;
    hop->animationSpeed = 0.5f;
    hop->onFrameChange = [&](int) { changes++; };
    hop->onComplete = [&] { completed++; };
    hop->play();
    for (int i = 0; i <= 12; i++)
        Ticker::shared().update(20000 + i * 1000 / 60.0);
    check(hop->totalFrames() == 4 && hop->currentFrame == 3 && changes == 3 && completed == 1 && !hop->playing, "an animation ends on its last frame");
    check(hop->texture == sheet->textures["mote3.png"], "an animation shows its frame");
    // A long pause counts as a tenth of a second: six frames at this speed, once around and two on.
    int loops = 0;
    hop->loop = true;
    hop->animationSpeed = 1;
    hop->onLoop = [&] { loops++; };
    hop->gotoAndPlay(0);
    Ticker::shared().update(30000);
    check(hop->playing && hop->currentFrame == 2 && loops == 1, "an animation loops");
    hop->stop();

    // Text is laid out in the font's own metrics.
    co_await Assets::load<BitmapFont>("font.fnt");
    Ref<BitmapText> text = new BitmapText({.text = "Zeus", .style = {.fontFamily = "Noto Sans"}});
    float one = text->width, line = text->height;
    check(one > 40 && one < 90 && line > 30 && line < 60, "text has the font's size");
    text->style.fontSize = 64;
    check(near(text->width, one * 2), "fontSize scales text");
    text->style.fontSize = 0;
    text->text = "Zeus Zeus Zeus";
    text->style.wordWrap = true;
    text->style.wordWrapWidth = one * 1.5f;
    check(near(text->height, line * 3) && text->width <= one * 1.5f, "text wraps at words");
    text->text = "Zeus\nZeus";
    check(near(text->height, line * 2), "a line break");
    Ref<BitmapText> missing = new BitmapText({.text = "Zeus", .style = {.fontFamily = "No such font"}});
    check(missing->width == 0, "text in a font that is not loaded is empty");

    // Shapes have bounds, and drawing into a texture sorts by zIndex.
    Ref<Graphics> shape = new Graphics();
    shape->rect(10, 20, 30, 40).fill(0xff0000);
    check(near(shape->getLocalBounds(), 10, 20, 30, 40), "the bounds of a shape");
    Ref<Container> sorted = new Container();
    sorted->sortableChildren = true;
    auto front = sorted->addChild(new Container()), back = sorted->addChild(new Container());
    front->zIndex = 5;
    auto target = RenderTexture::create({.width = 64, .height = 64});
    app.renderer.render({.container = sorted, .target = target});
    check(near(target->width, 64) && sorted->getChildAt(0) == back && sorted->getChildAt(1) == front, "zIndex orders children when drawn");

    if (failures)
        detail::fatal("PixiJS checks failed");
    consoleLog("PixiJS checks passed in C++");
    app.ticker.add([] { app.render(); });
    app.start();
}
PIXI_MAIN(game)
