//! Checked host access to shared backing stores owned by V8.
//! Only actual committed memory is addressable, even for a 64-bit guest.
use anyhow::{Result, ensure};
use std::{
    sync::{
        Arc, Condvar, Mutex,
        atomic::{
            AtomicU64, Ordering,
            Ordering::{Relaxed, SeqCst},
        },
    },
    time::Duration,
};

#[derive(Clone)]
pub(crate) struct SharedMemory(Arc<Backing>, bool);

struct Backing {
    base: std::ptr::NonNull<u8>,
    maximum: usize,
    length: Box<dyn Fn() -> usize + Send + Sync>,
    waiters: Mutex<Vec<Arc<Waiter>>>,
}

// SAFETY: external() requires an immovable shared store retained by length.
// Every host access uses atomic words or a checked pointer with its own
// synchronization contract. No Rust slice of live guest memory is exposed.
unsafe impl Send for Backing {}
unsafe impl Sync for Backing {}

struct Waiter {
    addr: usize,
    notified: Mutex<bool>,
    signal: Condvar,
}

impl SharedMemory {
    /// # Safety
    /// base is a non-null, word-aligned, stable address of shared memory.
    /// length must keep the backing alive, return its current committed size
    /// in whole words, and never shrink it, even while other threads grow it.
    pub(crate) unsafe fn external(
        base: *mut u8,
        maximum: usize,
        length: impl Fn() -> usize + Send + Sync + 'static,
    ) -> Self {
        assert!((base as usize).is_multiple_of(8) && maximum.is_multiple_of(8));
        Self(
            Arc::new(Backing {
                base: std::ptr::NonNull::new(base).expect("missing shared backing store"),
                maximum,
                length: Box::new(length),
                waiters: Mutex::default(),
            }),
            false,
        )
    }

    #[cfg(test)]
    pub(crate) fn test(pages: u64) -> Self {
        let size = pages as usize * 65536;
        let mut words = (0..size / 8).map(|_| AtomicU64::new(0)).collect::<Box<_>>();
        // SAFETY: the closure owns a fixed allocation of aligned atomic words.
        unsafe { Self::external(words.as_mut_ptr().cast(), size, move || words.len() * 8) }
    }

    pub(crate) fn len(&self) -> usize {
        let bytes = (self.0.length)();
        assert!(bytes <= self.0.maximum && bytes.is_multiple_of(8));
        bytes
    }

    pub fn wide(&self) -> bool {
        self.1
    }
    pub fn with_width(mut self, wide: bool) -> Self {
        self.1 = wide;
        self
    }

    fn access(&self, addr: usize, len: usize) -> Result<()> {
        ensure!(
            addr.checked_add(len).is_some_and(|end| end <= self.len()),
            "outside linear memory"
        );
        Ok(())
    }

    pub(crate) fn checked_ptr(&self, addr: u64, len: usize) -> Result<*mut u8> {
        let addr = usize::try_from(addr)?;
        self.access(addr, len)?;
        // SAFETY: the complete range was just checked against the live store.
        Ok(unsafe { self.0.base.as_ptr().add(addr) })
    }

    // The reservation and each published length are multiples of 64 KiB.
    #[inline]
    fn word(&self, addr: usize) -> &AtomicU64 {
        debug_assert!(addr < self.len());
        // SAFETY: callers check the complete range before accessing it. The
        // aligned word cannot straddle the end of a committed Wasm page.
        unsafe { AtomicU64::from_ptr(self.0.base.as_ptr().add(addr & !7).cast()) }
    }
    #[inline]
    fn bits(&self, addr: usize, n: usize) -> u64 {
        let shift = (addr & 7) * 8;
        let mut v = self.word(addr).load(Relaxed) >> shift;
        if (addr & 7) + n > 8 {
            v |= self.word(addr + n - 1).load(Relaxed) << (64 - shift)
        }
        v
    }
    #[inline]
    fn put(&self, addr: usize, n: usize, v: u64) {
        if n == 8 {
            self.word(addr).store(v, Relaxed)
        } else {
            let _ = self.update(addr, n, Relaxed, |_| v);
        }
    }
    #[inline]
    fn update(&self, addr: usize, n: usize, order: Ordering, mut f: impl FnMut(u64) -> u64) -> u64 {
        debug_assert!(n > 0 && n + (addr & 7) <= 8);
        let shift = 8 * (addr & 7);
        let mask = u64::MAX >> (64 - 8 * n);
        let atom = self.word(addr);
        let mut old = atom.load(order);
        loop {
            let part = (old >> shift) & mask;
            let new = (old & !(mask << shift)) | ((f(part) & mask) << shift);
            match atom.compare_exchange_weak(old, new, order, order) {
                Ok(_) => return part,
                Err(actual) => old = actual,
            }
        }
    }
    pub(crate) fn snapshot(&self, addr: u64, len: usize) -> Result<Vec<u8>> {
        self.access(usize::try_from(addr)?, len)?;
        let mut bytes = vec![0; len];
        self.read(addr, &mut bytes)?;
        Ok(bytes)
    }
    pub(crate) fn read(&self, addr: u64, out: &mut [u8]) -> Result<()> {
        let a = addr as usize;
        self.access(a, out.len())?;
        for (i, b) in out.chunks_mut(8).enumerate() {
            let bytes = self.bits(a + i * 8, b.len()).to_le_bytes();
            b.copy_from_slice(&bytes[..b.len()])
        }
        Ok(())
    }
    pub(crate) fn write(&self, addr: u64, mut data: &[u8]) -> Result<()> {
        let mut a = addr as usize;
        self.access(a, data.len())?;
        while !data.is_empty() {
            let n = (8 - (a & 7)).min(data.len());
            let mut bytes = [0; 8];
            bytes[..n].copy_from_slice(&data[..n]);
            self.put(a, n, u64::from_le_bytes(bytes));
            a += n;
            data = &data[n..]
        }
        Ok(())
    }
    /// Copy a matched message once, without constructing aliased slices
    /// of linear memory. All host accesses use the same atomic word width.
    pub(crate) fn transfer(&self, from: usize, dest: &Self, to: usize, n: usize) -> Result<()> {
        self.access(from, n)?;
        dest.access(to, n)?;
        ensure!(
            !Arc::ptr_eq(&self.0, &dest.0),
            "transfer requires distinct memories"
        );
        let mut i = 0;
        if (from | to) & 7 == 0 {
            // Four independent words expose instruction-level parallelism
            // without racing a guest or device via non-atomic memcpy.
            while i + 32 <= n {
                for j in [0, 8, 16, 24] {
                    dest.word(to + i + j)
                        .store(self.word(from + i + j).load(Relaxed), Relaxed);
                }
                i += 32;
            }
        }
        while i < n {
            let count = (8 - ((to + i) & 7)).min(n - i);
            dest.put(to + i, count, self.bits(from + i, count));
            i += count;
        }
        Ok(())
    }

    pub(crate) fn notify(&self, addr: u64, n: u32) -> Result<u32> {
        self.access(addr as usize, 4)?;
        ensure!(addr.is_multiple_of(4), "unaligned atomic");
        let mut q = self.0.waiters.lock().unwrap();
        let mut hits = 0;
        q.retain(|w| {
            if w.addr == addr as usize && hits < n {
                *w.notified.lock().unwrap() = true;
                w.signal.notify_one();
                hits += 1;
                false
            } else {
                true
            }
        });
        Ok(hits)
    }
    pub(crate) fn wait(&self, addr: u64, expected: u64, wide: bool, ns: i64) -> Result<u32> {
        let mut q = self.0.waiters.lock().unwrap();
        let value = self.atomic_load(addr, if wide { 8 } else { 4 })?;
        if value
            != if wide {
                expected
            } else {
                expected as u32 as u64
            }
        {
            return Ok(1);
        }
        if ns == 0 {
            return Ok(2);
        }
        let waiter = Arc::new(Waiter {
            addr: addr as usize,
            notified: Mutex::new(false),
            signal: Condvar::new(),
        });
        q.push(waiter.clone());
        drop(q);
        let lock = waiter.notified.lock().unwrap();
        if ns < 0 {
            drop(waiter.signal.wait_while(lock, |b| !*b).unwrap());
            return Ok(0);
        }
        let (flag, _) = waiter
            .signal
            .wait_timeout_while(lock, Duration::from_nanos(ns as u64), |b| !*b)
            .unwrap();
        if *flag {
            return Ok(0);
        }
        drop(flag);
        let mut q = self.0.waiters.lock().unwrap();
        if *waiter.notified.lock().unwrap() {
            return Ok(0);
        }
        q.retain(|w| !Arc::ptr_eq(w, &waiter));
        Ok(2)
    }
    fn atomic_load(&self, addr: u64, size: usize) -> Result<u64> {
        self.access(addr as usize, size)?;
        ensure!(addr.is_multiple_of(size as u64), "unaligned atomic");
        let word = self.word(addr as usize).load(SeqCst);
        Ok((word >> ((addr & 7) * 8)) & (u64::MAX >> (64 - 8 * size)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn committed_ranges_do_not_wrap_or_leak_adjacent_words() {
        let m = SharedMemory::test(1);
        let mut bytes = [0; 19];
        for offset in 0..8 {
            m.write(offset, &[0xab; 19]).unwrap();
            m.write(offset + 1, &[0xcd; 17]).unwrap();
            m.read(offset, &mut bytes).unwrap();
            assert_eq!(bytes[0], 0xab);
            assert_eq!(&bytes[1..18], &[0xcd; 17]);
            assert_eq!(bytes[18], 0xab);
        }
        let end = m.len() as u64;
        m.write(end - 1, &[42]).unwrap();
        assert!(m.write(end - 1, &[0, 1]).is_err());
        m.read(end - 1, &mut bytes[..1]).unwrap();
        assert_eq!(bytes[0], 42);
        assert!(m.checked_ptr(end, 0).is_ok());
        assert!(m.checked_ptr(u64::MAX, 1).is_err());
        assert!(m.read(u64::MAX - 6, &mut bytes).is_err());
        assert!(m.notify(2, 1).is_err());
        assert!(m.wait(end - 4, 0, true, 0).is_err());
    }

    #[test]
    fn transferred_bytes_must_fit_both_memories() {
        let a = SharedMemory::test(1);
        let b = SharedMemory::test(1);
        let data: Vec<_> = (0..103).collect();
        a.write(5, &data).unwrap();
        a.transfer(5, &b, 6, data.len()).unwrap();
        let mut bytes = [0; 103];
        b.read(6, &mut bytes).unwrap();
        assert_eq!(bytes.as_slice(), data);
        assert!(a.transfer(0, &a, 4, 32).is_err());
        assert!(a.transfer(a.len() - 1, &b, 6, 2).is_err());
        assert!(a.transfer(0, &b, b.len() - 1, 2).is_err());
        b.read(6, &mut bytes).unwrap();
        assert_eq!(bytes.as_slice(), data);
    }
}
