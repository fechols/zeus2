//! Guest data watchpoints. The next step hook sees the previous instruction's
//! operands and the completed access. Faults never reach this hook.
use super::{Debug, Frame, Shared, Why};
use std::sync::atomic::Ordering;
use wasmparser::BinaryReader;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Watch {
    Read,
    Write,
    Access,
}

/// Where a watch starts and ends (the first address past it), and its kind.
pub(super) type Range = (u64, u64, Watch);

/// The range of `length` bytes at `start`, if it is some bytes of a memory
/// of `mapped` bytes. An address is 64 bits: a watch may be anywhere in a
/// program's memory.
fn range(start: u64, length: u64, mapped: u64) -> Option<(u64, u64)> {
    let end = start.checked_add(length)?;
    (length != 0 && end <= mapped).then_some((start, end))
}

/// The first of `watches` that an access of `length` bytes at `start`
/// touches: its address and kind.
fn touched(watches: &[Range], start: u64, length: u64, access: Watch) -> Option<(u64, Watch)> {
    if length == 0 {
        return None;
    }
    let end = start.checked_add(length)?;
    watches.iter().find_map(|&(addr, limit, kind)| {
        (start < limit && addr < end && (access == kind || access == Watch::Access || kind == Watch::Access))
            .then_some((addr, kind))
    })
}

impl Shared {
    /// Module zero, linear memory only.
    pub fn debug_watch(&self, start: u64, length: u64, kind: Watch, add: bool) -> bool {
        let Some(d) = &self.debug else { return false };
        let Some((start, end)) = range(start, length, self.mapped_memory_len() as u64) else {
            return false;
        };
        let mut w = d.watches.write().unwrap();
        let item = (start, end, kind);
        if !add {
            w.retain(|p| *p != item);
        } else if !w.contains(&item) {
            if w.len() == 32 {
                return false;
            }
            w.push(item);
        }
        d.watching.store(!w.is_empty(), Ordering::Release);
        true
    }
}

impl Debug {
    pub(super) fn hit(&self, previous: &Frame) -> Option<Why> {
        if !self.watching.load(Ordering::Acquire) {
            return None;
        }
        let pc = previous.pc;
        let bytes = self.module.get(pc as usize..)?;
        if !matches!(bytes.first()?, 0x28..=0x3e | 0xfc..=0xfe) {
            return None;
        }
        let w = self.watches.read().unwrap();
        access(bytes, &previous.values, |start, length, access| {
            touched(&w, start, length, access).map(|(addr, kind)| Why::Watch { addr, kind, pc })
        })
    }
}

// Operand depths count from one at the top. Raw instruction bytes are
// already validated by the packer and worker. Read immediates as LEBs, including memory64.
fn access<T>(code: &[u8], slots: &[u128], hit: impl Fn(u64, u64, Watch) -> Option<T>) -> Option<T> {
    use Watch::*;
    let arg = |n| slots.get(slots.len().checked_sub(n)?).map(|v| *v as u64);
    let mut r = BinaryReader::new(code, 0);
    let (depth, width, mode) = match r.read_u8().ok()? {
        op @ 0x28..=0x3e => {
            let widths = [4, 8, 4, 8, 1, 1, 2, 2, 1, 1, 2, 2, 4, 4, 4, 8, 4, 8, 1, 2, 1, 2, 4];
            if op < 0x36 {
                (1, widths[(op - 0x28) as usize], Read)
            } else {
                (2, widths[(op - 0x28) as usize], Write)
            }
        }
        0xfc => {
            let dst = arg(3)?;
            let size = arg(1)?;
            return match r.read_var_u32().ok()? {
                8 | 11 => hit(dst, size, Write), // memory.init, fill
                10 => hit(arg(2)?, size, Read).or_else(|| hit(dst, size, Write)),
                _ => None,
            };
        }
        0xfd => match r.read_var_u32().ok()? {
            0 => (1, 16, Read),
            1..=6 | 93 => (1, 8, Read),
            n @ 7..=10 => (1, 1 << (n - 7), Read),
            11 => (2, 16, Write),
            n @ 84..=87 => (2, 1 << (n - 84), Read),
            n @ 88..=91 => (2, 1 << (n - 88), Write),
            92 => (1, 4, Read),
            _ => return None,
        },
        0xfe => match r.read_var_u32().ok()? {
            1 => (3, 4, Read),
            2 => (3, 8, Read),
            n @ 0x10..=0x4e => {
                let size = [4, 8, 1, 2, 1, 2, 4][((n - 16) % 7) as usize];
                match n {
                    0x10..=0x16 => (1, size, Read),
                    0x17..=0x1d => (2, size, Write),
                    0x48..=0x4e => (3, size, Access),
                    _ => (2, size, Access),
                }
            }
            _ => return None,
        },
        _ => return None,
    };
    let flags = r.read_var_u32().ok()?;
    if flags & 64 != 0 && r.read_var_u32().ok()? != 0 {
        return None;
    }
    hit(arg(depth)?.checked_add(r.read_var_u64().ok()?)?, width, mode)
}

#[test]
fn effective_addresses() {
    use Watch::*;
    for (op, args, expected) in [
        (&[0x28, 2, 129, 1][..], &[7][..], (136, 4, Read)),
        (&[0x3e, 2, 0], &[8, 999], (8, 4, Write)),
        (&[0xfd, 11, 4, 0], &[12, 0], (12, 16, Write)),
        (&[0xfd, 86, 2, 8, 1], &[16, 0], (24, 4, Read)),
        (&[0xfe, 0x48, 2, 4], &[32, 0, 1], (36, 4, Access)),
        (&[0xfc, 10, 0, 0], &[100, 200, 17], (200, 17, Read)),
    ] {
        assert_eq!(access(op, args, |a, b, c| Some((a, b, c))), Some(expected));
    }
}

/// A watch is a 64-bit address: one past 4 GiB is set and hit as any other.
#[test]
fn a_watch_reaches_past_4_gib() {
    use Watch::*;
    const GIB: u64 = 1 << 30;
    // Eight bytes at 6 GiB, in a memory of 8 GiB.
    let at = 6 * GIB + 0x1234;
    assert_eq!(range(at, 8, 8 * GIB), Some((at, at + 8)));
    // The last bytes of the memory, and none past its end or of no length.
    assert_eq!(range(8 * GIB - 8, 8, 8 * GIB), Some((8 * GIB - 8, 8 * GIB)));
    assert_eq!(range(8 * GIB - 7, 8, 8 * GIB), None);
    assert_eq!(range(at, 0, 8 * GIB), None);
    assert_eq!(range(u64::MAX, 2, u64::MAX), None);
    let watches = [(at, at + 8, Write)];
    // A store that ends in it, one inside it, one that begins at its last byte.
    for start in [at - 3, at + 2, at + 7] {
        assert_eq!(touched(&watches, start, 4, Write), Some((at, Write)), "{start:#x}");
    }
    // What is beside it, what is the same address less 4 GiB (an address
    // cut to 32 bits), and a read of a write watch are not hits.
    assert_eq!(touched(&watches, at - 4, 4, Write), None);
    assert_eq!(touched(&watches, at + 8, 4, Write), None);
    assert_eq!(touched(&watches, at - 4 * GIB, 8, Write), None);
    assert_eq!(touched(&watches, at as u32 as u64, 8, Write), None);
    assert_eq!(touched(&watches, at, 8, Read), None);
    assert_eq!(touched(&watches, at, 8, Access), Some((at, Write)));
    // The instruction's own address arithmetic: an i64 base past 4 GiB and
    // a memory64 offset.
    let base = (5 * GIB) as u128;
    assert_eq!(
        access(&[0x37, 3, 0x80, 0x80, 0x80, 0x80, 0x04], &[base, 0], |a, b, c| Some((
            a, b, c
        ))),
        Some((6 * GIB, 8, Write))
    );
}
