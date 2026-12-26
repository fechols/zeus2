//! Independent lane-by-lane reference for testing native SIMD code.
use crate::{
    SharedMemory,
    helpers::reference::{minmax32, minmax64},
};
use anyhow::{Context, Result, bail};

fn mask(bits: u32) -> u128 {
    (1u128 << bits) - 1
}
fn lane(v: u128, i: u32, bits: u32) -> u128 {
    (v >> (i * bits)) & mask(bits)
}
fn signed(v: u128, bits: u32) -> i128 {
    ((v << (128 - bits)) as i128) >> (128 - bits)
}
fn pack(bits: u32, mut f: impl FnMut(u32) -> u128) -> u128 {
    let mut out = 0;
    for i in 0..128 / bits {
        out |= (f(i) & mask(bits)) << (bits * i)
    }
    out
}
fn extend(a: u128, b: u128, bits: u32, high: bool, sign: bool, multiply: bool) -> u128 {
    pack(bits, |i| {
        let pos = i + if high { 128 / bits } else { 0 };
        let read = |v| {
            let x = lane(v, pos, bits / 2);
            if sign { signed(x, bits / 2) } else { x as i128 }
        };
        (read(a) * if multiply { read(b) } else { 1 }) as u128
    })
}
fn int_ops(op: u32, a: u128, b: u128, bits: u32) -> u128 {
    let k = op & 31;
    let max = mask(bits);
    let sat = |v: i128| v.clamp(-1 - (max as i128 >> 1), max as i128 >> 1) as u128;
    if k == 3 {
        return (0..128 / bits).all(|i| lane(a, i, bits) != 0) as u128;
    }
    if k == 4 {
        return (0..128 / bits).fold(0, |m, i| m | ((lane(a, i, bits) >> (bits - 1)) << i));
    }
    if (7..=10).contains(&k) {
        return extend(a, b, bits, k.is_multiple_of(2), k < 9, false);
    }
    if k >= 28 {
        return extend(a, b, bits, k % 2 == 1, k < 30, true);
    }
    pack(bits, |i| {
        let x = lane(a, i, bits);
        let y = lane(b, i, bits);
        let (s, t) = (signed(x, bits), signed(y, bits));
        let shift = (b as u32) & (bits - 1);
        match k {
            0 => s.unsigned_abs(),
            1 => (-s) as u128,
            2 => {
                if bits == 8 {
                    x.count_ones() as u128
                } else {
                    sat((s * t + 0x4000) >> 15)
                }
            }
            5 | 6 => {
                let n = 64 / bits;
                let z = signed(lane(if i < n { a } else { b }, i % n, bits * 2), bits * 2);
                if k == 5 {
                    sat(z)
                } else {
                    z.clamp(0, max as i128) as u128
                }
            }
            11 => x << shift,
            12 => (s >> shift) as u128,
            13 => x >> shift,
            14 => x + y,
            15 => sat(s + t),
            16 => (x + y).min(max),
            17 => x.wrapping_sub(y),
            18 => sat(s - t),
            19 => x.saturating_sub(y),
            21 => x * y,
            22 => s.min(t) as u128,
            23 => x.min(y),
            24 => s.max(t) as u128,
            25 => x.max(y),
            26 => {
                let product = |j| signed(lane(a, j, 16), 16) * signed(lane(b, j, 16), 16);
                (product(2 * i) + product(2 * i + 1)) as u128
            }
            27 => (x + y + 1) >> 1,
            _ => unreachable!(),
        }
    })
}

fn cmp(op: u32, a: u128, b: u128) -> u128 {
    let (bits, k) = if op >= 0xd6 {
        (64, [0, 1, 2, 4, 6, 8][(op - 0xd6) as usize])
    } else {
        (8 << ((op - 0x23) / 10), (op - 0x23) % 10)
    };
    pack(bits, |i| {
        let (x, y) = (lane(a, i, bits), lane(b, i, bits));
        let (s, t) = (signed(x, bits), signed(y, bits));
        let ok = match k {
            0 => x == y,
            1 => x != y,
            2 => s < t,
            3 => x < y,
            4 => s > t,
            5 => x > y,
            6 => s <= t,
            7 => x <= y,
            8 => s >= t,
            _ => x >= y,
        };
        if ok { u128::MAX } else { 0 }
    })
}

macro_rules! floats {
    ($op:expr,$a:expr,$b:expr,$bits:literal,$t:ty,$minmax:ident) => {{
        pack($bits, |i| {
            let x = <$t>::from_bits(lane($a, i, $bits) as _);
            let y = <$t>::from_bits(lane($b, i, $bits) as _);
            if $op < 0x4d {
                let ok = match ($op - 0x41) % 6 {
                    0 => x == y,
                    1 => x != y,
                    2 => x < y,
                    3 => x > y,
                    4 => x <= y,
                    _ => x >= y,
                };
                return if ok { u128::MAX } else { 0 };
            }
            let z = match $op {
                0x67 | 0x74 => x.ceil(),
                0x68 | 0x75 => x.floor(),
                0x69 | 0x7a => x.trunc(),
                0x6a | 0x94 => x.round_ties_even(),
                0xe0 | 0xec => x.abs(),
                0xe1 | 0xed => -x,
                0xe3 | 0xef => x.sqrt(),
                0xe4 | 0xf0 => x + y,
                0xe5 | 0xf1 => x - y,
                0xe6 | 0xf2 => x * y,
                0xe7 | 0xf3 => x / y,
                0xe8 | 0xf4 => $minmax(x, y, false),
                0xe9 | 0xf5 => $minmax(x, y, true),
                0xea | 0xf6 => {
                    if y < x {
                        y
                    } else {
                        x
                    }
                }
                0xeb | 0xf7 => {
                    if x < y {
                        y
                    } else {
                        x
                    }
                }
                _ => unreachable!(),
            };
            z.to_bits() as u128
        })
    }};
}

#[cfg_attr(not(debug_assertions), inline(always))]
pub(crate) fn eval(
    op: u32,
    s: &mut [u128; 3],
    imm: u64,
    m: &SharedMemory,
) -> Result<()> {
    let [a, b, c] = *s;
    // Choose the same allowed relaxed result on x86 and ARM. Invalid
    // conversions saturate, swizzle zeroes high indices, lane selection
    // uses bitselect, min/max propagate NaNs, and multiply/add rounds twice.
    let op = match op {
        0x100 => 14,
        0x101..=0x104 => [0xf8, 0xf9, 0xfc, 0xfd][(op - 0x101) as usize],
        0x109..=0x10c => 0x52,
        0x10d..=0x110 => [0xe8, 0xe9, 0xf4, 0xf5][(op - 0x10d) as usize],
        0x111 => 0x82,
        x => x,
    };
    s[0] = match op {
        1..=10 | 0x54..=0x5d => {
            let base = a as u32 as u64;
            let addr = base
                .checked_add(imm & 0x00ff_ffff_ffff_ffff)
                .context("SIMD memory overflow")?;
            let size = match op {
                1..=6 | 0x5d => 8,
                7..=10 => 1 << (op - 7),
                0x5c => 4,
                _ => 1 << (op & 3),
            };
            let start = (imm >> 56) as usize * size;
            let mut bytes = if (0x54..0x5c).contains(&op) {
                b.to_le_bytes()
            } else {
                [0; 16]
            };
            let part = &mut bytes[start..start + size];
            if (88..=91).contains(&op) {
                m.write(addr, part)?;
                return Ok(());
            }
            m.read(addr, part)?;
            let v = u128::from_le_bytes(bytes);
            match op {
                1..=6 => extend(v, 0, 16 << ((op - 1) / 2), false, op % 2 == 1, false),
                7..=10 => pack(8 << (op - 7), |_| v),
                _ => v,
            }
        }
        13 => pack(8, |i| {
            let j = lane(c, i, 8) as u32;
            lane(if j < 16 { a } else { b }, j & 15, 8)
        }),
        14 => pack(8, |i| {
            let j = lane(b, i, 8) as u32;
            if j < 16 { lane(a, j, 8) } else { 0 }
        }),
        15..=20 => pack([8, 16, 32, 64, 32, 64][(op - 15) as usize], |_| a),
        21..=34 => {
            let bits = match op {
                21..=23 => 8,
                24..=26 => 16,
                27 | 28 | 31 | 32 => 32,
                _ => 64,
            };
            let pos = imm as u32;
            if matches!(op, 23 | 26 | 28 | 30 | 32 | 34) {
                let shift = pos * bits;
                (a & !(mask(bits) << shift)) | ((b & mask(bits)) << shift)
            } else {
                let v = lane(a, pos, bits);
                if matches!(op, 21 | 24) {
                    signed(v, bits) as u32 as u128
                } else {
                    v
                }
            }
        }
        0x23..=0x40 | 0xd6..=0xdb => cmp(op, a, b),
        0x41..=0x46 | 0x67..=0x6a | 0xe0..=0xeb => floats!(op, a, b, 32, f32, minmax32),
        0x47..=0x4c | 0x74 | 0x75 | 0x7a | 0x94 | 0xec..=0xf7 => {
            floats!(op, a, b, 64, f64, minmax64)
        }
        0x4d => !a,
        0x4e => a & b,
        0x4f => a & !b,
        0x50 => a | b,
        0x51 => a ^ b,
        0x52 => (a & c) | (b & !c),
        0x53 => (a != 0) as u128,
        0x5e => pack(32, |i| {
            if i < 2 {
                (f64::from_bits(lane(a, i, 64) as u64) as f32).to_bits() as u128
            } else {
                0
            }
        }),
        0x5f => pack(64, |i| {
            (f32::from_bits(lane(a, i, 32) as u32) as f64).to_bits() as u128
        }),
        0x7c..=0x7f => {
            let bits = if op < 0x7e { 8 } else { 16 };
            let get = |i| {
                let x = lane(a, i, bits);
                if op.is_multiple_of(2) {
                    signed(x, bits)
                } else {
                    x as i128
                }
            };
            pack(bits * 2, |i| (get(i * 2) + get(i * 2 + 1)) as u128)
        }
        0x60..=0xdf => int_ops(op, a, b, 8 << ((op - 0x60) / 32)),
        0xf8..=0xfd => pack(32, |i| {
            let x = lane(a, i, 32) as u32;
            match op {
                0xf8 => f32::from_bits(x) as i32 as u128,
                0xf9 => f32::from_bits(x) as u32 as u128,
                0xfa => (x as i32 as f32).to_bits() as u128,
                0xfb => (x as f32).to_bits() as u128,
                _ if i >= 2 => 0,
                0xfc => f64::from_bits(lane(a, i, 64) as u64) as i32 as u128,
                _ => f64::from_bits(lane(a, i, 64) as u64) as u32 as u128,
            }
        }),
        0xfe | 0xff => pack(64, |i| {
            let x = lane(a, i, 32) as u32;
            (if op == 0xfe {
                x as i32 as f64
            } else {
                x as f64
            })
            .to_bits() as u128
        }),
        0x105 | 0x106 => pack(32, |i| {
            let get = |v| f32::from_bits(lane(v, i, 32) as u32);
            let product = get(a) * get(b);
            ((if op == 0x105 { product } else { -product }) + get(c)).to_bits() as u128
        }),
        0x107 | 0x108 => pack(64, |i| {
            let get = |v| f64::from_bits(lane(v, i, 64) as u64);
            let product = get(a) * get(b);
            ((if op == 0x107 { product } else { -product }) + get(c)).to_bits() as u128
        }),
        0x112 | 0x113 => {
            let width = if op == 0x112 { 16 } else { 32 };
            let terms = width / 8;
            pack(width, |i| {
                let mut sum = if op == 0x113 {
                    lane(c, i, 32) as i128
                } else {
                    0
                };
                for j in i * terms..(i + 1) * terms {
                    sum += signed(lane(a, j, 8), 8) * signed(lane(b, j, 8), 8);
                }
                sum as u128
            })
        }
        _ => bail!("unknown SIMD operation"),
    };
    Ok(())
}
