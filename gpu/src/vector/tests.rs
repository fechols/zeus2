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
    assert_eq!(e.call(ram, spec::VECTOR_ENCODE, &[encoder, texture, at, bytes.len() as u64]), 1);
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
