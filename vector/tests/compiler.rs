use zeus_vector::*;
const ICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
<defs><linearGradient id="sky"><stop stop-color="red"/><stop offset="1" stop-color="blue"/></linearGradient>
<clipPath id="window"><circle cx="50" cy="50" r="25"/></clipPath>
<path id="ray" d="M0 0Q10 0 30 20C40 60 40 70 50 90" fill="none" stroke="white" stroke-width="3"/></defs>
<g id="arm" transform="translate(3,4)" clip-path="url(#window)">
<rect x="2" y="3" width="90" height="95" fill="url(#sky)"/><use href="#ray"/></g></svg>"##;

#[test]
fn packed_and_live_have_the_same_mesh() {
    let m = compile(ICON.as_bytes()).unwrap();
    assert!(m.find("arm").is_some());
    assert_eq!(m.stops.len(), 2);
    assert_eq!(m.spans.first().unwrap().op, Op::Push);
    assert_eq!(m.spans.last().unwrap().op, Op::Pop);
    let mut bytes = m.to_file().unwrap();
    let mut other = Mesh::from_file(&bytes).unwrap();
    assert_eq!(m.indices, other.indices);
    assert_eq!(bytemuck::cast_slice::<_, u8>(&m.vertices), bytemuck::cast_slice::<_, u8>(&other.vertices));
    other.indices[0] = u32::MAX;
    assert!(other.check().is_err());
    assert!(Mesh::from_file(&other.to_file().unwrap()).is_err());
    bytes.pop();
    assert!(Mesh::from_file(&bytes).is_err());
    bytes[3] = 2;
    assert!(Mesh::from_file(&bytes).is_err());
}

#[test]
fn refuse_external_and_unbounded_input() {
    for body in [
        r#"<image href="local.png"/>"#,
        "<script/>",
        r##"<g id="loop"><use href="#loop"/></g>"##,
        r#"<svg onload="run()"/>"#,
        r#"<use href="http://example.org/foreign"/>"#,
        "<mask/>",
        "<filter/>",
        "<path>",
    ] {
        let text = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="30" height="30">{body}</svg>"#);
        assert!(compile(text.as_bytes()).is_err(), "{body}");
    }
    let deep = format!("<svg>{}{}</svg>", "<g>".repeat(80), "</g>".repeat(80));
    assert!(compile(deep.as_bytes()).is_err());
    assert!(compile(&[0xff]).is_err());
    assert!(compile(&vec![0u8; SOURCE_MAX + 1]).is_err());
}

#[test]
fn invalid_packed_spans_and_references_are_rejected() {
    let mut mesh = compile(ICON.as_bytes()).unwrap();
    mesh.spans[0].op = Op::End;
    assert!(mesh.check().is_err());
    mesh.spans[0].op = Op::Push;
    mesh.parts[0].parent = 1;
    assert!(mesh.check().is_err());
    let mut source = String::from(r##"<svg xmlns="http://www.w3.org/2000/svg"><g id="p0"/>"##);
    for n in 1..20 {
        let child = n - 1;
        source.push_str(&format!(r##"<g id="p{n}"><use href="#p{child}"/><use href="#p{child}"/></g>"##));
    }
    source.push_str("</svg>");
    assert!(compile(source.as_bytes()).is_err());
}

#[test]
fn batch_paths_fail_closed() {
    let mut m = Mesh::default();
    for words in [&[1, 0, 0][..], &[0, 0, 0, 3, 0, 0], &[0, f32::NAN.to_bits(), 0], &[5]] {
        assert!(m.path(words, 0, 0., false).is_err());
    }
    m.line([2., 3.], [4., 5.], 2., 0xffffffff).unwrap();
    assert_eq!(m.indices.len(), 6);
}
