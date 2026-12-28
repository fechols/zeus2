//! PixiJS's sprites in Rust: a sheet, an animation, particles, a tiled
//! background, a nine-slice panel, bitmap text and a render texture. The
//! number in config.txt is how many motes bounce, to find what a console
//! holds, and "aa" after it asks for antialiasing.
use zeus::pixi::*;

struct Mote {
    particle: Particle,
    vx: f32,
    vy: f32,
}

async fn game() -> zeus::Result<()> {
    let app = Application::new();
    let config = zeus::fetch("config.txt").await.map(|b| b.to_vec()).unwrap_or_default();
    let config = String::from_utf8_lossy(&config);
    let count = config.split_whitespace().next().and_then(|n| n.parse().ok()).unwrap_or(400);
    app.init(ApplicationOptions { background: 0x0b112c, antialias: config.contains("aa"), ..Default::default() }).await?;
    let sheet = Assets::load_spritesheet("sheet.json").await?;
    let tile = Assets::load("tile.ktx2").await?;
    Assets::load_bitmap_font("font.fnt").await?;
    let colors = [0xff6681, 0xffc45c, 0x55f1ce, 0x95afff, 0xffffff];
    let mut seed = 1u32;
    let mut rnd = move || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as f32 / 16777216.
    };
    let frame = |name| sheet.texture(name).unwrap_or_else(Texture::empty);

    let world = app.stage().add_child(Container::new());
    world.scale().set(app.screen().width / 1280.);
    let sky = world.add_child(TilingSprite::new(&tile, 1280., 720.));

    // Stars add their light to what is under them.
    let mut stars = Vec::new();
    for i in 0..24 {
        let star = world.add_child(Sprite::new(&frame("star.png")));
        star.anchor().set((0.3, 0.5));
        star.position().set((rnd() * 1280., rnd() * 300.));
        star.set_rotation(2.6);
        star.set_blend_mode(BlendMode::Add);
        star.set_tint(colors[i % 5]);
        stars.push(star);
    }

    // The crowd: particles, the lightest sprites there are.
    let crowd = world.add_child(ParticleContainer::new());
    let mut motes = Vec::new();
    for i in 0..count {
        let particle = crowd.add_particle(Particle::new(&frame("mote0.png")));
        particle.set_x(rnd() * 1280.);
        particle.set_y(rnd() * 600.);
        particle.set_anchor_x(0.5);
        particle.set_anchor_y(1.);
        particle.set_tint(colors[i % 5]);
        motes.push(Mote { particle, vx: rnd() * 8. - 4., vy: rnd() * 4. });
    }

    // Hoppers play the sheet's animation, the nearer in front of the farther.
    let ground = world.add_child(Container::new());
    ground.set_sortable_children(true);
    let mut hoppers = Vec::new();
    for i in 0..10 {
        let hopper = ground.add_child(AnimatedSprite::new(&sheet.animation("hop")));
        hopper.position().set((rnd() * 1280., 560. + rnd() * 150.));
        hopper.set_z_index(hopper.y() as i32);
        hopper.scale().set(1. + (hopper.y() - 560.) / 150.);
        hopper.set_tint(colors[i % 4]);
        hopper.set_animation_speed(0.12 + rnd() * 0.08);
        hopper.play();
        let way = if rnd() < 0.5 { -1. } else { 1. };
        hoppers.push((hopper, way * (1. + rnd() * 2.)));
    }
    let mut coins = Vec::new();
    for i in 0..8 {
        let coin = world.add_child(Sprite::from("coin.png"));
        coin.anchor().set(0.5);
        coin.position().set((160. + i as f32 * 137., 420.));
        coins.push(coin);
    }

    // A badge drawn once into a texture, then shown as any sprite is.
    let badge = RenderTexture::create(192, 192)?;
    let scene = Container::new();
    scene.add_child(Graphics::new()).circle(96., 96., 92.).fill(0x637cea).circle(96., 96., 78.).fill(0x141e43).circle(96., 96., 70.).stroke(StrokeStyle { color: 0x55f1ce, width: 4., alpha: 1. });
    let letter = scene.add_child(BitmapText::new("Z2", TextStyle { font_family: "Noto Sans".into(), font_size: 72., fill: 0xffc45c, ..Default::default() }));
    letter.anchor().set(0.5);
    letter.position().set((96., 96.));
    app.renderer().render_to(&scene, &badge, true);
    let medal = world.add_child(Sprite::new(&badge));
    medal.anchor().set(0.5);
    medal.position().set((1180., 100.));
    medal.scale().set(0.5);

    // A panel whose border keeps its size, and text in a bitmap font.
    let panel = world.add_child(NineSliceSprite::new(
        &frame("panel.png"),
        NineSliceOptions { left_width: 16., top_height: 16., right_width: 16., bottom_height: 16., width: Some(430.), height: Some(72.) },
    ));
    panel.position().set((24., 24.));
    let label = panel.add_child(BitmapText::new("", TextStyle { font_family: "Noto Sans".into(), font_size: 28., ..Default::default() }));
    label.anchor().set((0., 0.5));
    label.position().set((22., 36.));

    let (mut frames, mut clock) = (0, 0f32);
    app.ticker().add(move |ticker| {
        let dt = ticker.delta_time();
        clock += dt;
        let at = sky.tile_position().get();
        sky.tile_position().set((at.x - 0.5 * dt, at.y + 0.25 * dt));
        for (i, star) in stars.iter().enumerate() {
            star.set_alpha(0.55 + 0.45 * (clock * 0.05 + i as f32).sin());
        }
        for m in &mut motes {
            let p = &m.particle;
            m.vy += 0.3 * dt;
            p.set_x(p.x() + m.vx * dt);
            p.set_y(p.y() + m.vy * dt);
            if p.x() < 24. || p.x() > 1256. {
                m.vx = if p.x() < 24. { m.vx.abs() } else { -m.vx.abs() };
            }
            if p.y() > 700. {
                p.set_y(700.);
                m.vy = -(6. + rnd() * 9.);
            }
        }
        for (s, speed) in &mut hoppers {
            let size = s.scale().y();
            s.set_x(s.x() + *speed * size * dt);
            if s.x() < -40. || s.x() > 1320. {
                *speed = if s.x() < 0. { speed.abs() } else { -speed.abs() };
            }
            s.scale().set_x(if *speed < 0. { -size } else { size });
        }
        for (i, coin) in coins.iter().enumerate() {
            coin.set_y(420. + 14. * (clock * 0.06 + i as f32 * 0.8).sin());
            coin.scale().set_x((clock * 0.07 + i as f32 * 0.8).cos());
        }
        medal.set_rotation(medal.rotation() + 0.01 * dt);
        if frames % 30 == 0 {
            label.set_text(&format!("{} motes at {:.0} fps", motes.len(), ticker.fps()));
        }
        frames += 1;
        if frames == 12 {
            zeus::log("PixiJS sprites for Rust running");
        }
    });
    Ok(())
}
zeus::game!(game, zeus::pixi::play);
