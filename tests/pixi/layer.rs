//! What the PixiJS layer answers, checked against what PixiJS answers.
//! Packed with the Sprites example's files.
use std::{cell::{Cell, RefCell}, rc::Rc};
use zeus::pixi::*;

thread_local! { static FAILURES: Cell<u32> = const { Cell::new(0) }; }
fn check(ok: bool, what: &str) {
    if !ok {
        eprintln!("FAILED: {what}");
        FAILURES.set(FAILURES.get() + 1);
    }
}
fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}
fn at(p: Point, x: f32, y: f32) -> bool {
    near(p.x, x) && near(p.y, y)
}
fn is(r: Rectangle, x: f32, y: f32, w: f32, h: f32) -> bool {
    near(r.x, x) && near(r.y, y) && near(r.width, w) && near(r.height, h)
}

async fn game() -> zeus::Result<()> {
    let app = Application::new();
    app.init(ApplicationOptions { width: 640, height: 360, auto_start: false, ..Default::default() }).await?;
    check(is(app.screen(), 0., 0., 640., 360.), "the screen is the size asked for");

    // Transforms, as PixiJS composes them.
    let parent = Container::new();
    parent.position().set((100., 50.));
    parent.scale().set(2.);
    parent.set_angle(90.);
    let child = parent.add_child(Container::new());
    child.set_x(10.);
    check(at(child.to_global(0.), 100., 70.), "toGlobal");
    check(at(child.to_local((100., 70.), None), 0., 0.), "toLocal");
    check(at(child.get_global_position(), 100., 70.), "getGlobalPosition");
    check(near(parent.rotation(), 1.5708), "angle sets rotation");
    let pivoted = Container::new();
    pivoted.pivot().set((10., 20.));
    pivoted.position().set(5.);
    check(at(pivoted.to_global((10., 20.)), 5., 5.), "the pivot lands on the position");

    // A sprite's size is its texture's.
    let lamp = Sprite::new(&Texture::white());
    lamp.anchor().set(0.5);
    lamp.position().set(10.);
    lamp.set_width(36.);
    lamp.set_height(14.);
    check(near(lamp.scale().x(), 36.) && near(lamp.width(), 36.), "width scales a sprite");
    check(is(lamp.get_bounds(), -8., 3., 36., 14.), "getBounds of an anchored sprite");
    lamp.scale().set_x(-2.);
    lamp.set_width(10.);
    check(near(lamp.scale().x(), -10.), "width keeps the sign of the scale");
    let group = Container::new();
    group.add_child(&lamp);
    lamp.scale().set((4., 2.));
    lamp.position().set(0.);
    check(is(group.get_local_bounds(), -2., -1., 4., 2.) && near(group.width(), 4.), "a container is as large as its children");
    group.set_width(8.);
    check(near(group.scale().x(), 2.), "width scales a container");

    // Children.
    let list = Container::new();
    let (a, b) = (list.add_child(Container::new()), list.add_child(Container::new()));
    let c = list.add_child_at(Container::new(), 0);
    c.set_label("c");
    b.add_child(Container::new()).set_label("deep");
    check(list.get_child_index(&c) == Some(0) && list.get_child_index(&a) == Some(1) && list.children().len() == 3, "addChildAt");
    list.set_child_index(&c, 2);
    check(list.get_child_index(&c) == Some(2) && list.get_child_at(0) == Some(a.clone()), "setChildIndex");
    check(list.get_child_by_label("c", false) == Some(c) && list.get_child_by_label("deep", false).is_none() && list.get_child_by_label("deep", true).is_some(), "getChildByLabel");
    let other = Container::new();
    other.add_child(&a);
    check(a.parent() == Some(other.clone()) && list.children().len() == 2, "a child has one parent");
    other.remove_child(&a);
    check(a.parent().is_none() && other.children().is_empty(), "removeChild");
    b.remove_from_parent();
    check(list.children().len() == 1, "removeFromParent");

    // A ticker calls by priority, once where asked, and never what was removed.
    let ticker = Ticker::new();
    let order = Rc::new(RefCell::new(String::new()));
    let say = |letter: char| {
        let order = order.clone();
        move |_: &Ticker| order.borrow_mut().push(letter)
    };
    ticker.add(say('n'));
    ticker.add_with_priority(say('h'), UPDATE_PRIORITY_HIGH);
    ticker.add_once(say('o'));
    let removed = ticker.add(say('x'));
    ticker.remove(removed);
    ticker.update(1000.);
    ticker.update(1000. + 1000. / 60.);
    check(*order.borrow() == "hnohn", "ticker order");
    check(near(ticker.delta_time(), 1.) && near(ticker.delta_ms(), 16.667) && near(ticker.fps(), 60.), "deltaTime is in sixtieths of a second");
    ticker.set_speed(2.);
    ticker.update(1000. + 3000. / 60.);
    check(near(ticker.delta_time(), 4.) && near(ticker.elapsed_ms(), 33.333), "speed");
    ticker.update(9000.);
    check(near(ticker.elapsed_ms(), 100.), "minFPS caps a long frame");
    // At most 20 a second, on a beat of 50 ms, from a display that shows one every 20 ms.
    ticker.set_speed(1.);
    ticker.set_max_fps(20.);
    ticker.update(10000.);
    order.borrow_mut().clear();
    for i in 1..=6 {
        ticker.update(10000. + f64::from(i) * 20.);
    }
    check(*order.borrow() == "hnhn" && near(ticker.delta_ms(), 40.), "maxFPS skips frames");

    // The sheet: trimmed and rotated frames, anchors and animations.
    let sheet = Assets::load_spritesheet("sheet.json").await?;
    Assets::load_spritesheet("sheet.json").await?;
    let (coin, star, mote) = (sheet.texture("coin.png").unwrap(), sheet.texture("star.png").unwrap(), Texture::from("mote0.png"));
    check(near(coin.width(), 40.) && coin.trim().is_some_and(|t| is(t, 6., 6., 28., 28.)) && is(coin.frame(), 202., 2., 28., 28.), "a trimmed frame");
    check(star.rotated() && near(star.width(), 40.) && near(star.height(), 24.) && is(star.frame(), 52., 52., 24., 40.), "a rotated frame");
    check(Some(mote.clone()) == sheet.texture("mote0.png") && at(Sprite::new(&mote).anchor().get(), 0.5, 1.), "a frame's anchor");
    check(is(Sprite::from("coin.png").get_bounds(), 0., 0., 40., 40.), "a trimmed sprite keeps its size");
    Assets::add("tile", "tile.ktx2");
    let tile = Assets::load("tile").await?;
    check(near(tile.width(), 64.) && Assets::get("tile") == Some(tile) && Assets::load("tile").await? == Texture::from("tile"), "an alias, loaded once");
    Assets::unload("tile").await?;
    check(Assets::get("tile").is_none(), "unload");

    // An animation plays on the shared ticker and stops at its end.
    let hop = AnimatedSprite::new(&sheet.animation("hop"));
    let (changes, completed, loops) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let (changed, done, around) = (changes.clone(), completed.clone(), loops.clone());
    hop.set_loop(false);
    hop.set_animation_speed(0.5);
    hop.set_on_frame_change(move |_| changed.set(changed.get() + 1));
    hop.set_on_complete(move || done.set(done.get() + 1));
    hop.play();
    for i in 0..=12 {
        Ticker::shared().update(20000. + f64::from(i) * 1000. / 60.);
    }
    check(hop.total_frames() == 4 && hop.current_frame() == 3 && changes.get() == 3 && completed.get() == 1 && !hop.playing(), "an animation ends on its last frame");
    check(Some(hop.texture()) == sheet.texture("mote3.png"), "an animation shows its frame");
    // A long pause counts as a tenth of a second: six frames at this speed, once around and two on.
    hop.set_loop(true);
    hop.set_animation_speed(1.);
    hop.set_on_loop(move || around.set(around.get() + 1));
    hop.goto_and_play(0);
    Ticker::shared().update(30000.);
    check(hop.playing() && hop.current_frame() == 2 && loops.get() == 1, "an animation loops");
    hop.stop();

    // Text is laid out in the font's own metrics.
    Assets::load_bitmap_font("font.fnt").await?;
    let style = TextStyle { font_family: "Noto Sans".into(), ..Default::default() };
    let text = BitmapText::new("Zeus", style.clone());
    let (one, line) = (text.width(), text.height());
    check(one > 40. && one < 90. && line > 30. && line < 60., "text has the font's size");
    text.set_style(TextStyle { font_size: 64., ..style.clone() });
    check(near(text.width(), one * 2.), "fontSize scales text");
    text.set_text("Zeus Zeus Zeus");
    text.set_style(TextStyle { word_wrap: true, word_wrap_width: one * 1.5, ..style });
    check(near(text.height(), line * 3.) && text.width() <= one * 1.5, "text wraps at words");
    text.set_text("Zeus\nZeus");
    check(near(text.height(), line * 2.), "a line break");
    let missing = BitmapText::new("Zeus", TextStyle { font_family: "No such font".into(), ..Default::default() });
    check(missing.width() == 0., "text in a font that is not loaded is empty");

    // Shapes have bounds, and drawing into a texture sorts by zIndex.
    let shape = Graphics::new();
    shape.rect(10., 20., 30., 40.).fill(0xff0000);
    check(is(shape.get_local_bounds(), 10., 20., 30., 40.), "the bounds of a shape");
    let sorted = Container::new();
    sorted.set_sortable_children(true);
    let (front, back) = (sorted.add_child(Container::new()), sorted.add_child(Container::new()));
    front.set_z_index(5);
    let target = RenderTexture::create(64, 64)?;
    app.renderer().render_to(&sorted, &target, true);
    check(near(target.width(), 64.) && sorted.get_child_at(0) == Some(back) && sorted.get_child_at(1) == Some(front), "zIndex orders children when drawn");

    if FAILURES.get() > 0 {
        return Err(zeus::Error(zeus::sys::WEB_INVALID));
    }
    zeus::log("PixiJS checks passed in Rust");
    app.start();
    Ok(())
}
zeus::game!(game, zeus::pixi::play);
