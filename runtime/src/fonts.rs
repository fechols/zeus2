//! Only the console fallback is exposed to cartridges. Host fonts stay private.
use std::{io::Read, sync::LazyLock};

/// Lossless outline data, expanded once on the first request in this process.
pub fn bytes() -> &'static [u8] {
    static FONT: LazyLock<Vec<u8>> = LazyLock::new(|| {
        let mut ttf = Vec::with_capacity(569_208);
        let data = include_bytes!("../../assets/NotoSans-Regular.ttf.zlib");
        flate2::read::ZlibDecoder::new(&data[..]).read_to_end(&mut ttf).expect("Noto Sans");
        ttf
    });
    &FONT
}

/// One FontData record in the layout of web.h.
pub fn records() -> [u8; 224] {
    let mut out = [0; 224];
    for (at, name) in [(0, "NotoSans-Regular"), (64, "Noto Sans Regular"), (128, "Noto Sans"), (192, "Regular")] {
        out[at..at + name.len()].copy_from_slice(name.as_bytes());
    }
    out
}

#[test]
fn font_access() {
    assert_eq!(&records()[..17], b"NotoSans-Regular\0");
    assert_eq!(bytes(), include_bytes!("../../assets/NotoSans-Regular.ttf"));
}
