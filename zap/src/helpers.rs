//! Native ABI for host calls, traps, scheduling and bulk operations.
//! Each emitted call has a statically chosen entry in the immutable helper table.
use crate::{
    code::*,
    runtime::{Helper, MAX_TABLE, State, Vm},
};
use anyhow::{Context, Result, bail, ensure};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    slice,
};

// Only services which actually cross the runtime boundary have a slot.
pub(crate) const GROW: u32 = 0;
pub(crate) const HOST: u32 = 1;
pub(crate) const ZERO: u32 = 2;
pub(crate) const THROW: u32 = 3;
pub(crate) const RETHROW: u32 = 4;
pub(crate) const CATCH: u32 = 5;
pub(crate) const ATOMIC: u32 = 6;
pub(crate) const BULK: u32 = 1; // bulk opcodes 8..17 occupy slots 9..18
pub(crate) const MEMORY_COPY: u32 = BULK + 10;
pub(crate) const MEMORY_FILL: u32 = BULK + 11;
pub(crate) const ENTER: u32 = 19;
pub(crate) const STEP: u32 = 20;
pub(crate) const LEAVE: u32 = 21;
pub(crate) const TICK: u32 = 22;
pub(crate) const TRACE: u32 = 23;
const COUNT: usize = 24;
unsafe extern "C" fn invalid(_: *mut Vm, _: *mut u128, _: u64) -> u32 {
    ERROR
}
macro_rules! install {
    ($t:ident,$f:ident,$base:expr, $($i:expr),+)=>{$($t[($base+$i) as usize]=Helper { call: $f::<{$base+$i}> };)+};
}
unsafe extern "C" fn trace(vm: *mut Vm, status: *mut u128, index: u64) -> u32 {
    // This helper's second ABI slot carries an integer status, never a pointer.
    let st = unsafe { &mut *(*vm).state };
    if st.trace.len() < 128 {
        st.trace.push(index);
    }
    status as usize as u32
}
pub(crate) static HELPERS: [Helper; COUNT] = {
    let mut t = [Helper { call: invalid }; COUNT];
    t[TRACE as usize] = Helper { call: trace };
    install!(
        t, builtin, 0, GROW, HOST, ZERO, THROW, RETHROW, CATCH, ENTER, STEP, LEAVE, TICK
    );
    install!(t, builtin, ATOMIC, 0, 1, 2);
    install!(t, builtin, BULK, 8, 12, 14, 15, 17);
    t[MEMORY_COPY as usize] = Helper { bulk: bulk::<true> };
    t[MEMORY_FILL as usize] = Helper { bulk: bulk::<false> };
    t
};

fn report(vm: &mut Vm, e: anyhow::Error) -> u32 {
    unsafe { (*vm.state).error = Some(e) };
    ERROR
}
#[inline]
fn caught(vm: &mut Vm, f: impl FnOnce(&mut Vm) -> Result<u32>) -> u32 {
    match catch_unwind(AssertUnwindSafe(|| f(vm))) {
        Ok(Ok(status)) => status,
        Ok(Err(e)) => report(vm, e),
        Err(_) => report(vm, anyhow::anyhow!("host callback panicked")),
    }
}
unsafe extern "C" fn bulk<const COPY: bool>(vm: *mut Vm, to: u32, value: u32, n: u32) -> u32 {
    caught(unsafe { &mut *vm }, |vm| {
        let memory = unsafe { &(*vm.state).memory };
        if COPY {
            memory.copy(to as usize, value as usize, n as usize)?;
        } else {
            memory.fill(to as usize, value as u8, n as usize)?;
        }
        Ok(OK)
    })
}
unsafe extern "C" fn builtin<const ID: u32>(vm: *mut Vm, p: *mut u128, imm: u64) -> u32 {
    caught(unsafe { &mut *vm }, |vm| {
        if (ENTER..=TICK).contains(&ID) {
            use crate::Event;
            if ID == TICK && imm != 0 {
                // SAFETY: the previous instruction produced this live slot.
                // Lockstep canonicalizes arithmetic NaNs but preserves the
                // bits of moves, sign changes, copysign and reinterpret.
                unsafe {
                    canonicalize(&mut *p, imm);
                }
            }
            let event = match ID {
                ENTER => Event::Enter(imm as u32, (imm >> 32) as u32),
                STEP => Event::Step {
                    pc: imm as u32,
                    // SAFETY: emitted after both stack checks. Only the
                    // validator's live value slots are exposed to the hook.
                    slots: unsafe { slice::from_raw_parts(p, (imm >> 32) as usize) },
                    globals: unsafe { &(*vm.state).globals },
                },
                LEAVE => Event::Leave,
                _ => Event::Tick,
            };
            unsafe { (vm.event)(vm.host, event)? };
            return Ok(OK);
        }
        if ID == HOST {
            unsafe { (vm.invoke)(vm, p, imm as u32)? }
            return Ok(OK);
        }
        if (ATOMIC..=ATOMIC + 2).contains(&ID) {
            // Allow a cooperative scheduler to yield instead of blocking
            // the entire host thread. Other embedders use SharedMemory.
            let st = unsafe { &*vm.state };
            let meta = &st.module.0.meta;
            let [a, b, c] = unsafe { *p.cast::<[u128; 3]>() };
            let addr = (a as u32 as u64)
                .checked_add(imm)
                .context("memory out of bounds")?;
            let mut result = None;
            let event = if ID == ATOMIC {
                crate::Event::Notify {
                    addr,
                    count: b as u32,
                    result: &mut result,
                }
            } else {
                ensure!(
                    meta.memory.is_some_and(|m| m.shared),
                    "atomic wait requires shared memory"
                );
                crate::Event::Wait {
                    addr,
                    expected: b as u64,
                    wide: ID == ATOMIC + 2,
                    timeout: c as i64,
                    result: &mut result,
                }
            };
            unsafe {
                (vm.event)(vm.host, event)?;
            }
            if let Some(value) = result {
                unsafe {
                    *p = value as u128;
                }
                return Ok(OK);
            }
        }
        let st = unsafe { &mut *vm.state };
        let m = &st.module.0.meta;
        match ID {
            ZERO => unsafe { p.write_bytes(0, imm as usize) },
            THROW => {
                let n = m.types[m.tags[imm as usize] as usize].params().len();
                // Everything that may hold a reference to an exception, for
                // the times the kept ones are looked through
                // (`exceptions.rs`): the frames below this throw, which
                // are those of the functions running, and the globals.
                let below = (p as usize - st.stack) / size_of::<u128>();
                let frames = unsafe { slice::from_raw_parts(st.stack as *const u128, below) };
                st.pending = st.exceptions.throw(
                    imm as u32,
                    unsafe { slice::from_raw_parts(p, n) },
                    &[frames, &st.globals],
                    st.pending,
                )?;
                return Ok(THROWN);
            }
            RETHROW => {
                let r = unsafe { p.read() } as usize;
                ensure!(st.exceptions.get(r).is_some(), "invalid exception reference");
                st.pending = r;
                return Ok(THROWN);
            }
            CATCH => {
                let (tag, values) = st
                    .exceptions
                    .get(st.pending)
                    .context("no exception is in flight")?;
                if imm as u32 != u32::MAX && tag != imm as u32 {
                    return Ok(THROWN);
                }
                let n = if imm as u32 == u32::MAX {
                    0
                } else {
                    values.len()
                };
                // Target label arity and slot capacity were checked while lowering.
                unsafe {
                    std::ptr::copy_nonoverlapping(values.as_ptr(), p, n);
                    if imm >> 32 != 0 {
                        p.add(n).write(st.pending as u128)
                    }
                }
                st.pending = 0;
                st.trace.clear();
            }
            _ => misc(ID, st, unsafe { &mut *p.cast::<[u128; 3]>() }, imm)?,
        }
        Ok(OK)
    })
}

fn range(start: usize, len: usize, limit: usize) -> Result<std::ops::Range<usize>> {
    ensure!(
        start <= limit && len <= limit - start,
        "segment or table out of bounds"
    );
    Ok(start..start + len)
}
fn misc(id: u32, st: &mut State, s: &mut [u128; 3], imm: u64) -> Result<()> {
    let mem = &st.memory;
    let m = &st.module.0.meta;
    let [a, b, c] = *s;
    let [x, y, n] = [a, b, c].map(|v| v as u32 as usize);
    let tid = imm as u32 as usize;
    match id {
        GROW => {
            s[0] = mem
                .grow(x as u64)
                .unwrap_or(u32::MAX as u64) as u128
        }
        ATOMIC..=8 => {
            let op = id - ATOMIC;
            if matches!(op, 1 | 2) {
                ensure!(
                    m.memory.is_some_and(|t| t.shared),
                    "atomic wait requires shared memory"
                );
            }
            let addr = (x as u64)
                .checked_add(imm)
                .context("memory out of bounds")?;
            s[0] = match op {
                0 => mem.notify(addr, b as u32)? as u128,
                1 | 2 => mem.wait(addr, b as u64, op == 2, c as i64)? as u128,
                _ => unreachable!(),
            }
        }
        9..=18 => match id - BULK {
            8 => {
                let data = if st.segments[tid] {
                    &[][..]
                } else {
                    &m.data[tid].1[..]
                };
                let r = range(b as u32 as usize, c as u32 as usize, data.len())?;
                mem.write(x as u64, &data[r])?
            }
            12 => {
                let table = (imm >> 32) as usize;
                let dst = &mut st.tables[table];
                let src = if st.elems[tid] {
                    &[][..]
                } else {
                    &m.elements[tid].1[..]
                };
                let r = range(x, n, dst.len())?;
                dst[r].copy_from_slice(&src[range(b as u32 as usize, n, src.len())?])
            }
            14 => {
                let from = (imm >> 32) as usize;
                let src = range(y, n, st.tables[from].len())?;
                let dst = range(x, n, st.tables[tid].len())?;
                if tid == from {
                    st.tables[tid].copy_within(src, dst.start)
                } else {
                    let [source, dest] = st.tables.get_disjoint_mut([from, tid])?;
                    dest[dst].copy_from_slice(&source[src])
                }
            }
            15 => {
                let ty = m.tables[tid].0;
                // All of an instance's tables together have the limit one
                // had (a program may have a hundred), and are of its
                // memory's budget.
                let all: usize = st.tables.iter().map(Vec::len).sum();
                let tab = &mut st.tables[tid];
                let old = tab.len();
                let delta = y;
                let max = ty.maximum.unwrap_or(MAX_TABLE).min(MAX_TABLE);
                // (The room is asked for last: a table that could not be made
                // larger has taken nothing of the budget.)
                if delta > max as usize - old
                    || delta > MAX_TABLE as usize - all
                    || tab.try_reserve(delta).is_err()
                    || !crate::runtime::table_room(&st.memory, &mut st.table_pages.1, all + delta)
                {
                    s[0] = u32::MAX as u128;
                } else {
                    tab.resize(old + delta, a as u32);
                    st.table_views[tid] = crate::runtime::TableView::new(tab);
                    s[0] = old as u128
                }
            }
            17 => {
                let t = &mut st.tables[tid];
                let r = range(x, n, t.len())?;
                t[r].fill(b as u32)
            }
            _ => bail!("unknown builtin"),
        },
        _ => bail!("unknown builtin"),
    }
    Ok(())
}

fn canonicalize(slot: &mut u128, kind: u64) {
    let (bits, lanes, nan) = match kind {
        1 => (32, 1, 0x7fc0_0000u128),
        2 => (64, 1, 0x7ff8_0000_0000_0000),
        3 => (32, 4, 0x7fc0_0000),
        4 => (64, 2, 0x7ff8_0000_0000_0000),
        _ => return,
    };
    for i in 0..lanes {
        let shift = i * bits;
        let v = *slot >> shift;
        if if bits == 32 {
            f32::from_bits(v as u32).is_nan()
        } else {
            f64::from_bits(v as u64).is_nan()
        } {
            *slot = (*slot & !(((1u128 << bits) - 1) << shift)) | (nan << shift);
        }
    }
}

#[cfg(test)]
pub(crate) mod reference {
    use super::*;
    macro_rules! minmax {
        ($f:ident,$t:ty) => {
            pub(crate) fn $f(a: $t, b: $t, max: bool) -> $t {
                if a.is_nan() || b.is_nan() {
                    a + b
                } else if a == b {
                    <$t>::from_bits(if max {
                        a.to_bits() & b.to_bits()
                    } else {
                        a.to_bits() | b.to_bits()
                    })
                } else if (a > b) == max {
                    a
                } else {
                    b
                }
            }
        };
    }
    minmax!(minmax32, f32);
    minmax!(minmax64, f64);

    pub(crate) fn number(op: u32, s: &mut [u128; 3]) -> u32 {
        let (a, b) = (s[0] as u64, s[1] as u64);
        let (x, y) = (a as u32, b as u32);
        let (f, g) = (f32::from_bits(x), f32::from_bits(y));
        let (d, e) = (f64::from_bits(a), f64::from_bits(b));
        macro_rules! trap {
            ($s:literal) => {
                return match $s {
                    "integer divide by zero" => DIV_ZERO,
                    "integer overflow" => OVERFLOW,
                    _ => BAD_CONVERSION,
                }
            };
        }
        if (matches!(op, 0x6d..=0x70) && y == 0) || (matches!(op, 0x7f..=0x82) && b == 0) {
            trap!("integer divide by zero")
        }
        let r = match op {
            0x5b => (f == g) as u64,
            0x5c => (f != g) as u64,
            0x5d => (f < g) as u64,
            0x5e => (f > g) as u64,
            0x5f => (f <= g) as u64,
            0x60 => (f >= g) as u64,
            0x61 => (d == e) as u64,
            0x62 => (d != e) as u64,
            0x63 => (d < e) as u64,
            0x64 => (d > e) as u64,
            0x65 => (d <= e) as u64,
            0x66 => (d >= e) as u64,
            0x67 => x.leading_zeros() as u64,
            0x68 => x.trailing_zeros() as u64,
            0x69 => x.count_ones() as u64,
            0x6d => match (x as i32).checked_div(y as i32) {
                Some(n) => n as u32 as u64,
                None => trap!("integer overflow"),
            },
            0x6e => (x / y) as u64,
            0x6f => (x as i32).wrapping_rem(y as i32) as u32 as u64,
            0x70 => (x % y) as u64,
            0x79 => a.leading_zeros() as u64,
            0x7a => a.trailing_zeros() as u64,
            0x7b => a.count_ones() as u64,
            0x7f => match (a as i64).checked_div(b as i64) {
                Some(n) => n as u64,
                None => trap!("integer overflow"),
            },
            0x80 => a / b,
            0x81 => (a as i64).wrapping_rem(b as i64) as u64,
            0x82 => a % b,
            0x8b..=0x98 => match op {
                0x8b => f.abs(),
                0x8c => -f,
                0x8d => f.ceil(),
                0x8e => f.floor(),
                0x8f => f.trunc(),
                0x90 => f.round_ties_even(),
                0x91 => f.sqrt(),
                0x96 | 0x97 => minmax32(f, g, op == 0x97),
                _ => f.copysign(g),
            }
            .to_bits() as u64,
            0x99..=0xa6 => match op {
                0x99 => d.abs(),
                0x9a => -d,
                0x9b => d.ceil(),
                0x9c => d.floor(),
                0x9d => d.trunc(),
                0x9e => d.round_ties_even(),
                0x9f => d.sqrt(),
                0xa4 | 0xa5 => minmax64(d, e, op == 0xa5),
                _ => d.copysign(e),
            }
            .to_bits(),
            0xa7 | 0xad | 0xbc | 0xbe => x as u64,
            0xa8..=0xab | 0xae..=0xb1 => {
                let n = if matches!(op, 0xa8 | 0xa9 | 0xae | 0xaf) {
                    f as f64
                } else {
                    d
                };
                let t = n.trunc();
                let wide = op >= 0xae;
                let signed = op & 1 == 0;
                let limit = if wide {
                    18446744073709551616.
                } else {
                    4294967296.
                };
                let (lo, hi) = if signed {
                    (-limit * 0.5, limit * 0.5)
                } else {
                    (0., limit)
                };
                if !(lo..hi).contains(&t) {
                    trap!("invalid integer conversion")
                }
                if wide {
                    if signed { t as i64 as u64 } else { t as u64 }
                } else if signed {
                    t as i32 as u32 as u64
                } else {
                    t as u32 as u64
                }
            }
            0xac | 0xc4 => x as i32 as i64 as u64,
            0xb2..=0xb6 => match op {
                0xb2 => x as i32 as f32,
                0xb3 => x as f32,
                0xb4 => a as i64 as f32,
                0xb5 => a as f32,
                _ => d as f32,
            }
            .to_bits() as u64,
            0xb7..=0xbb => match op {
                0xb7 => x as i32 as f64,
                0xb8 => x as f64,
                0xb9 => a as i64 as f64,
                0xba => a as f64,
                _ => f as f64,
            }
            .to_bits(),
            0xbd | 0xbf => a,
            0xc0 => x as i8 as i32 as u32 as u64,
            0xc1 => x as i16 as i32 as u32 as u64,
            0xc2 => a as i8 as i64 as u64,
            0xc3 => a as i16 as i64 as u64,
            0xc5..=0xcc => {
                let t = op - 0xc5;
                let f = if t & 2 == 0 { f as f64 } else { d };
                match t & 5 {
                    0 => f as i32 as u32 as u64,
                    1 => f as u32 as u64,
                    4 => f as i64 as u64,
                    _ => f as u64,
                }
            }
            _ => panic!("unknown scalar operation {op}"),
        };
        s[0] = r as u128;
        OK
    }
}
