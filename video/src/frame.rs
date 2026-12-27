//! Frames retain their native pictures until the last handle is closed.
//! Strip rav1d row padding for both copyTo and direct texture writes.
use crate::{Charge, Error::*, R, av1::Config};
use rav1d_safe::{Frame, PixelLayout::*, Planes};
use std::sync::Arc;

pub(crate) struct Picture {
    pub raw: Frame,
    pub cfg: Config,
    pub pool: Arc<Charge>,
}

impl Picture {
    fn color(&self) -> [u8; 4] {
        let c = self.raw.raw_color_info();
        let field = |v, fallback| if v == 2 && fallback != 0 { fallback } else { v };
        [
            field(c.primaries, self.cfg.primaries),
            field(c.transfer_characteristics, self.cfg.transfer),
            if c.matrix_coefficients == 2 {
                self.cfg.matrix.unwrap_or(2)
            } else {
                c.matrix_coefficients
            },
            self.cfg.full.unwrap_or(c.full_range) as u8,
        ]
    }

    pub fn info(&self) -> Vec<u8> {
        let f = &self.raw;
        let (dw, dh) = f.render_size();
        let (dw, dh) = if self.cfg.rotation.is_multiple_of(180) {
            (dw, dh)
        } else {
            (dh, dw)
        };
        let format = match f.pixel_layout() {
            I400 => 1,
            I420 => 2,
            I422 => 3,
            I444 => 4,
        };
        let [p, t, m, r] = self.color();
        let mut bytes = f.timestamp().to_le_bytes().to_vec();
        bytes.extend(f.duration().to_le_bytes());
        bytes.extend(
            [
                f.width(),
                f.height(),
                dw,
                dh,
                format,
                self.cfg.rotation,
                self.cfg.flip as u32,
                p.into(),
                t.into(),
                m.into(),
                r.into(),
                f.raw_color_info().chroma_sample_position.into(),
            ]
            .into_iter()
            .flat_map(u32::to_le_bytes),
        );
        bytes
    }

    // 0 = all native planes, 1..3 = a single native plane, 4 = RGBA.
    pub fn pixels(&self, which: u32) -> R<Pixels> {
        let Planes::Depth8(planes) = self.raw.planes() else {
            return Err(Unsupported);
        };
        let (y, u, v) = (planes.y(), planes.u(), planes.v());
        let (mut w, mut h) = (y.width(), y.height());
        let mut size = w * h;
        if which == 4 {
            size *= 4;
        } else if which == 0 {
            size += u.as_ref().map_or(0, |p| p.width() * p.height() * 2);
        } else if which == 2 || which == 3 {
            let p = u.as_ref().ok_or(Invalid)?;
            (w, h) = (p.width(), p.height());
            size = w * h;
        } else if which != 1 {
            return Err(Invalid);
        }
        let charge = Charge::take(&self.pool.budget, size)?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(size).map_err(|_| Quota)?;
        if which == 4 {
            let [_, _, matrix, full] = self.color();
            let (sx, sy) = match self.raw.pixel_layout() {
                I420 => (1, 1),
                I422 => (1, 0),
                _ => (0, 0),
            };
            for j in 0..h {
                let luma = y.row(j);
                let u = u.as_ref().map(|p| p.row(j >> sy));
                let v = v.as_ref().map(|p| p.row(j >> sy));
                for (i, &l) in luma.iter().enumerate() {
                    let a = u.map_or(128, |p| p[i >> sx]);
                    let b = v.map_or(128, |p| p[i >> sx]);
                    bytes.extend_from_slice(&rgba(l, a, b, matrix, full != 0));
                }
            }
        } else {
            for (i, plane) in [Some(y), u, v].into_iter().enumerate() {
                if let Some(p) = plane
                    && (which == 0 || which == i as u32 + 1)
                {
                    for j in 0..p.height() {
                        bytes.extend_from_slice(p.row(j))
                    }
                }
            }
        }
        if bytes.len() != size {
            return Err(Data);
        }
        Ok(Pixels {
            width: w as u32,
            height: h as u32,
            bytes,
            _charge: charge,
        })
    }
}

pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub bytes: Vec<u8>,
    _charge: Charge,
}

// Y'CbCr to R'G'B', fixed point with 14 fraction bits. Matrix 0 stores GBR.
// Unspecified matrix defaults to BT.709, as in a short AV1 codec string.
fn rgba(y: u8, u: u8, v: u8, matrix: u8, full: bool) -> [u8; 4] {
    if matrix == 0 {
        return [v, y, u, 255];
    }
    let (y, u, v) = (i32::from(y), i32::from(u) - 128, i32::from(v) - 128);
    let y = if full { y * 16384 } else { (y - 16) * 19077 };
    let (rv, gu, gv, bu) = match (matrix, full) {
        (5 | 6, true) => (22970, 5638, 11700, 29032),
        (5 | 6, false) => (26149, 6419, 13320, 33050),
        (9 | 10, true) => (24160, 2696, 9361, 30825),
        (9 | 10, false) => (27503, 3069, 10657, 35091),
        (_, true) => (25802, 3069, 7670, 30402),
        (_, false) => (29372, 3494, 8731, 34610),
    };
    let channel = |x: i32| ((y + x + 8192) >> 14).clamp(0, 255) as u8;
    if matrix == 8 {
        // YCgCo
        // Limited chroma spans 224 codes, luma 219.
        let c = if full { 16384 } else { 18651 };
        return [
            channel(c * (v - u)),
            channel(c * u),
            channel(-c * (u + v)),
            255,
        ];
    }
    [
        channel(rv * v),
        channel(-gu * u - gv * v),
        channel(bu * u),
        255,
    ]
}

#[test]
fn color_vectors() {
    assert_eq!(rgba(16, 128, 128, 1, false), [0, 0, 0, 255]);
    assert_eq!(rgba(235, 128, 128, 1, false), [255; 4]);
    assert_eq!(rgba(81, 90, 240, 6, false), [254, 0, 0, 255]);
    assert_eq!(rgba(128, 128, 128, 1, true), [128, 128, 128, 255]);
    assert_eq!(rgba(32, 80, 160, 0, true), [160, 32, 80, 255]);
    assert_eq!(rgba(126, 128, 240, 8, false), [255, 128, 1, 255]);
}
