// PixiJS's sprites in C++: a sheet, an animation, particles, a tiled
// background, a nine-slice panel, bitmap text and a render texture. The
// number in config.txt is how many motes bounce, to find what a console
// holds, and "aa" after it asks for antialiasing.
#include <pixi.hpp>
using namespace pixi;

static Application app;
static uint32_t seed = 1;
static float rnd() {
    seed = seed * 1664525u + 1013904223u;
    return float(seed >> 8) / 16777216.f;
}
struct Mote {
    Ref<Particle> particle;
    float vx, vy;
};
struct Hopper {
    Ref<AnimatedSprite> sprite;
    float speed;
};

static Promise<void> game() {
    int count = 400;
    bool smooth = false;
    if (auto config = co_await zeus::fetch("config.txt")) {
        char text[32] = {};
        config->read(std::as_writable_bytes(std::span(text, sizeof text - 1)));
        count = std::max(std::atoi(text), 0);
        smooth = std::strstr(text, "aa");
    }
    co_await app.init({.background = 0x0b112c, .antialias = smooth});
    auto sheet = co_await Assets::load<Spritesheet>("sheet.json");
    auto tile = co_await Assets::load("tile.ktx2");
    co_await Assets::load<BitmapFont>("font.fnt");
    const uint32_t colors[] = {0xff6681, 0xffc45c, 0x55f1ce, 0x95afff, 0xffffff};

    auto world = app.stage->addChild(new Container());
    world->scale.set(app.screen.width / 1280);
    auto sky = world->addChild(new TilingSprite({.texture = tile, .width = 1280, .height = 720}));

    // Stars add their light to what is under them.
    static std::vector<Ref<Sprite>> stars;
    for (int i = 0; i < 24; i++) {
        auto star = world->addChild(new Sprite(sheet->textures["star.png"]));
        star->anchor.set(0.3f, 0.5f);
        star->position.set(rnd() * 1280, rnd() * 300);
        star->rotation = 2.6f;
        star->blendMode = "add";
        star->tint = colors[i % 5];
        stars.push_back(star);
    }

    // The crowd: particles, the lightest sprites there are.
    auto crowd = world->addChild(new ParticleContainer());
    static std::vector<Mote> motes;
    for (int i = 0; i < count; i++) {
        auto particle = crowd->addParticle(new Particle({.texture = sheet->textures["mote0.png"], .x = rnd() * 1280, .y = rnd() * 600, .anchorX = 0.5f, .anchorY = 1, .tint = colors[i % 5]}));
        motes.push_back({particle, rnd() * 8 - 4, rnd() * 4});
    }

    // Hoppers play the sheet's animation, the nearer in front of the farther.
    auto ground = world->addChild(new Container());
    ground->sortableChildren = true;
    static std::vector<Hopper> hoppers;
    for (int i = 0; i < 10; i++) {
        auto hopper = ground->addChild(new AnimatedSprite(sheet->animations["hop"]));
        hopper->position.set(rnd() * 1280, 560 + rnd() * 150);
        hopper->zIndex = int(hopper->y);
        hopper->scale.set(1 + (hopper->y - 560) / 150);
        hopper->tint = colors[i % 4];
        hopper->animationSpeed = 0.12f + rnd() * 0.08f;
        hopper->play();
        hoppers.push_back({hopper, (rnd() < 0.5f ? -1 : 1) * (1 + rnd() * 2)});
    }
    static std::vector<Ref<Sprite>> coins;
    for (int i = 0; i < 8; i++) {
        auto coin = world->addChild(Sprite::from("coin.png"));
        coin->anchor.set(0.5f);
        coin->position.set(160 + float(i) * 137, 420);
        coins.push_back(coin);
    }

    // A badge drawn once into a texture, then shown as any sprite is.
    auto badge = RenderTexture::create({.width = 192, .height = 192});
    Ref<Container> scene = new Container();
    scene->addChild(new Graphics())->circle(96, 96, 92).fill(0x637cea).circle(96, 96, 78).fill(0x141e43).circle(96, 96, 70).stroke({.color = 0x55f1ce, .width = 4});
    auto letter = scene->addChild(new BitmapText({.text = "Z2", .style = {.fontFamily = "Noto Sans", .fontSize = 72, .fill = 0xffc45c}, .anchor = 0.5f, .position = {96, 96}}));
    app.renderer.render({.container = scene, .target = badge});
    auto medal = world->addChild(new Sprite(badge));
    medal->anchor.set(0.5f);
    medal->position.set(1180, 100);
    medal->scale.set(0.5f);

    // A panel whose border keeps its size, and text in a bitmap font.
    auto panel = world->addChild(new NineSliceSprite({.texture = sheet->textures["panel.png"], .leftWidth = 16, .topHeight = 16, .rightWidth = 16, .bottomHeight = 16, .width = 430, .height = 72}));
    panel->position.set(24, 24);
    auto label = panel->addChild(new BitmapText({.text = "", .style = {.fontFamily = "Noto Sans", .fontSize = 28}, .anchor = {0, 0.5f}, .position = {22, 36}}));

    static int frames = 0;
    static float clock = 0;
    app.ticker.add([=](Ticker &ticker) {
        float dt = ticker.deltaTime;
        clock += dt;
        sky->tilePosition.x -= 0.5f * dt;
        sky->tilePosition.y += 0.25f * dt;
        for (size_t i = 0; i < stars.size(); i++)
            stars[i]->alpha = 0.55f + 0.45f * std::sin(clock * 0.05f + float(i));
        for (Mote &m : motes) {
            Particle &p = *m.particle;
            m.vy += 0.3f * dt;
            p.x += m.vx * dt, p.y += m.vy * dt;
            if (p.x < 24 || p.x > 1256)
                m.vx = p.x < 24 ? std::abs(m.vx) : -std::abs(m.vx);
            if (p.y > 700) {
                p.y = 700;
                m.vy = -(6 + rnd() * 9);
            }
        }
        for (Hopper &h : hoppers) {
            AnimatedSprite &s = *h.sprite;
            s.x += h.speed * s.scale.y * dt;
            if (s.x < -40 || s.x > 1320)
                h.speed = s.x < 0 ? std::abs(h.speed) : -std::abs(h.speed);
            s.scale.x = h.speed < 0 ? -s.scale.y : s.scale.y;
        }
        for (size_t i = 0; i < coins.size(); i++) {
            coins[i]->y = 420 + 14 * std::sin(clock * 0.06f + float(i) * 0.8f);
            coins[i]->scale.x = std::cos(clock * 0.07f + float(i) * 0.8f);
        }
        medal->rotation += 0.01f * dt;
        if (frames++ % 30 == 0) {
            char text[64];
            std::snprintf(text, sizeof text, "%d motes at %.0f fps", int(motes.size()), ticker.FPS);
            label->text = text;
        }
        if (frames == 12)
            consoleLog("PixiJS sprites for C++ running");
    });
}
PIXI_MAIN(game)
