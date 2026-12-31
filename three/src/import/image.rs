use super::*;
use zune_jpeg::{
    JpegDecoder,
    zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
};

pub(super) fn sampling(t: &GltfTexture) -> Result<Sampling> {
    use texture_constants::*;
    let wrap = |v| match v {
        REPEAT_WRAPPING => Ok(Wrap::Repeat),
        CLAMP_TO_EDGE_WRAPPING => Ok(Wrap::Clamp),
        MIRRORED_REPEAT_WRAPPING => Ok(Wrap::Mirror),
        _ => Err("invalid texture wrapping"),
    };
    Ok(Sampling {
        wrap: [wrap(t.wrap_s)?, wrap(t.wrap_t)?],
        linear_mag: t.mag_filter == LINEAR_FILTER,
        linear_min: matches!(
            t.min_filter,
            LINEAR_FILTER | LINEAR_MIPMAP_NEAREST_FILTER | LINEAR_MIPMAP_LINEAR_FILTER
        ),
        linear_mip: match t.min_filter {
            NEAREST_FILTER | LINEAR_FILTER => None,
            NEAREST_MIPMAP_NEAREST_FILTER | LINEAR_MIPMAP_NEAREST_FILTER => Some(false),
            NEAREST_MIPMAP_LINEAR_FILTER | LINEAR_MIPMAP_LINEAR_FILTER => Some(true),
            _ => return Err("invalid texture filter".into()),
        },
    })
}

// Limit decoded dimensions before allocating, independent of compressed size.
pub(super) fn decode(bytes: &[u8], source: &mut impl Source) -> Result<(u32, u32, Vec<u8>)> {
    let reserve = |w: u32, h: u32, source: &mut dyn Source| {
        check(
            (1..=7680).contains(&w) && (1..=7680).contains(&h),
            "invalid model texture dimensions",
        )?;
        source.reserve(w as usize * h as usize * 12)
    };
    let (w, h, mut rgba) = if bytes.starts_with(&[255, 216, 255]) {
        let options = DecoderOptions::default()
            .set_max_width(7680)
            .set_max_height(7680)
            .jpeg_set_out_colorspace(ColorSpace::RGBA);
        let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), options);
        decoder.decode_headers().map_err(|e| e.to_string())?;
        let info = decoder.info().ok_or("missing JPEG header")?;
        let (w, h) = (u32::from(info.width), u32::from(info.height));
        reserve(w, h, source)?;
        (w, h, decoder.decode().map_err(|e| e.to_string())?)
    } else {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        decoder.set_ignore_text_chunk(true);
        decoder.set_ignore_iccp_chunk(true);
        let info = decoder.read_header_info().map_err(|e| e.to_string())?;
        let (w, h) = (info.width, info.height);
        reserve(w, h, source)?;
        let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
        let mut data = vec![0; reader.output_buffer_size().ok_or("invalid PNG size")?];
        let frame = reader.next_frame(&mut data).map_err(|e| e.to_string())?;
        check((w, h) == (frame.width, frame.height), "expected a single PNG image")?;
        (w, h, data)
    };
    let pixels = w as usize * h as usize;
    let components = rgba.len() / pixels;
    check(
        (1..=4).contains(&components) && rgba.len() == pixels * components,
        "bad pixel layout",
    )?;
    if components < 4 {
        rgba.resize(pixels * 4, 255);
        for i in (0..pixels).rev() {
            let p = &rgba[i * components..];
            let c = match components {
                1 => [p[0], p[0], p[0], 255],
                2 => [p[0], p[0], p[0], p[1]],
                _ => [p[0], p[1], p[2], 255],
            };
            rgba[4 * i..4 * i + 4].copy_from_slice(&c);
        }
    }
    Ok((w, h, rgba))
}

// A linear-light average with a 16-bit intermediate. Avoid a power function
// per channel per texel on the asset worker, especially on the Pi.
struct Srgb {
    decode: [u32; 256],
    encode: Vec<u8>,
}
static SRGB: std::sync::LazyLock<Srgb> = std::sync::LazyLock::new(|| {
    let decode = std::array::from_fn(|i| {
        let x = i as f32 / 255.;
        let y = if x <= 0.04045 {
            x / 12.92
        } else {
            ((x + 0.055) / 1.055).powf(2.4)
        };
        (y * 65535.).round() as u32
    });
    let encode = (0..=65535)
        .map(|i| {
            let x = i as f32 / 65535.;
            let y = if x <= 0.0031308 {
                x * 12.92
            } else {
                1.055 * x.powf(1. / 2.4) - 0.055
            };
            (255. * y).round() as u8
        })
        .collect();
    Srgb { decode, encode }
});
impl Image {
    pub(super) fn make_mips(&mut self) {
        let (mut w, mut h, mut base) = (self.width as usize, self.height as usize, 0);
        let table = self.srgb.then(|| &*SRGB);
        self.pixels.reserve_exact(
            (1..=w.max(h).ilog2())
                .map(|l| (w >> l).max(1) * (h >> l).max(1) * 4)
                .sum(),
        );
        while w > 1 || h > 1 {
            let next = self.pixels.len();
            for y in 0..(h / 2).max(1) {
                for x in 0..(w / 2).max(1) {
                    let a = base + 4 * (2 * y * w + 2 * x);
                    let b = a + if w > 1 { 4 } else { 0 };
                    let dy = if h > 1 { w * 4 } else { 0 };
                    for c in 0..4 {
                        let channels = [a, b, a + dy, b + dy].map(|i| self.pixels[i + c] as usize);
                        let v = if let Some(t) = table.filter(|_| c < 3) {
                            let sum = channels.map(|i| t.decode[i]).into_iter().sum::<u32>();
                            t.encode[((sum + 2) / 4) as usize]
                        } else {
                            ((channels.into_iter().sum::<usize>() + 2) / 4) as u8
                        };
                        self.pixels.push(v);
                    }
                }
            }
            base = next;
            w = (w / 2).max(1);
            h = (h / 2).max(1);
        }
    }
}
