//! An instance's thrown exceptions.
//!
//! A `throw` keeps its values here until a handler takes them, and a
//! handler that asks for a reference (`catch_ref`, `catch_all_ref`) is
//! given the exception's number, which `throw_ref` throws again. Nothing
//! in the program says when the last such reference is gone: one is a
//! plain value in a local, a frame or a global. So exceptions were kept
//! for as long as their instance, and a program stopped at its
//! 1,048,576th throw, caught or not: C++ that throws in a loop, or C that
//! `longjmp`s, which the toolchain makes of the same instructions. (And a
//! C++ `catch` of a type takes a reference and lets it fall, so "caught
//! with no reference" does not say an exception is over.)
//!
//! So they are collected. When enough have been thrown since the last
//! time (`SWEEP`, or twice what was left then), a `throw` looks through
//! everything that can hold a reference and drops every exception nothing
//! names:
//!
//! - the instance's value stack below the throw: the frames of the
//!   functions that are running. What is above belongs to calls that have
//!   returned. The compiler keeps no reference in a register across the
//!   call that throws (only numbers and vectors are held in registers,
//!   `compile.rs`, and a helper's call spills);
//! - its globals;
//! - the exception in flight, if any;
//! - the values of every exception so found, since a tag's parameter may
//!   be a reference too.
//!
//! The look is conservative: any slot whose low 64 bits are a kept
//! exception's number keeps it (compiled code moves a reference as 64
//! bits, and what is above them in a slot may be an older value's). A
//! number kept by chance costs one exception's values, and is never
//! another exception's: a number is used once. Numbers are from `FIRST`
//! up, where a program's own counters, addresses and floats are not, so
//! that chance is small. So nothing a program may do
//! by WebAssembly's rules is refused, and the cost is in the throw, in
//! proportion to how deep the program is when it throws.

use anyhow::{Result, ensure};
use std::collections::HashMap;

/// The most exceptions something still names, and the most values in them
/// (a tag may have a thousand parameters).
const MOST: usize = 1 << 20;
const MOST_VALUES: usize = 1 << 22;
/// How many are thrown, or how many values, before the first look.
const SWEEP: usize = 4096;
const SWEEP_VALUES: usize = 1 << 16;

/// Exceptions' numbers are above this: a reference is its exception's
/// number, and 0 is the null one.
const FIRST: usize = 0xE5C0 << 48;

struct Thrown {
    tag: u32,
    values: Vec<u128>,
    named: bool,
}

pub struct Exceptions {
    /// By number: `FIRST + 1` and up, never used twice.
    kept: HashMap<usize, Thrown>,
    /// How many were ever thrown: the last one's number, less `FIRST`.
    thrown: usize,
    values: usize,
    /// The next look is at so many kept, or so many values.
    sweep_at: (usize, usize),
    /// Numbers found and not yet looked through (kept between looks for
    /// its room).
    found: Vec<usize>,
}

impl Default for Exceptions {
    fn default() -> Self {
        Exceptions { kept: HashMap::new(), thrown: 0, values: 0, sweep_at: (SWEEP, SWEEP_VALUES), found: vec![] }
    }
}

impl Exceptions {
    /// A new exception's number. `live` is everything of the instance
    /// that may hold a reference (the value stack below the throw and the
    /// globals), and `flying` the exception in flight or 0.
    pub fn throw(&mut self, tag: u32, values: &[u128], live: &[&[u128]], flying: usize) -> Result<usize> {
        let full = |e: &Self| e.kept.len() >= MOST || e.values + values.len() > MOST_VALUES;
        // (At the limit too, whenever the last look was: what is let go
        // since makes room.)
        if self.kept.len() >= self.sweep_at.0 || self.values + values.len() > self.sweep_at.1 || full(self) {
            self.sweep(live, values, flying);
        }
        ensure!(!full(self), "exception storage exhausted");
        self.thrown += 1;
        self.values += values.len();
        self.kept.insert(FIRST + self.thrown, Thrown { tag, values: values.to_vec(), named: false });
        Ok(FIRST + self.thrown)
    }

    /// An exception's tag and values, if it is kept.
    pub fn get(&self, number: usize) -> Option<(u32, &[u128])> {
        self.kept.get(&number).map(|t| (t.tag, &t.values[..]))
    }

    /// Drops every exception that nothing in `live`, `more` or `flying`
    /// names, nor any exception so named.
    fn sweep(&mut self, live: &[&[u128]], more: &[u128], flying: usize) {
        let (kept, found, last) = (&mut self.kept, &mut self.found, self.thrown);
        let mut name = |slot: u128, found: &mut Vec<usize>| {
            let number = slot as u64 as usize;
            // (Most slots are no number at all: one comparison.)
            if number.wrapping_sub(FIRST + 1) < last
                && let Some(t) = kept.get_mut(&number)
                && !std::mem::replace(&mut t.named, true)
            {
                found.push(number)
            }
        };
        name(flying as u128, found);
        for &slot in live.iter().copied().flatten().chain(more) {
            name(slot, found)
        }
        // What those hold in their own values.
        let mut next = 0;
        while next < found.len() {
            // (Taken out and put back: its values are looked through while
            // the others are marked.)
            let number = found[next];
            next += 1;
            let values = std::mem::take(&mut kept.get_mut(&number).unwrap().values);
            for &slot in &values {
                let n = slot as u64 as usize;
                if n.wrapping_sub(FIRST + 1) < last
                    && let Some(t) = kept.get_mut(&n)
                    && !std::mem::replace(&mut t.named, true)
                {
                    found.push(n)
                }
            }
            kept.get_mut(&number).unwrap().values = values;
        }
        found.clear();
        let mut values = 0;
        kept.retain(|_, t| {
            let named = std::mem::take(&mut t.named);
            if named {
                values += t.values.len()
            }
            named
        });
        self.values = values;
        self.sweep_at = ((2 * self.kept.len()).max(SWEEP), (2 * values).max(SWEEP_VALUES));
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.kept.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_nothing_names_is_dropped() {
        let mut e = Exceptions::default();
        // Far more throws than were ever kept, with nothing holding any.
        for n in 0..3 * MOST {
            // (A small number is no exception's.)
            let value = n as u128;
            let number = e.throw(7, &[value], &[], 0).unwrap();
            assert_eq!(e.get(number), Some((7, &[value][..])));
            assert!(e.len() <= SWEEP);
        }
        assert!(e.get(FIRST + 1).is_none() && e.get(1).is_none());
    }

    #[test]
    fn what_a_slot_a_global_or_another_exception_names_is_kept() {
        let mut e = Exceptions::default();
        const V: u128 = 1 << 40;
        let in_a_frame = e.throw(1, &[V + 11, V + 12], &[], 0).unwrap();
        let in_a_global = e.throw(2, &[V + 21], &[], 0).unwrap();
        let in_flight = e.throw(3, &[V + 31], &[], 0).unwrap();
        // One held only by another's values, which is held by another's,
        // which a frame holds.
        let inner = e.throw(4, &[V + 41], &[], 0).unwrap();
        let middle = e.throw(5, &[inner as u128, V + 7], &[], 0).unwrap();
        let outer = e.throw(6, &[middle as u128], &[], 0).unwrap();
        let nobodys = e.throw(7, &[V + 71], &[], 0).unwrap();
        // A slot's upper half is whatever was there: only the lower names.
        let stack = [0, 5 << 64 | in_a_frame as u128, u128::MAX, outer as u128, (nobodys as u128) << 64];
        let globals = [in_a_global as u128];
        for _ in 0..5 * SWEEP {
            e.throw(9, &[0], &[&stack, &globals], in_flight).unwrap();
        }
        assert_eq!(e.get(in_a_frame), Some((1, &[V + 11, V + 12][..])));
        assert_eq!(e.get(in_a_global), Some((2, &[V + 21][..])));
        assert_eq!(e.get(in_flight), Some((3, &[V + 31][..])));
        assert_eq!(e.get(inner), Some((4, &[V + 41][..])));
        assert_eq!(e.get(middle), Some((5, &[inner as u128, V + 7][..])));
        assert!(e.get(outer).is_some());
        assert!(e.get(nobodys).is_none());
        assert!(e.len() <= 6 + SWEEP);
        // What the one being thrown holds is kept too.
        let held = e.throw(1, &[V], &[], 0).unwrap();
        for _ in 0..2 * SWEEP {
            e.throw(9, &[held as u128], &[&[held as u128]], 0).unwrap();
        }
        assert!(e.get(held).is_some());
        // Let go, they go; the count of values is right.
        for _ in 0..2 * SWEEP {
            e.throw(9, &[0], &[], 0).unwrap();
        }
        assert!(e.get(in_a_frame).is_none() && e.get(held).is_none());
        assert_eq!(e.values, e.kept.values().map(|t| t.values.len()).sum::<usize>());
    }

    #[test]
    fn those_something_names_have_a_limit_and_large_ones_a_smaller_one() {
        // Every one named: a stack that holds every number.
        let stack: Vec<u128> = (1..=MOST as u128 + 1).map(|n| FIRST as u128 + n).collect();
        let mut e = Exceptions::default();
        for _ in 0..MOST {
            e.throw(1, &[], &[&stack], 0).unwrap();
        }
        assert!(e.throw(1, &[], &[&stack], 0).is_err());
        // Let go, the program goes on.
        assert!(e.throw(1, &[], &[], 0).is_ok());
        let large = vec![0u128; 1000];
        let mut e = Exceptions::default();
        for _ in 0..MOST_VALUES / 1000 {
            e.throw(1, &large, &[&stack], 0).unwrap();
        }
        assert!(e.throw(1, &large, &[&stack], 0).is_err());
        // Large ones nobody names never add up.
        let mut e = Exceptions::default();
        for _ in 0..100_000 {
            e.throw(1, &large, &[], 0).unwrap();
            assert!(e.values <= SWEEP_VALUES + 1000);
        }
    }
}
