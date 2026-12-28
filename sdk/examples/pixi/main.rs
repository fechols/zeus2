//! PixiJS's API in Rust: catch ten drops. Move the scoop with the arrow
//! keys, A and D, a pointer or the left stick. The JavaScript this was
//! ported from, line by line, is in the SDK guide.
use std::{cell::{Cell, RefCell}, collections::HashSet, rc::Rc};
use zeus::pixi::*;
use zeus::sys::*;

struct Drop {
    sprite: Graphics,
    x: f32,
    y: f32,
    vx: f32,
    vy: f32,
}

async fn game() -> zeus::Result<()> {
    let app = Application::new();
    app.init(ApplicationOptions { background: 0x0b112c, antialias: true, ..Default::default() }).await?;
    let board = app.stage().add_child(Container::new());
    board.scale().set(zeus::picture_size().0 as f32 / 1280.);

    let (ink, mint, pink, gold) = (0x101937, 0x55f1ce, 0xff6681, 0xffc45c);
    let art = board.add_child(Graphics::new());
    art.round_rect(160., 18., 960., 684., 64.).fill(0x253365).round_rect(174., 31., 932., 658., 54.).fill(0x141e43);
    for x in [174., 1106.] {
        for y in (96..650).step_by(48) {
            art.round_rect(x - 5., y as f32, 10., 22., 5.).fill(0x637cea);
        }
    }
    let mut pegs = Vec::new();
    for row in 0..5 {
        let n = if row % 2 == 1 { 8 } else { 7 };
        for i in 0..n {
            let (x, y) = (640. + (i as f32 - (n - 1) as f32 / 2.) * 106., 140. + row as f32 * 97.);
            pegs.push(Point::new(x, y));
            art.circle(x, y + 6., 18.).fill(ink).circle(x, y, 16.).fill(0x394d95).circle(x, y, 11.).fill(0x95afff).circle(x - 3., y - 3., 5.).fill(0xd9e7ff);
        }
    }

    // A row of lights on each side records catches. One circuit is ten points.
    let mut lamps = Vec::new();
    for i in 0..10 {
        let pair = [82., 1198.].map(|x| {
            let y = 603. - 54. * i as f32;
            art.round_rect(x - 29., y - 18., 58., 36., 14.).fill(0x202c58);
            let lamp = board.add_child(Sprite::new(&Texture::white()));
            lamp.position().set((x - 18., y - 7.));
            lamp.set_width(36.);
            lamp.set_height(14.);
            lamp.set_tint(0x405486);
            lamp
        });
        lamps.push(pair);
    }
    let scoop = board.add_child(Graphics::new());
    scoop.round_rect(-88., -10., 176., 32., 16.).fill(0x218c9d).round_rect(-88., -16., 176., 28., 14.).fill(mint).round_rect(-53., -6., 106., 7., 4.).fill(0xd1fff2);
    scoop.position().set((640., 633.));
    let keys = Rc::new(RefCell::new(HashSet::new()));
    let pointer = Rc::new(Cell::new(-1f32));
    let (down, up, moved) = (keys.clone(), keys.clone(), pointer.clone());
    let pressed = pointer.clone();
    // A listener lasts as long as what `listen` returns: here, as long as the game.
    std::mem::forget([
        zeus::listen(EVENT_KEYDOWN, move |e| _ = down.borrow_mut().insert(zeus::keyboard(e).unwrap().code)),
        zeus::listen(EVENT_KEYUP, move |e| _ = up.borrow_mut().remove(&zeus::keyboard(e).unwrap().code)),
        zeus::listen(EVENT_POINTERDOWN, move |e| pressed.set(zeus::pointer(e).unwrap().clientX as f32)),
        zeus::listen(EVENT_POINTERMOVE, move |e| {
            let pointer = zeus::pointer(e).unwrap();
            if pointer.buttons != 0 {
                moved.set(pointer.clientX as f32)
            }
        }),
    ]);

    let mut drops = Vec::new();
    for i in 0..12 {
        let color = [pink, gold, mint][i % 3];
        let sprite = board.add_child(Graphics::new());
        sprite.circle(0., 4., 21.).fill(ink).circle(0., 0., 19.).fill(color).circle(-5., -6., 6.).fill(0xffffff).circle(0., 0., 15.).stroke(StrokeStyle { color: 0xffffff, width: 2., alpha: 0.35 });
        drops.push(Drop { sprite, x: 240. + i as f32 * 70., y: -(i as f32) * 56., vx: if i % 2 == 1 { -1. } else { 1. }, vy: 1. });
    }

    let (mut caught, mut frames, mut seed) = (0, 0, 1u32);
    let mut random = move |below: u32| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) % below
    };
    app.ticker().add(move |ticker| {
        let dt = ticker.delta_time();
        let pads = zeus::gamepads();
        let stick = if pads[0].connected { pads[0].axes[0] as f32 } else { 0. };
        let held = |a, b| keys.borrow().contains(&a) || keys.borrow().contains(&b);
        let direction = if held(ArrowLeft, KeyA) { -1. } else if held(ArrowRight, KeyD) { 1. } else { stick };
        if pointer.get() >= 0. {
            scoop.set_x(board.to_local((pointer.replace(-1.), 0.), None).x);
        }
        scoop.set_x((scoop.x() + direction * 15. * dt).clamp(276., 1004.));
        for d in &mut drops {
            // Fall, and bounce off the walls and the pegs.
            d.vy += 0.27 * dt;
            d.x += d.vx * dt;
            d.y += d.vy * dt;
            if d.x < 199. || d.x > 1081. {
                d.vx = if d.x < 199. { d.vx.abs() * 0.9 } else { -d.vx.abs() * 0.9 };
            }
            for peg in &pegs {
                let (mut nx, mut ny) = (d.x - peg.x, d.y - peg.y);
                let far = nx.hypot(ny);
                if far < 32. && far > 0. {
                    nx /= far;
                    ny /= far;
                    let into = d.vx * nx + d.vy * ny;
                    if into < 0. {
                        d.vx -= 1.78 * into * nx;
                        d.vy -= 1.78 * into * ny;
                    }
                    d.x = peg.x + nx * 32.;
                    d.y = peg.y + ny * 32.;
                }
            }
            d.sprite.position().set((d.x, d.y));
            d.sprite.set_rotation(d.sprite.rotation() + d.vx * 0.02 * dt);
            let hit = d.vy > 0. && (d.y - 620.).abs() < 14. && (d.x - scoop.x()).abs() < 88.;
            if hit {
                if caught == lamps.len() {
                    lamps.iter().flatten().for_each(|lamp| lamp.set_tint(0x405486));
                    caught = 0;
                }
                lamps[caught].iter().for_each(|lamp| lamp.set_tint(gold));
                caught += 1;
            }
            if hit || d.y > 780. {
                (d.x, d.y) = (240. + random(800) as f32, -60.);
                (d.vx, d.vy) = (random(400) as f32 / 100. - 2., 1.);
            }
        }
        frames += 1;
        if frames == 12 {
            zeus::log("PixiJS for Rust running");
        }
    });
    app.ticker().set_max_fps(60.);
    Ok(())
}
zeus::game!(game, zeus::pixi::play);
