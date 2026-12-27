//! Check a WebCodecs AV1 temporal unit before it reaches the decoder.
//! AV1 sections 5.2-5.5. In particular, never trust the declared bit depth,
//! dimensions or key flag, even after the first sequence header.
use crate::{Error::*, R};
mod tiles;

pub const PIXELS: u32 = 4096 * 2160;
pub fn dimensions(w: u32, h: u32) -> bool {
    w.min(h) > 0 && w.max(h) <= 4096 && w.min(h) <= 2160
}

pub fn sdr(transfer: u32) -> bool {
    !matches!(transfer, 16 | 18)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Config {
    pub profile: u32,
    pub rotation: u32,
    pub flip: bool,
    pub low_latency: bool,
    pub max_threads: u32,
    pub primaries: u8,
    pub transfer: u8,
    pub matrix: Option<u8>,
    pub full: Option<bool>,
}

fn decimal(s: &str, digits: usize) -> R<u32> {
    if s.len() != digits || !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(Invalid);
    }
    s.parse().map_err(|_| Invalid)
}

impl Config {
    pub fn parse(codec: &str, w: u32, h: u32, rotation: u32, flags: u32, color: u32) -> R<Self> {
        if (w, h) != (0, 0) && !dimensions(w, h) {
            return Err(Unsupported);
        }
        if !matches!(rotation, 0 | 90 | 180 | 270) || flags >> 2 > 4 {
            return Err(Invalid);
        }
        let mut parts = codec.trim_ascii().split('.');
        if parts.next() != Some("av01") {
            return Err(Unsupported);
        }
        let profile = decimal(parts.next().ok_or(Invalid)?, 1)?;
        let level = parts.next().ok_or(Invalid)?.as_bytes();
        let [a @ b'0'..=b'9', b @ b'0'..=b'9', tier @ (b'M' | b'H')] = *level else {
            return Err(Invalid);
        };
        let level = (a - b'0') * 10 + b - b'0';
        if profile > 2
            || (level > 23 && level != 31)
            || (tier == b'H' && level <= 7)
            || parts.next() != Some("08")
        {
            return Err(Unsupported);
        }
        // Optional fields in the AV1 codecs parameter are an all-or-none group.
        let mut cfg = Self {
            profile,
            rotation,
            flip: flags & 1 != 0,
            low_latency: flags & 2 != 0,
            max_threads: flags >> 2,
            ..Default::default()
        };
        if let Some(mono) = parts.next() {
            let mono = decimal(mono, 1)?;
            let chroma = decimal(parts.next().ok_or(Invalid)?, 3)?;
            if !matches!(
                (profile, mono, chroma),
                (0, 0, 110..=112) | (0 | 2, 1, 110) | (1, 0, 0) | (2, 0, 100)
            ) {
                return Err(Unsupported);
            }
            cfg.primaries = decimal(parts.next().ok_or(Invalid)?, 2)? as u8;
            cfg.transfer = decimal(parts.next().ok_or(Invalid)?, 2)? as u8;
            cfg.matrix = Some(decimal(parts.next().ok_or(Invalid)?, 2)? as u8);
            // The stream always codes its range, so the suffix is only checked.
            if !matches!(parts.next(), Some("0" | "1")) {
                return Err(Invalid);
            }
            if parts.next().is_some() {
                return Err(Invalid);
            }
        }
        let [p, t, m, r] = color.to_le_bytes();
        if !sdr(cfg.transfer.into()) || !sdr(t.into()) {
            return Err(Unsupported);
        }
        if p != 0 {
            cfg.primaries = p
        }
        if t != 0 {
            cfg.transfer = t
        }
        if m != 0 {
            cfg.matrix = Some(m - 1)
        }
        if r != 0 {
            cfg.full = Some(match r {
                1 => false,
                2 => true,
                _ => return Err(Invalid),
            })
        }
        Ok(cfg)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Sequence {
    pub width: u32,
    pub height: u32,
    pub profile: u32,
    pub level: u32,
    pub tier: u32,
    pub mono: bool,
    reduced: bool,
    coding: tiles::Coding,
}
struct Bits<'a>(&'a [u8], usize);
impl Bits<'_> {
    fn take(&mut self, n: u32) -> R<u32> {
        let mut v = 0;
        for _ in 0..n {
            let b = self.0.get(self.1 / 8).ok_or(Data)?;
            v = v * 2 + u32::from((b >> (7 - self.1 % 8)) & 1);
            self.1 += 1;
        }
        Ok(v)
    }
    fn flag(&mut self) -> R<bool> {
        Ok(self.take(1)? != 0)
    }
    fn skip(&mut self, n: u32) {
        self.1 += n as usize
    }
}

fn sequence(data: &[u8]) -> R<Sequence> {
    let mut b = Bits(data, 0);
    let profile = b.take(3)?;
    if profile > 2 {
        return Err(Unsupported);
    }
    let still = b.flag()?;
    let reduced = b.flag()?;
    let mut coding = tiles::Coding::default();
    let (mut level, mut tier) = (0, 0);
    if reduced {
        if !still {
            return Err(Data);
        }
        level = b.take(5)?;
    } else {
        let mut delay = 0;
        if b.flag()? {
            // timing_info_present_flag
            b.skip(64);
            let fixed = b.flag()?;
            if fixed {
                let mut zeros = 0;
                while !b.flag()? {
                    zeros += 1;
                    if zeros > 32 {
                        return Err(Data);
                    }
                }
                if zeros < 32 {
                    b.skip(zeros)
                }
            }
            if b.flag()? {
                delay = b.take(5)? + 1;
                b.skip(32);
                coding.removal = b.take(5)? + 1;
                let presentation = b.take(5)? + 1;
                if !fixed {
                    coding.presentation = presentation;
                }
            }
        }
        let display_delay = b.flag()?;
        for i in 0..=b.take(5)? {
            let idc = b.take(12)?;
            let l = b.take(5)?;
            let t = u32::from(l > 7 && b.flag()?);
            if i == 0 {
                (level, tier) = (l, t)
            }
            if delay != 0 && b.flag()? {
                coding.models[i as usize] = Some(idc);
                b.skip(2 * delay + 1)
            }
            if display_delay && b.flag()? {
                b.skip(4)
            }
        }
    }
    let (wb, hb) = (b.take(4)? + 1, b.take(4)? + 1);
    coding.width_bits = wb;
    coding.height_bits = hb;
    let (width, height) = (b.take(wb)? + 1, b.take(hb)? + 1);
    if !dimensions(width, height) {
        return Err(Unsupported);
    }
    if !reduced && b.flag()? {
        coding.delta_id = b.take(4)? + 2;
        coding.frame_id = coding.delta_id + b.take(3)? + 1;
    }
    coding.sb = if b.flag()? { 128 } else { 64 };
    b.skip(2); // intra flags
    if !reduced {
        b.skip(4);
        let order_hint = b.flag()?;
        if order_hint {
            b.skip(1);
            coding.ref_mvs = b.flag()?;
        }
        if !b.flag()? {
            coding.screen = Some(b.flag()?);
        }
        if coding.screen != Some(false) && !b.flag()? {
            coding.integer = Some(b.flag()?);
        }
        if order_hint {
            coding.order_bits = b.take(3)? + 1;
        }
    }
    coding.superres = b.flag()?;
    b.skip(2); // CDEF, restoration
    if b.flag()? {
        return Err(Unsupported);
    } // high_bitdepth
    let mono = profile != 1 && b.flag()?;
    if b.flag()? {
        b.skip(8);
        if !sdr(b.take(8)?) {
            return Err(Unsupported);
        }
    }
    Ok(Sequence {
        width,
        height,
        profile,
        level,
        tier,
        mono,
        reduced,
        coding,
    })
}

fn leb(bytes: &mut &[u8]) -> R<usize> {
    let mut value = 0u64;
    for shift in (0..56).step_by(7) {
        let (&byte, rest) = bytes.split_first().ok_or(Data)?;
        *bytes = rest;
        value |= u64::from(byte & 127) << shift;
        if byte < 128 {
            return usize::try_from(value).map_err(|_| Data);
        }
    }
    Err(Data)
}

pub fn inspect(bytes: &[u8]) -> R<(Option<Sequence>, bool)> {
    Inspector::default().inspect(bytes)
}

#[derive(Default)]
pub struct Inspector {
    seq: Option<Sequence>,
    refs: [tiles::Reference; 8],
}
impl Inspector {
    /// Verify all coded frames, including hidden references and later chunks.
    /// Only a shown key with its sequence header is a random access point.
    pub fn inspect(&mut self, mut bytes: &[u8]) -> R<(Option<Sequence>, bool)> {
        let mut seq = None;
        let mut key = None;
        let mut first = true;
        while let Some((&h, rest)) = bytes.split_first() {
            if h & 0x83 != 2 {
                return Err(Data);
            }
            let layer = if h & 4 != 0 {
                *rest.first().ok_or(Data)?
            } else {
                0
            };
            bytes = rest.get(usize::from(h & 4 != 0)..).ok_or(Data)?;
            let len = leb(&mut bytes)?;
            let (body, rest) = bytes.split_at_checked(len).ok_or(Data)?;
            bytes = rest;
            match h >> 3 {
                1 => {
                    let s = sequence(body)?;
                    if key.is_some()
                        || seq.is_some_and(|prev: Sequence| {
                            prev.profile != s.profile
                                || prev.width != s.width
                                || prev.height != s.height
                                || prev.mono != s.mono
                        })
                    {
                        return Err(Data);
                    }
                    seq = Some(s);
                    self.seq = Some(s);
                }
                2 if !first || len != 0 => return Err(Data),
                3 | 6 | 7 => {
                    let s = self.seq.as_ref().ok_or(Data)?;
                    let shown_key = tiles::frame(s, &mut self.refs, layer, body)?;
                    key.get_or_insert(seq.is_some() && shown_key);
                }
                _ => {}
            }
            first = false;
        }
        Ok((seq, key.ok_or(Data)?))
    }
}
