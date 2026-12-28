// PixiJS's API in C++: catch ten drops. Move the scoop with the arrow keys,
// A and D, a pointer or the left stick. The JavaScript this was ported from,
// line by line, is in the SDK guide.
#include <pixi.hpp>
#include <unordered_set>
using namespace pixi;

static Application app;
static std::unordered_set<uint32_t> keys;
static float pointer = -1;
struct Drop {
    Ref<Graphics> sprite;
    float x, y, vx, vy;
};

static Promise<void> game() {
    co_await app.init({.background = 0x0b112c, .antialias = true});
    auto board = app.stage->addChild(new Container());
    board->scale.set(float(windowInnerWidth()) / 1280);

    const uint32_t ink = 0x101937, mint = 0x55f1ce, pink = 0xff6681, gold = 0xffc45c;
    auto art = board->addChild(new Graphics());
    art->roundRect(160, 18, 960, 684, 64).fill(0x253365).roundRect(174, 31, 932, 658, 54).fill(0x141e43);
    for (float x : {174.f, 1106.f})
        for (float y = 96; y < 650; y += 48)
            art->roundRect(x - 5, y, 10, 22, 5).fill(0x637cea);
    static std::vector<Point> pegs;
    for (int row = 0; row < 5; row++) {
        int n = row % 2 ? 8 : 7;
        for (int i = 0; i < n; i++) {
            float x = 640 + (float(i) - float(n - 1) / 2) * 106, y = 140 + float(row) * 97;
            pegs.push_back({x, y});
            art->circle(x, y + 6, 18).fill(ink).circle(x, y, 16).fill(0x394d95).circle(x, y, 11).fill(0x95afff).circle(x - 3, y - 3, 5).fill(0xd9e7ff);
        }
    }

    // A row of lights on each side records catches. One circuit is ten points.
    static std::vector<std::array<Ref<Sprite>, 2>> lamps;
    for (int i = 0; i < 10; i++) {
        std::array<Ref<Sprite>, 2> pair;
        for (int side = 0; side < 2; side++) {
            float x = side ? 1198 : 82, y = 603 - 54 * float(i);
            art->roundRect(x - 29, y - 18, 58, 36, 14).fill(0x202c58);
            auto lamp = board->addChild(new Sprite(Texture::WHITE));
            lamp->position.set(x - 18, y - 7);
            lamp->width = 36;
            lamp->height = 14;
            lamp->tint = 0x405486;
            pair[side] = lamp;
        }
        lamps.push_back(pair);
    }
    auto scoop = board->addChild(new Graphics());
    scoop->roundRect(-88, -10, 176, 32, 16).fill(0x218c9d).roundRect(-88, -16, 176, 28, 14).fill(mint).roundRect(-53, -6, 106, 7, 4).fill(0xd1fff2);
    scoop->position.set(640, 633);
    addEventListener(EVENT_KEYDOWN, [](const Event *e) { keys.insert(e->keyboard.code); });
    addEventListener(EVENT_KEYUP, [](const Event *e) { keys.erase(e->keyboard.code); });
    addEventListener(EVENT_POINTERDOWN, [](const Event *e) { pointer = float(e->pointer.clientX); });
    addEventListener(EVENT_POINTERMOVE, [](const Event *e) { pointer = e->pointer.buttons ? float(e->pointer.clientX) : pointer; });

    static std::vector<Drop> drops;
    for (int i = 0; i < 12; i++) {
        uint32_t color = std::array{pink, gold, mint}[i % 3];
        auto sprite = board->addChild(new Graphics());
        sprite->circle(0, 4, 21).fill(ink).circle(0, 0, 19).fill(color).circle(-5, -6, 6).fill(0xffffff).circle(0, 0, 15).stroke({.color = 0xffffff, .width = 2, .alpha = 0.35f});
        drops.push_back({sprite, 240 + float(i) * 70, -float(i) * 56, i % 2 ? -1.f : 1.f, 1});
    }

    static int caught = 0, frames = 0;
    app.ticker.add([=](Ticker &ticker) {
        Gamepad pads[GAMEPADS];
        navigatorGetGamepads(pads);
        float stick = pads[0].connected ? float(pads[0].axes[0]) : 0;
        float move = keys.contains(ArrowLeft) || keys.contains(KeyA) ? -1 : keys.contains(ArrowRight) || keys.contains(KeyD) ? 1 : stick;
        if (pointer >= 0)
            scoop->x = board->toLocal({pointer, 0}).x, pointer = -1;
        scoop->x = std::clamp(scoop->x + move * 15 * ticker.deltaTime, 276.f, 1004.f);
        for (Drop &d : drops) {
            // Fall, and bounce off the walls and the pegs.
            d.vy += 0.27f * ticker.deltaTime;
            d.x += d.vx * ticker.deltaTime, d.y += d.vy * ticker.deltaTime;
            if (d.x < 199 || d.x > 1081)
                d.vx = d.x < 199 ? std::abs(d.vx) * 0.9f : -std::abs(d.vx) * 0.9f;
            for (Point peg : pegs) {
                float nx = d.x - peg.x, ny = d.y - peg.y, far = std::hypot(nx, ny);
                if (far < 32 && far > 0) {
                    nx /= far, ny /= far;
                    float into = d.vx * nx + d.vy * ny;
                    if (into < 0)
                        d.vx -= 1.78f * into * nx, d.vy -= 1.78f * into * ny;
                    d.x = peg.x + nx * 32, d.y = peg.y + ny * 32;
                }
            }
            d.sprite->position.set(d.x, d.y);
            d.sprite->rotation += d.vx * 0.02f * ticker.deltaTime;
            bool hit = d.vy > 0 && std::abs(d.y - 620) < 14 && std::abs(d.x - scoop->x) < 88;
            if (hit) {
                if (caught == int(lamps.size())) {
                    for (auto &pair : lamps)
                        for (auto &lamp : pair)
                            lamp->tint = 0x405486;
                    caught = 0;
                }
                for (auto &lamp : lamps[caught++])
                    lamp->tint = gold;
            }
            if (hit || d.y > 780) {
                d.x = 240 + float(std::rand() % 800), d.y = -60;
                d.vx = float(std::rand() % 400) / 100 - 2, d.vy = 1;
            }
        }
        if (++frames == 12)
            consoleLog("PixiJS for C++ running");
    });
    app.ticker.maxFPS = 60;
}
PIXI_MAIN(game)
