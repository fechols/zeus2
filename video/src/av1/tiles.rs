//! AV1 §5.9.2 through tile_info(). The permitted 4K rectangle always fits
//! in a single legal tile. To require a split we only need the first column
//! and, if it spans the picture, the first row. Never infer tiles from the
//! number of tile groups, the container, or the number of decoder workers.
use super::*;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Coding {
    pub width_bits: u32,
    pub height_bits: u32,
    pub sb: u32,
    pub order_bits: u32,
    pub frame_id: u32,
    pub delta_id: u32,
    pub presentation: u32,
    pub removal: u32,
    pub models: [Option<u32>; 32],
    pub screen: Option<bool>,
    pub integer: Option<bool>,
    pub ref_mvs: bool,
    pub superres: bool,
}

#[derive(Clone, Copy, Default)]
pub(super) struct Reference {
    width: u32,
    height: u32,
    order: u32,
    key: bool,
}

fn adaptive(b: &mut Bits, fixed: Option<bool>) -> R<bool> {
    fixed.map_or_else(|| b.flag(), Ok)
}

// ns(n), AV1 §4.10.4. A non-uniform tile encodes its dimension minus one.
fn split(b: &mut Bits, units: u32, uniform: bool) -> R<bool> {
    if units <= 1 {
        return Ok(false);
    }
    if uniform {
        return b.flag();
    }
    let bits = units.ilog2();
    let cutoff = (2 << bits) - units;
    let v = b.take(bits)?;
    let first = if v < cutoff {
        v
    } else {
        (v << 1) + b.take(1)? - cutoff
    };
    Ok(first + 1 < units)
}

fn require_tiles(b: &mut Bits, cols: u32, rows: u32) -> R<()> {
    let uniform = b.flag()?;
    if split(b, cols, uniform)? || split(b, rows, uniform)? {
        Ok(())
    } else {
        Err(TilesRequired)
    }
}

// Short signalling names only LAST and GOLDEN. If frame_size_with_refs
// inherits a different slot's dimensions, resolve its index by relative
// order hints (AV1 set_frame_refs, §7.8).
fn short_refs(
    refs: &[Reference; 8],
    order: u32,
    bits: u32,
    last: usize,
    golden: usize,
) -> [usize; 7] {
    let half = 1 << (bits - 1);
    let shifted = refs.map(|r| (r.order + half + 2 * half - order) % (2 * half));
    let mut used = [false; 8];
    used[last] = true;
    used[golden] = true;
    let mut slots = [None; 7];
    slots[0] = Some(last);
    slots[3] = Some(golden);
    for i in [6, 4, 5] {
        let future = (0..8).filter(|&j| !used[j] && shifted[j] >= half);
        slots[i] = if i == 6 {
            future.max_by_key(|&j| shifted[j])
        } else {
            future.min_by_key(|&j| shifted[j])
        };
        if let Some(j) = slots[i] {
            used[j] = true;
        }
    }
    let earliest = (0..8).min_by_key(|&j| shifted[j]).unwrap();
    slots.map(|slot| {
        slot.unwrap_or_else(|| {
            let past = (0..8)
                .filter(|&j| !used[j] && shifted[j] < half)
                .max_by_key(|&j| shifted[j])
                .unwrap_or(earliest);
            used[past] = true;
            past
        })
    })
}

pub(super) fn frame(seq: &Sequence, refs: &mut [Reference; 8], layer: u8, body: &[u8]) -> R<bool> {
    let mut b = Bits(body, 0);
    let c = &seq.coding;
    if !seq.reduced && b.flag()? {
        // show_existing_frame has no tile_info of its own. It may only
        // display a reference which already passed the check below.
        let r = refs[b.take(3)? as usize];
        if r.width == 0 {
            return Err(Data);
        }
        if r.key {
            refs.fill(r);
        }
        return Ok(false);
    }
    let kind = if seq.reduced { 0 } else { b.take(2)? };
    let intra = kind == 0 || kind == 2;
    let shown = seq.reduced || b.flag()?;
    b.skip(if shown { c.presentation } else { 1 });
    let key = kind == 0 && shown;
    let resilient = key || kind == 3 || b.flag()?;
    let disable_cdf = b.flag()?;
    let screen = adaptive(&mut b, c.screen)?;
    let integer = screen && adaptive(&mut b, c.integer)?;
    b.skip(c.frame_id);
    let resize = kind == 3 || (!seq.reduced && b.flag()?);
    let order = b.take(c.order_bits)?;
    if !intra && !resilient {
        b.skip(3);
    }
    if c.removal > 0 && b.flag()? {
        for &id in c.models.iter().flatten() {
            let temporal = (layer >> 5) as u32;
            let spatial = ((layer >> 3) & 3) as u32;
            if id == 0 || ((id >> temporal) & (id >> (8 + spatial)) & 1) != 0 {
                b.skip(c.removal);
            }
        }
    }
    let refresh = if key || kind == 3 { 255 } else { b.take(8)? };
    if resilient && (!intra || refresh != 255) {
        b.skip(8 * c.order_bits);
    }

    let mut inherited = None;
    if !intra {
        let short = c.order_bits > 0 && b.flag()?;
        let mut indices = if short {
            short_refs(
                refs,
                order,
                c.order_bits,
                b.take(3)? as usize,
                b.take(3)? as usize,
            )
        } else {
            [0; 7]
        };
        for index in &mut indices {
            if !short {
                *index = b.take(3)? as usize;
            }
            b.skip(c.delta_id);
        }
        if resize && !resilient {
            for index in indices {
                if b.flag()? {
                    inherited = Some(refs[index]);
                    break;
                }
            }
        }
    }
    let (width, height) = if let Some(r) = inherited {
        (r.width, r.height)
    } else if resize {
        (b.take(c.width_bits)? + 1, b.take(c.height_bits)? + 1)
    } else {
        (seq.width, seq.height)
    };
    if width == 0 || height == 0 || width > seq.width || height > seq.height {
        return Err(Data);
    }
    let scaled = c.superres && b.flag()?;
    let coded_width = if scaled {
        let denom = 9 + b.take(3)?;
        ((width * 8 + denom / 2) / denom).max(width.min(16))
    } else {
        width
    };
    if inherited.is_none() && b.flag()? {
        b.skip(32);
    } // render_size
    if intra {
        if screen && !scaled {
            b.skip(1);
        } // allow_intrabc
    } else {
        if !integer {
            b.skip(1);
        }
        if !b.flag()? {
            b.skip(2);
        } // interpolation filter
        b.skip(1); // motion_mode_switchable
        if !resilient && c.ref_mvs {
            b.skip(1);
        }
    }
    if !seq.reduced && !disable_cdf {
        b.skip(1);
    }
    require_tiles(&mut b, coded_width.div_ceil(c.sb), height.div_ceil(c.sb))?;
    for (slot, r) in refs.iter_mut().enumerate() {
        if (refresh >> slot) & 1 != 0 {
            *r = Reference {
                width,
                height,
                order,
                key: kind == 0,
            };
        }
    }
    Ok(key)
}

#[test]
fn uniform_and_explicit_layouts_need_at_least_two_tiles() {
    // Uniform spacing flag followed by column and row increments.
    for (byte, cols, rows, ok) in [
        (0x80, 2, 2, false),
        (0xc0, 2, 1, true),
        (0xa0, 2, 2, true),
        (0xc0, 1, 2, true),
        (0xff, 1, 1, false),
        // Explicit widths and heights, two superblocks per dimension.
        (0x60, 2, 2, false),
        (0x40, 2, 2, true),
        (0x00, 2, 2, true),
        (0x78, 3, 3, false),
        (0x70, 3, 3, true),
    ] {
        let result = require_tiles(&mut Bits(&[byte], 0), cols, rows);
        assert_eq!(result, if ok { Ok(()) } else { Err(TilesRequired) });
    }
}
