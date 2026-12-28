//! The vector device through a cartridge's calls: a drawing against
//! resvg's picture of the same SVG, and what a drawing holds given back.
use super::*;

const SVG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="1280" height="720">
<defs><clipPath id="disk"><circle cx="640" cy="360" r="300"/></clipPath>
<linearGradient id="g"><stop stop-color="#ff0000"/><stop offset="1" stop-color="#0000ff"/></linearGradient>
<radialGradient id="light" fx=".35" fy=".7"><stop stop-color="#fffcab"/><stop offset="1" stop-color="#180214"/></radialGradient>
<path id="orb" d="M0 0a144 123 0 1 0 288 0a144 123 0 1 0 -288 0" fill="url(#light)"/></defs>
<g id="art" clip-path="url(#disk)"><rect width="1280" height="720" fill="url(#g)"/>
<g opacity=".45"><rect x="100" y="150" width="640" height="400" fill="#ff0000"/>
<rect x="340" y="210" width="740" height="540" fill="#00ff00"/></g></g>
<use href="#orb" transform="translate(73 220) rotate(18)"/>
<path fill="none" stroke="#FFFFFF" stroke-width="10" d="M100 400 Q640 40 1180 400"/></svg>"##;

fn parse(e: &mut Engine, ram: &Ram, old: u64, svg: &str) -> u64 {
    e.call(ram, spec::VECTOR_PARSE, &[old, ram.bytes(svg.as_bytes()), svg.len() as u64, 0, 0])
}

fn words(list: &[u32]) -> Vec<u8> {
    list.iter().flat_map(|w| w.to_le_bytes()).collect()
}

/// A batch drawn on the surface and presented: the picture.
fn picture(e: &mut Engine, ram: &Ram, device: u64, surface: u64, list: &[u32]) -> (u32, u32, Vec<u8>) {
    pictures(e, ram, device, surface, &[list])
}

/// Batches drawn one after another on the surface, in one encoder.
fn pictures(e: &mut Engine, ram: &Ram, device: u64, surface: u64, lists: &[&[u32]]) -> (u32, u32, Vec<u8>) {
    let list = lists[0];
    let current = ram.put(abi::SurfaceTexture::default());
    e.call(ram, call::SURFACE_GET_CURRENT_TEXTURE, &[surface, current]);
    let texture = u64::from(ram.get::<abi::SurfaceTexture>(current).texture);
    let encoder = e.call(ram, call::DEVICE_CREATE_COMMAND_ENCODER, &[device, 0]);
    let bytes = words(list);
    let at = ram.bytes(&bytes);
    // A list cut short is refused whole, and the encoder is still good.
    assert_eq!(e.call(ram, spec::VECTOR_ENCODE, &[encoder, texture, at, bytes.len() as u64 - 4]), 0);
    assert_eq!(e.refusals().len(), 1);
    assert_eq!(events(e, ram).len(), 1);
    assert_eq!(e.call(ram, spec::VECTOR_ENCODE, &[encoder, texture, at, bytes.len() as u64]), 1, "{:?}", e.refusals());
    for list in &lists[1..] {
        let bytes = words(list);
        assert_eq!(e.call(ram, spec::VECTOR_ENCODE, &[encoder, texture, ram.bytes(&bytes), bytes.len() as u64]), 1, "{:?}", e.refusals());
    }
    let commands = e.call(ram, call::COMMAND_ENCODER_FINISH, &[encoder, 0]);
    let queue = e.call(ram, call::DEVICE_GET_QUEUE, &[device]);
    e.call(ram, call::QUEUE_SUBMIT, &[queue, 1, ram.put(commands as u32)]);
    assert_eq!(e.call(ram, call::SURFACE_PRESENT, &[surface]), STATUS_SUCCESS);
    let taken = e.take_frame().unwrap();
    assert_eq!((e.refusals(), events(e, ram)), (vec![], vec![]));
    taken
}

#[test]
fn a_drawing_matches_resvg_and_glows() {
    let ram = Ram::new();
    let Some((mut e, instance, device)) = engine(&ram) else { return };
    let (w, h) = (320, 180);
    let surface = e.call(&ram, call::INSTANCE_CREATE_SURFACE, &[instance, 0]);
    let config = ram.put(abi::SurfaceConfiguration { device: device as u32, format: abi::enums::texture_format::RGBA8_UNORM, width: w, height: h, ..Default::default() });
    e.call(&ram, call::SURFACE_CONFIGURE, &[surface, config]);
    assert_eq!(e.call(&ram, spec::VECTOR_PREPARE, &[u64::from(abi::enums::texture_format::RGBA8_UNORM)]), 1);

    let scene = parse(&mut e, &ram, 0, SVG);
    assert_ne!(scene, 0, "{:?}", e.refusals());
    let art = e.call(&ram, spec::VECTOR_PART, &[scene, ram.bytes(b"art"), 3]);
    assert_ne!(art, 0);
    assert_eq!(e.call(&ram, spec::VECTOR_PART, &[scene, ram.bytes(b"none"), 4]), 0);

    let one = 1f32.to_bits();
    // Style: clear, flags, seed, width, intensity, persistence, bloom,
    // jitter, falloff, reserved. Then the drawing where it is, untinted.
    let mut list = vec![0x123456ff, 0, 0, one, one, 0, 0, 0, 0, 0, spec::VECTOR_DRAW, scene as u32, one, 0, 0, one, 0, 0, u32::MAX];
    let (pw, ph, pixels) = picture(&mut e, &ram, device, surface, &list);
    assert_eq!((pw, ph), (w, h));
    assert_eq!(pixels[..3], [0x12, 0x34, 0x56]);

    let tree = resvg::usvg::Tree::from_str(SVG, &Default::default()).unwrap();
    let mut expected = resvg::tiny_skia::Pixmap::new(w, h).unwrap();
    expected.fill(resvg::tiny_skia::Color::from_rgba8(0x12, 0x34, 0x56, 255));
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(0.25, 0.25), &mut expected.as_mut());
    let delta: u64 = pixels
        .chunks_exact(4)
        .zip(expected.data().chunks_exact(4))
        .map(|(a, b)| (0..3).map(|i| a[i].abs_diff(b[i]) as u64).sum::<u64>())
        .sum();
    assert!(delta < 3 * w as u64 * h as u64, "RGB error sum {delta}");

    // The same drawing with persistence and bloom, twice: the beam image
    // of the first is under the second.
    list[0] = 0x000000ff;
    list[5] = 0.7f32.to_bits();
    list[6] = 0.5f32.to_bits();
    for _ in 0..2 {
        let (_, _, glow) = picture(&mut e, &ram, device, surface, &list);
        assert_eq!(glow[..3], [0, 0, 0]);
        let middle = ((h / 2 * w + w / 2) * 4) as usize;
        assert_ne!(glow[middle..middle + 3], [0, 0, 0]);
    }
}

#[test]
fn a_drawing_is_replaced_whole_and_gives_back_what_it_held() {
    let ram = Ram::new();
    let Some((mut e, _, _)) = engine(&ram) else { return };
    let before = e.vram_held();
    let scene = parse(&mut e, &ram, 0, SVG);
    assert_ne!(scene, 0);
    let live = e.vram_held();
    assert!(live > before);

    // SVG that is not one leaves the drawing as it was, and says why.
    let message = ram.bytes(&[0xff; 64]);
    assert_eq!(e.call(&ram, spec::VECTOR_PARSE, &[scene, ram.bytes(b"<bad>"), 5, message, 64]), 0);
    let said = ram.read(message, 64).unwrap();
    assert!(said[0] != 0 && said[63] == 0);
    assert!(e.refusals().is_empty());
    let kept = e.vector_scene(scene).unwrap();

    // With no room for a second copy the old one stays too.
    e.set_vram_budget(live);
    assert_eq!(parse(&mut e, &ram, scene, SVG), 0);
    assert_eq!(e.refusals().len(), 1);
    assert!(Arc::ptr_eq(&kept, &e.vector_scene(scene).unwrap()));
    e.set_vram_budget(u64::MAX);
    for _ in 0..8 {
        assert_eq!(parse(&mut e, &ram, scene, SVG), scene);
    }
    assert_eq!(e.vram_held(), live);

    // A compiled drawing is read with the same checks, and is not replaced.
    let file = zeus_vector::compile(SVG.as_bytes()).unwrap().to_file().unwrap();
    let packed = e.call(&ram, spec::VECTOR_MESH, &[ram.bytes(&file), file.len() as u64]);
    assert_ne!(packed, 0);
    assert_eq!(parse(&mut e, &ram, packed, SVG), 0);
    assert_eq!(e.call(&ram, spec::VECTOR_MESH, &[ram.bytes(&file[..file.len() - 1]), file.len() as u64 - 1]), 0);
    assert_eq!(e.refusals().len(), 2);

    assert_eq!(e.call(&ram, spec::VECTOR_RELEASE, &[packed]), 1);
    assert_eq!(e.call(&ram, spec::VECTOR_RELEASE, &[scene]), 1);
    assert!(e.vector_scene(scene).is_err());
    assert_eq!(e.vram_held(), before);
}

/// A 2D texture of the cartridge's with these RGBA pixels.
fn image(e: &mut Engine, ram: &Ram, device: u64, format: u32, usage: u64, width: u32, pixels: &[u8]) -> u64 {
    let size = abi::Extent3D { width, height: pixels.len() as u32 / 4 / width, depth_or_array_layers: 1 };
    let desc = ram.put(abi::TextureDescriptor {
        usage,
        dimension: abi::enums::texture_dimension::_2D,
        size,
        format,
        mip_level_count: 1,
        sample_count: 1,
        ..Default::default()
    });
    let texture = e.call(ram, call::DEVICE_CREATE_TEXTURE, &[device, desc]);
    assert_ne!(texture, 0, "{:?}", e.refusals());
    if usage & flags::texture_usage::COPY_DST != 0 {
        let queue = e.call(ram, call::DEVICE_GET_QUEUE, &[device]);
        let to = ram.put(abi::TexelCopyTextureInfo { texture: texture as u32, ..abi::TexelCopyTextureInfo::INIT });
        let layout = ram.put(abi::TexelCopyBufferLayout { offset: 0, bytes_per_row: width * 4, rows_per_image: size.height });
        e.call(ram, call::QUEUE_WRITE_TEXTURE, &[queue, to, ram.bytes(pixels), pixels.len() as u64, layout, ram.put(size)]);
    }
    texture
}

/// A sprite over a rectangle of the canvas, showing a rectangle of its texture.
fn sprite(at: [f32; 4], uv: [f32; 4], tint: u32) -> Vec<u32> {
    let [x, y, w, h] = at;
    [w, 0., 0., h, x, y].iter().chain(&uv).map(|v| v.to_bits()).chain([tint]).collect()
}

fn sprites(texture: u64, flags: u32, list: &[Vec<u32>]) -> Vec<u32> {
    [spec::VECTOR_SPRITES, texture as u32, flags, list.len() as u32].into_iter().chain(list.iter().flatten().copied()).collect()
}

#[test]
fn sprites_are_drawn_among_drawings_in_the_order_given() {
    use abi::enums::texture_format as format;
    use flags::texture_usage as usage;
    let ram = Ram::new();
    let Some((mut e, instance, device)) = engine(&ram) else { return };
    let (w, h) = (320, 180);
    let surface = e.call(&ram, call::INSTANCE_CREATE_SURFACE, &[instance, 0]);
    let config = ram.put(abi::SurfaceConfiguration { device: device as u32, format: format::RGBA8_UNORM, width: w, height: h, ..Default::default() });
    e.call(&ram, call::SURFACE_CONFIGURE, &[surface, config]);
    assert_eq!(e.call(&ram, spec::VECTOR_PREPARE, &[u64::from(format::RGBA8_UNORM), 0x108]), 1);

    // Red, green, blue and a half-clear white.
    let texels = [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 128];
    let quad = image(&mut e, &ram, device, format::RGBA8_UNORM, usage::TEXTURE_BINDING | usage::COPY_DST, 2, &texels);
    let grey = image(&mut e, &ram, device, format::RGBA8_UNORM_SRGB, usage::TEXTURE_BINDING | usage::COPY_DST, 1, &[128, 128, 128, 255]);
    let (red, green, blue, white) = ([0., 0., 0.5, 0.5], [0.5, 0., 0.5, 0.5], [0., 0.5, 0.5, 0.5], [0.5, 0.5, 0.5, 0.5]);
    let one = 1f32.to_bits();
    let line = |rgba: u32, width: f32, xy: [f32; 4]| [spec::VECTOR_LINE, rgba, width.to_bits()].into_iter().chain(xy.map(f32::to_bits)).collect::<Vec<_>>();
    let nearest = 1;
    let list = |style: u32| {
        let mut list = vec![0x000000ff, style, 0, one, one, 0, 0, 0, 0, 0];
        // The whole texture over the top left quarter, and its green alone, tinted, beside it.
        list.extend(sprites(quad, nearest, &[sprite([0., 0., 640., 360.], [0., 0., 1., 1.], u32::MAX)]));
        list.extend(sprites(quad, nearest, &[sprite([640., 0., 640., 360.], green, 0xff8080ff)]));
        // Add, multiply and screen over those quarters.
        list.extend(sprites(quad, nearest | 0x10, &[sprite([400., 40., 160., 100.], red, u32::MAX)]));
        list.extend(sprites(quad, nearest | 0x20, &[sprite([40., 220., 160., 100.], red, u32::MAX)]));
        list.extend(sprites(quad, nearest | 0x30, &[sprite([40., 40., 160., 100.], green, u32::MAX)]));
        // A line under a sprite under a line.
        list.extend(line(0xffff00ff, 100., [0., 540., 1280., 540.]));
        list.extend(sprites(quad, nearest, &[sprite([400., 400., 480., 280.], blue, u32::MAX)]));
        list.extend(line(0x00ffffff, 40., [640., 400., 640., 680.]));
        // The same texel as it is and as premultiplied, and an sRGB texture.
        list.extend(sprites(quad, nearest | 4, &[sprite([900., 400., 300., 100.], white, u32::MAX)]));
        list.extend(sprites(grey, 0, &[sprite([900., 560., 300., 100.], [0., 0., 1., 1.], u32::MAX)]));
        list
    };
    let near = |pixels: &[u8], x: u32, y: u32, rgb: [u8; 3]| {
        let at = ((y / 4 * w + x / 4) * 4) as usize;
        assert!((0..3).all(|i| pixels[at + i].abs_diff(rgb[i]) <= 2), "({x}, {y}) is {:?}, not {rgb:?}", &pixels[at..at + 3]);
    };
    // Without antialiasing, with it, and with it through the phosphor's picture.
    for (style, persistence) in [(8, 0.), (0, 0.), (0, 0.5)] {
        let mut list = list(style);
        list[5] = f32::to_bits(persistence);
        let (_, _, p) = picture(&mut e, &ram, device, surface, &list);
        near(&p, 280, 20, [255, 0, 0]);
        near(&p, 340, 160, [0, 255, 0]);
        near(&p, 280, 200, [0, 0, 255]);
        near(&p, 480, 270, [128, 128, 128]);
        near(&p, 960, 180, [0, 128, 0]);
        near(&p, 480, 90, [255, 255, 0]);
        near(&p, 120, 270, [0, 0, 0]);
        near(&p, 120, 90, [255, 255, 0]);
        near(&p, 100, 540, [255, 255, 0]);
        near(&p, 500, 540, [0, 0, 255]);
        near(&p, 640, 540, [0, 255, 255]);
        near(&p, 1000, 450, [255, 255, 255]);
        near(&p, 1000, 610, [128, 128, 128]);
        near(&p, 1240, 700, [0, 0, 0]);
    }

    // A second batch keeps the first one's picture where it asks to.
    for style in [8 | 2, 2] {
        let over = [vec![0, style, 0, one, one, 0, 0, 0, 0, 0], sprites(quad, nearest, &[sprite([0., 0., 320., 180.], blue, u32::MAX)])].concat();
        let (_, _, p) = pictures(&mut e, &ram, device, surface, &[&list(8), &over]);
        near(&p, 100, 100, [0, 0, 255]);
        near(&p, 340, 160, [0, 255, 0]);
        near(&p, 500, 540, [0, 0, 255]);
    }

    // What sprites cannot read is refused, and the encoder is still good.
    let current = ram.put(abi::SurfaceTexture::default());
    e.call(&ram, call::SURFACE_GET_CURRENT_TEXTURE, &[surface, current]);
    let target = u64::from(ram.get::<abi::SurfaceTexture>(current).texture);
    let encoder = e.call(&ram, call::DEVICE_CREATE_COMMAND_ENCODER, &[device, 0]);
    let unbound = image(&mut e, &ram, device, format::RGBA8_UNORM, usage::RENDER_ATTACHMENT, 2, &texels);
    let whole = sprite([0., 0., 640., 360.], [0., 0., 1., 1.], u32::MAX);
    let mut wrong = vec![sprites(target, 0, &[whole.clone()]), sprites(unbound, 0, &[whole.clone()]), sprites(quad, 8, &[whole.clone()]), sprites(quad, 0, &[whole.clone()])];
    wrong[3][4] = f32::NAN.to_bits();
    for list in &wrong {
        let bytes = words(&[vec![0, 8, 0, one, one, 0, 0, 0, 0, 0], list.clone()].concat());
        assert_eq!(e.call(&ram, spec::VECTOR_ENCODE, &[encoder, target, ram.bytes(&bytes), bytes.len() as u64]), 0);
        assert_eq!(e.refusals().len(), 1);
    }
    assert_eq!(events(&mut e, &ram).len(), 4);
    let bytes = words(&list(8));
    assert_eq!(e.call(&ram, spec::VECTOR_ENCODE, &[encoder, target, ram.bytes(&bytes), bytes.len() as u64]), 1);
}
