use crate::rom::{Arena, LIMIT32, Rom};
use crate::{MemoryType, reservation::Reservation};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;
use std::sync::atomic::AtomicU8;
use std::sync::{
    Arc, Condvar, Mutex,
    atomic::{AtomicU64, AtomicUsize, Ordering, Ordering::*},
};
use std::time::Duration;
pub(crate) const PAGE: usize = 65536;

struct Waiter {
    addr: usize,
    notified: Mutex<bool>,
    signal: Condvar,
}
/// The base of a memory, read once: a store to guest bytes may be to
/// anything as far as the compiler knows, so a loop that asks the memory for
/// its base loads it again for every word.
///
/// Every method is unsafe for one reason: the caller has checked that the
/// bytes it names are inside the memory.
#[derive(Clone, Copy)]
struct Words(*mut u8);
impl Words {
    #[inline(always)]
    unsafe fn word<'a>(self, addr: usize) -> &'a AtomicU64 {
        // SAFETY: the base is at a page, and the aligned word cannot
        // straddle the end of a committed Wasm page.
        unsafe { AtomicU64::from_ptr(self.0.add(addr & !7).cast()) }
    }
    #[inline(always)]
    unsafe fn bits(self, addr: usize, n: usize) -> u64 {
        unsafe {
            let shift = (addr & 7) * 8;
            let mut v = self.word(addr).load(Relaxed) >> shift;
            if (addr & 7) + n > 8 {
                v |= self.word(addr + n - 1).load(Relaxed) << (64 - shift)
            }
            v
        }
    }
    #[inline(always)]
    unsafe fn put(self, addr: usize, n: usize, v: u64) {
        unsafe {
            if n == 8 {
                self.word(addr).store(v, Relaxed)
            } else {
                let _ = self.update(addr, n, Relaxed, |_| v);
            }
        }
    }
    // Aligned destination, whole words. Dispatch once on
    // source alignment so the join becomes a constant-shift EXTR or SHRD.
    unsafe fn copy_words<const OFFSET: usize>(self, to: usize, from: usize, mut n: usize) {
        debug_assert!(n >= 8 && n & 7 == 0 && to & 7 == 0 && from & 7 == OFFSET);
        let mut to = to & !7;
        let mut src = from & !7;
        unsafe {
            let mut low = if OFFSET == 0 {
                0
            } else {
                self.word(src).load(Relaxed)
            };
            if OFFSET != 0 {
                src += 8;
            }
            let join = |lo: u64, hi: u64| {
                if OFFSET == 0 {
                    hi
                } else {
                    (lo >> (8 * OFFSET)) | (hi << (64 - 8 * OFFSET))
                }
            };
            while n >= 32 {
                // Load the complete group before writing overlapping bytes.
                // For aligned copies never read a fifth word past the end.
                let a = self.word(src).load(Relaxed);
                let b = self.word(src + 8).load(Relaxed);
                let c = self.word(src + 16).load(Relaxed);
                let d = self.word(src + 24).load(Relaxed);
                self.word(to).store(join(low, a), Relaxed);
                self.word(to + 8).store(join(a, b), Relaxed);
                self.word(to + 16).store(join(b, c), Relaxed);
                self.word(to + 24).store(join(c, d), Relaxed);
                low = d;
                src += 32;
                to += 32;
                n -= 32;
            }
            while n != 0 {
                let high = self.word(src).load(Relaxed);
                self.word(to).store(join(low, high), Relaxed);
                low = high;
                src += 8;
                to += 8;
                n -= 8;
            }
        }
    }
    #[inline(always)]
    unsafe fn update(self, addr: usize, n: usize, order: Ordering, mut f: impl FnMut(u64) -> u64) -> u64 {
        debug_assert!(n > 0 && n + (addr & 7) <= 8);
        let shift = 8 * (addr & 7);
        let mask = u64::MAX >> (64 - 8 * n);
        let atom = unsafe { self.word(addr) };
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
}
// Windows charges commit for MEM_COMMIT, even for untouched bytes. Linux
// normally demand-pages MAP_NORESERVE, but ignores it in strict mode.
// In those cases make just the faulting host page accessible. The bitmap
// is allocated before entering generated code. No heap or locks on fault.
struct Pager {
    shift: u32,
    present: Box<[AtomicU64]>,
}
impl Pager {
    fn new() -> Option<Self> {
        #[cfg(target_os = "linux")]
        if std::fs::read_to_string("/proc/sys/vm/overcommit_memory")
            .is_ok_and(|mode| matches!(mode.trim(), "0" | "1"))
        {
            return None;
        }
        Some(Self::for_host())
    }

    fn for_host() -> Self {
        #[cfg(unix)]
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
        #[cfg(windows)]
        let page = 4096usize; // Windows x86-64
        assert!(page.is_power_of_two() && PAGE.is_multiple_of(page));
        Self {
            shift: page.trailing_zeros(),
            present: (0..(1usize << 32) / page / 64)
                .map(|_| AtomicU64::new(0))
                .collect(),
        }
    }

    fn touch(&self, base: *mut u8, addr: usize, n: usize) -> bool {
        if n == 0 {
            return true;
        }
        for page in (addr >> self.shift)..=((addr + n - 1) >> self.shift) {
            let mask = 1u64 << (page % 64);
            let bits = &self.present[page / 64];
            if bits.load(Acquire) & mask != 0 {
                continue;
            }
            // SAFETY: the caller validated the entire range. Simultaneous
            // commits are idempotent and never reset already written bytes.
            let p = unsafe { base.add(page << self.shift) };
            let size = 1usize << self.shift;
            #[cfg(windows)]
            unsafe {
                use windows_sys::Win32::System::Memory::*;
                if VirtualAlloc(p.cast(), size, MEM_COMMIT, PAGE_READWRITE).is_null() {
                    return false;
                }
            }
            #[cfg(unix)]
            unsafe {
                if libc::mprotect(p.cast(), size, libc::PROT_READ | libc::PROT_WRITE) != 0 {
                    return false;
                }
            }
            bits.fetch_or(mask, Release);
        }
        true
    }
}

/// Wasm pages that several memories may grow into between them: each
/// grows as it likes, and a grow that would take their sum past the budget
/// fails as one past a memory's own maximum does.
pub struct Budget(std::sync::atomic::AtomicU64);
impl Budget {
    pub fn new(pages: u64) -> Arc<Self> {
        Arc::new(Self(std::sync::atomic::AtomicU64::new(pages)))
    }
    /// Pages not yet granted.
    pub fn left(&self) -> u64 {
        self.0.load(Acquire)
    }
    /// Takes pages for something that is not a memory's growth (Zeus: what
    /// a cartridge holds of a GPU that shares the host's memory), or says
    /// there are not that many left.
    pub fn take(&self, pages: u64) -> bool {
        self.0
            .try_update(AcqRel, Acquire, |left| left.checked_sub(pages))
            .is_ok()
    }
    /// Gives back pages taken.
    pub fn give(&self, pages: u64) {
        self.0.fetch_add(pages, AcqRel);
    }
}

#[derive(Default)]
struct Layout {
    arena: Option<Arena>,
    // Guest start -> (ROM offset, length). RAM grows monotonically below these.
    windows: BTreeMap<usize, (usize, usize)>,
}

struct Memory {
    budget: Option<Arc<Budget>>,
    pager: Option<Pager>,
    failed: std::sync::atomic::AtomicBool,
    region: Option<Reservation>,
    base: usize,
    rom: Option<Rom>,
    mapped: Box<[AtomicU8]>,
    len: AtomicUsize,
    max: usize,
    growth: Mutex<Layout>,
    waiters: Mutex<Vec<Arc<Waiter>>>,
}

impl Drop for Memory {
    fn drop(&mut self) {
        // Charge once per memory, however many instances share it.
        if let Some(budget) = &self.budget {
            budget.give((*self.len.get_mut() / PAGE) as u64);
        }
    }
}

/// Cloneable, non-moving linear memory. Addresses and sizes are bytes, except
/// for the page counts supplied to new and grow.
#[derive(Clone)]
pub struct SharedMemory(Arc<Memory>);
impl SharedMemory {
    pub fn new(initial: u64, maximum: u64) -> Result<Self> {
        Self::allocate(initial, maximum, false, None, None)
    }
    /// A private wasm32 address space. Growth changes the guest limit
    /// without committing the entire new range to the host.
    pub fn sparse32(initial: u64) -> Result<Self> {
        Self::sparse32_within(initial, None)
    }
    /// `sparse32`, its pages (the initial ones too) taken from a budget.
    pub fn sparse32_within(initial: u64, budget: Option<Arc<Budget>>) -> Result<Self> {
        Self::allocate(initial, 65536, true, None, budget)
    }
    pub fn with_rom(t: MemoryType, sparse: bool, rom: Rom) -> Result<Self> {
        Self::with_rom_within(t, sparse, rom, None)
    }
    /// `with_rom`, its pages (the initial ones too) taken from a budget.
    pub fn with_rom_within(t: MemoryType, sparse: bool, rom: Rom, budget: Option<Arc<Budget>>) -> Result<Self> {
        Self::validate_type(t)?;
        Self::allocate(t.initial, t.maximum.unwrap_or(65536), sparse, Some(rom), budget)
    }
    fn validate_type(t: MemoryType) -> Result<()> {
        ensure!(
            !t.memory64 && t.page_size_log2.is_none() && t.maximum.unwrap_or(65536) <= 65536,
            "expected wasm32 memory with 64 KiB pages"
        );
        Ok(())
    }
    fn allocate(
        initial: u64,
        maximum: u64,
        sparse: bool,
        rom: Option<Rom>,
        budget: Option<Arc<Budget>>,
    ) -> Result<Self> {
        ensure!(initial <= maximum && maximum <= 65536, "invalid memory limits");
        let max = maximum as usize * PAGE;
        // Fence the full index range even if the declared maximum is small.
        let reserve = crate::fault::RESERVE;
        let mut layout = Layout::default();
        let (base, region, pages) = if rom.is_some() {
            let arena = Arena::new(reserve, sparse)?;
            let base = arena.base() as usize;
            layout.arena = Some(arena);
            (base, None, LIMIT32 / PAGE)
        } else {
            let region = Reservation::reserve(reserve, sparse)?;
            (region.as_ptr() as usize, Some(region), 0)
        };
        let m = Self(Arc::new(Memory {
            budget,
            region,
            base,
            rom,
            mapped: (0..pages).map(|_| AtomicU8::new(0)).collect(),
            pager: if sparse { Pager::new() } else { None },
            failed: std::sync::atomic::AtomicBool::new(false),
            len: AtomicUsize::new(0),
            max,
            growth: Mutex::new(layout),
            waiters: Mutex::new(vec![]),
        }));
        m.grow(initial).context("could not commit linear memory")?;
        Ok(m)
    }
    /// A memory of this type that grows to its declared maximum or to
    /// `limit_bytes` of host RAM, whichever is less.
    pub fn within(t: MemoryType, limit_bytes: u64) -> Result<Self> {
        Self::within_budget(t, limit_bytes, None)
    }
    /// Charge committed pages to the same allowance as GPU resources.
    pub fn within_budget(t: MemoryType, limit_bytes: u64, budget: Option<Arc<Budget>>) -> Result<Self> {
        Self::validate_type(t)?;
        let maximum = t.maximum.unwrap_or(65536).min(limit_bytes / PAGE as u64);
        ensure!(t.initial <= maximum, "the program needs {} pages of memory and the host allows {maximum}", t.initial);
        Self::for_type_within(MemoryType { maximum: Some(maximum), ..t }, budget)
    }
    pub fn for_type(t: MemoryType) -> Result<Self> {
        Self::for_type_within(t, None)
    }
    /// `for_type`, its pages (the initial ones too) taken from a budget.
    pub fn for_type_within(t: MemoryType, budget: Option<Arc<Budget>>) -> Result<Self> {
        Self::validate_type(t)?;
        Self::allocate(t.initial, t.maximum.unwrap_or(65536), false, None, budget)
    }
    /// Takes pages of the memory's budget for something else of the same
    /// instance (its tables), or says they are not there. With no budget
    /// there is always room.
    pub(crate) fn charge(&self, pages: u64) -> bool {
        self.0.budget.as_ref().is_none_or(|b| b.take(pages))
    }
    /// Gives such pages back.
    pub(crate) fn refund(&self, pages: u64) {
        if let Some(budget) = &self.0.budget {
            budget.give(pages)
        }
    }
    pub fn len(&self) -> usize {
        self.0.len.load(Acquire)
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    pub(crate) fn has_guard_pages(&self) -> bool {
        self.0.max <= LIMIT32
    }
    pub fn maximum(&self) -> usize {
        self.0.max
    }
    /// A checked pointer into the stable reservation, for synchronous native
    /// graphics calls. The caller must keep this memory alive throughout.
    pub fn checked_ptr(&self, addr: u64, len: usize) -> Result<*mut u8> {
        self.access(addr as usize, len)?;
        Ok(self.base().wrapping_add(addr as usize))
    }
    pub fn load32(&self, addr: u64) -> Result<u32> {
        Ok(self.atomic_load(addr, 4)? as u32)
    }
    pub(crate) fn base(&self) -> *mut u8 {
        self.0.base as *mut u8
    }
    pub(crate) fn size_ptr(&self) -> *const AtomicUsize {
        &self.0.len
    }
    // Checked loads consult the page map only on the slow path outside RAM.
    pub(crate) fn rom_limits(&self) -> (usize, usize) {
        match &self.0.rom {
            Some(_) => (LIMIT32, self.0.mapped.as_ptr() as usize),
            None => (0, 0),
        }
    }
    fn pages(&self, offset: usize, n: usize) -> Option<&Rom> {
        let rom = self.0.rom.as_ref()?;
        (n != 0 && (offset | n).is_multiple_of(PAGE) && offset.checked_add(n)? <= rom.bytes().len())
            .then_some(rom)
    }
    pub fn map_rom(&self, offset: u64, len: u64) -> Option<u64> {
        let (offset, n) = (offset as usize, len as usize);
        let rom = self.pages(offset, n)?;
        let mut layout = self.0.growth.lock().ok()?;
        // Leave room for the one-past pointer of the last C/Rust slice.
        // This page remains available to RAM when all windows are gone.
        let mut hi = LIMIT32 - PAGE;
        for (&start, &(_, size)) in layout.windows.iter().rev() {
            if hi - (start + size) >= n {
                break;
            }
            hi = start;
        }
        let at = hi.checked_sub(n)?;
        if at == 0 || at < self.len() {
            return None;
        }
        rom.map(layout.arena.as_mut()?, at, offset, n).ok()?;
        layout.windows.insert(at, (offset, n));
        for entry in &self.0.mapped[at / PAGE..hi / PAGE] {
            entry.store(1, Release);
        }
        Some(at as u64)
    }
    pub fn unmap_rom(&self, addr: u64, len: u64) -> Option<()> {
        let (at, n) = (addr as usize, len as usize);
        let mut layout = self.0.growth.lock().ok()?;
        let &(offset, size) = layout.windows.get(&at)?;
        if size != n {
            return None;
        }
        self.0
            .rom
            .as_ref()?
            .unmap(layout.arena.as_mut()?, at, offset, n)
            .ok()?;
        for entry in &self.0.mapped[at / PAGE..(at + n) / PAGE] {
            entry.store(0, Release);
        }
        layout.windows.remove(&at);
        Some(())
    }
    /// Borrow the permanent backing, never the revocable guest alias.
    /// The lock only protects translation, not the consumer's lifetime.
    pub fn rom_bytes(&self, addr: u64, n: usize) -> Option<&[u8]> {
        let rom = self.0.rom.as_ref()?;
        let a = addr as usize;
        if a < self.len() {
            return None;
        }
        let layout = self.0.growth.lock().ok()?;
        let (&at, &(offset, size)) = layout.windows.range(..=a).next_back()?;
        if a.checked_add(n)? > at + size {
            return None;
        }
        let offset = offset + (a - at);
        rom.bytes().get(offset..offset.checked_add(n)?)
    }
    pub fn readable(&self, addr: u64, n: usize) -> bool {
        self.check(addr as usize, n).is_ok() || self.rom_bytes(addr, n).is_some()
    }
    pub fn grow(&self, pages: u64) -> Option<u64> {
        let mut layout = self.0.growth.lock().ok()?;
        let old = self.len();
        let bytes = (pages as usize).checked_mul(PAGE)?;
        let end = old.checked_add(bytes)?;
        if end > self.0.max
            || layout
                .windows
                .first_key_value()
                .is_some_and(|(&at, _)| end > at)
        {
            return None;
        }
        if bytes != 0 {
            if self.0.budget.as_ref().is_some_and(|b| !b.take(pages)) {
                return None;
            }
            // SAFETY: this range is reserved, disjoint from every published page.
            let made = if let Some(arena) = layout.arena.as_mut() {
                arena.grow(old, bytes, self.0.pager.is_some()).is_ok()
            } else if self.0.pager.is_none() {
                self.0.region.as_ref().is_some_and(|r| unsafe { r.commit(old, bytes).is_ok() })
            } else {
                true
            };
            if !made {
                if let Some(budget) = &self.0.budget {
                    budget.give(pages);
                }
                return None;
            }
            self.0.len.store(end, Release)
        }
        Some((old / PAGE) as u64)
    }
    pub(crate) fn needs_sites(&self) -> bool {
        self.0.pager.is_some()
    }
    pub fn commit_failed(&self) -> bool {
        self.0.failed.load(Acquire)
    }

    pub(crate) fn fault_in(&self, addr: usize) -> bool {
        self.needs_sites() && addr < self.len() && self.touch(addr, 1)
    }

    fn touch(&self, addr: usize, n: usize) -> bool {
        if let Some(pager) = &self.0.pager
            && !pager.touch(self.base(), addr, n)
        {
            self.0.failed.store(true, Release);
            return false;
        }
        true
    }
    fn access(&self, addr: usize, n: usize) -> Result<()> {
        self.check(addr, n)?;
        ensure!(self.touch(addr, n), "host memory commit failed");
        Ok(())
    }

    pub(crate) fn check(&self, addr: usize, n: usize) -> Result<()> {
        ensure!(
            addr.checked_add(n).is_some_and(|end| end <= self.len()),
            "memory out of bounds"
        );
        Ok(())
    }
    // Keep all Rust accesses to shared bytes the same atomic width. Rust
    // does not permit concurrent overlapping atomics of different widths.
    // The reservation and each published length are multiples of 64 KiB.
    #[inline]
    fn words(&self) -> Words {
        Words(self.base())
    }
    #[inline]
    fn word(&self, addr: usize) -> &AtomicU64 {
        debug_assert!(addr < self.len());
        // SAFETY: callers check the complete range before accessing it.
        unsafe { self.words().word(addr) }
    }
    #[cfg(test)]
    fn update(&self, addr: usize, n: usize, order: Ordering, f: impl FnMut(u64) -> u64) -> u64 {
        // SAFETY: as for `word`.
        unsafe { self.words().update(addr, n, order, f) }
    }
    /// Own the bytes before validating or passing them to a native API.
    /// Check the entire range before attempting a guest-sized allocation.
    pub fn snapshot(&self, addr: u64, len: usize) -> Result<Vec<u8>> {
        ensure!(self.readable(addr, len), "memory out of bounds");
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(len)?;
        bytes.resize(len, 0);
        self.read(addr, &mut bytes)?;
        Ok(bytes)
    }

    pub fn read(&self, addr: u64, out: &mut [u8]) -> Result<()> {
        // SAFETY: `out` is that many bytes that may be written.
        unsafe { self.read_to(addr, out.as_mut_ptr(), out.len()) }
    }
    /// `read` into memory that is only ever written here, a byte of it
    /// never read: a device's upload memory can be given as it is.
    ///
    /// # Safety
    /// `to` is valid for writes of `n` bytes, and is not this memory.
    pub unsafe fn read_to(&self, addr: u64, mut to: *mut u8, mut n: usize) -> Result<()> {
        let mut a = addr as usize;
        if let Some(src) = self.rom_bytes(addr, n) {
            unsafe { std::ptr::copy_nonoverlapping(src.as_ptr(), to, n) };
            return Ok(());
        }
        self.access(a, n)?;
        let w = self.words();
        // SAFETY: the whole range was checked, here and in each routine
        // below, before the first word of it is read or written.
        unsafe {
            if a & 7 != 0 {
                let head = (8 - (a & 7)).min(n);
                let first = w.bits(a, head).to_le_bytes();
                std::ptr::copy_nonoverlapping(first.as_ptr(), to, head);
                to = to.add(head);
                a += head;
                n -= head
            }
            // The source is at a word now: a load and a store for each.
            while n >= 8 {
                to.cast::<u64>().write_unaligned(w.word(a).load(Relaxed).to_le());
                to = to.add(8);
                a += 8;
                n -= 8
            }
            if n != 0 {
                let last = w.word(a).load(Relaxed).to_le_bytes();
                std::ptr::copy_nonoverlapping(last.as_ptr(), to, n)
            }
        }
        Ok(())
    }
    pub fn write(&self, addr: u64, mut data: &[u8]) -> Result<()> {
        let mut a = addr as usize;
        self.access(a, data.len())?;
        let w = self.words();
        let part = |b: &[u8]| {
            let mut bytes = [0; 8];
            bytes[..b.len()].copy_from_slice(b);
            u64::from_le_bytes(bytes)
        };
        unsafe {
            if a & 7 != 0 && !data.is_empty() {
                let n = (8 - (a & 7)).min(data.len());
                w.put(a, n, part(&data[..n]));
                a += n;
                data = &data[n..]
            }
            while data.len() >= 8 {
                // SAFETY: eight bytes of `data` are left.
                let v = u64::from_le(data.as_ptr().cast::<u64>().read_unaligned());
                w.word(a).store(v, Relaxed);
                a += 8;
                data = &data[8..]
            }
            if !data.is_empty() {
                w.put(a, data.len(), part(data))
            }
        }
        Ok(())
    }
    pub(crate) fn fill(&self, mut to: usize, val: u8, mut n: usize) -> Result<()> {
        self.access(to, n)?;
        let w = self.words();
        let pattern = u64::from_le_bytes([val; 8]);
        unsafe {
            if to & 7 != 0 && n != 0 {
                let size = (8 - (to & 7)).min(n);
                w.put(to, size, pattern);
                to += size;
                n -= size
            }
            while n >= 32 {
                w.word(to).store(pattern, Relaxed);
                w.word(to + 8).store(pattern, Relaxed);
                w.word(to + 16).store(pattern, Relaxed);
                w.word(to + 24).store(pattern, Relaxed);
                to += 32;
                n -= 32;
            }
            while n >= 8 {
                w.word(to).store(pattern, Relaxed);
                to += 8;
                n -= 8
            }
            if n != 0 {
                w.put(to, n, pattern)
            }
        }
        Ok(())
    }
    pub(crate) fn copy(&self, mut to: usize, mut from: usize, mut n: usize) -> Result<()> {
        if let Some(src) = self.rom_bytes(from as u64, n) {
            return self.write(to as u64, src);
        }
        self.access(to, n)?;
        self.access(from, n)?;
        if to == from {
            return Ok(());
        }
        let w = self.words();
        unsafe {
            if to > from && to - from < n {
                // The ranges overlap and the bytes move up: from the end
                // down, the destination at a word after the first piece.
                let tail = ((to + n) & 7).min(n);
                if tail != 0 {
                    n -= tail;
                    w.put(to + n, tail, w.bits(from + n, tail));
                }
                while n >= 8 {
                    n -= 8;
                    w.word(to + n).store(w.bits(from + n, 8), Relaxed);
                }
                if n != 0 {
                    w.put(to, n, w.bits(from, n));
                }
                return Ok(());
            }
            if n != 0 && to & 7 != 0 {
                let size = (8 - (to & 7)).min(n);
                w.put(to, size, w.bits(from, size));
                to += size;
                from += size;
                n -= size;
            }
            if n >= 8 {
                let words = n & !7;
                match from & 7 {
                    0 => w.copy_words::<0>(to, from, words),
                    1 => w.copy_words::<1>(to, from, words),
                    2 => w.copy_words::<2>(to, from, words),
                    3 => w.copy_words::<3>(to, from, words),
                    4 => w.copy_words::<4>(to, from, words),
                    5 => w.copy_words::<5>(to, from, words),
                    6 => w.copy_words::<6>(to, from, words),
                    _ => w.copy_words::<7>(to, from, words),
                }
                to += words;
                from += words;
                n -= words;
            }
            if n != 0 {
                w.put(to, n, w.bits(from, n))
            }
        }
        Ok(())
    }
    /// Copy a matched message once, without constructing aliased slices
    /// of linear memory. All host accesses use the same atomic word width.
    pub fn transfer(&self, from: usize, dest: &Self, to: usize, n: usize) -> Result<()> {
        if let Some(src) = self.rom_bytes(from as u64, n) {
            ensure!(
                !Arc::ptr_eq(&self.0, &dest.0),
                "transfer requires distinct memories"
            );
            return dest.write(to as u64, src);
        }
        self.access(from, n)?;
        dest.access(to, n)?;
        ensure!(
            !Arc::ptr_eq(&self.0, &dest.0),
            "transfer requires distinct memories"
        );
        let (src, dst) = (self.words(), dest.words());
        let mut i = 0;
        // SAFETY: both ranges were checked above.
        unsafe {
            if (from | to) & 7 == 0 {
                // Two independent words expose instruction-level parallelism
                // without racing a guest or device via non-atomic memcpy.
                while i + 16 <= n {
                    let x = src.word(from + i).load(Relaxed);
                    let y = src.word(from + i + 8).load(Relaxed);
                    dst.word(to + i).store(x, Relaxed);
                    dst.word(to + i + 8).store(y, Relaxed);
                    i += 16;
                }
            }
            while i < n {
                let count = (8 - ((to + i) & 7)).min(n - i);
                dst.put(to + i, count, src.bits(from + i, count));
                i += count;
            }
        }
        Ok(())
    }

    pub fn notify(&self, addr: u64, n: u32) -> Result<u32> {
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
    pub fn wait(&self, addr: u64, expected: u64, wide: bool, ns: i64) -> Result<u32> {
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
    #[cfg(test)]
    pub(crate) fn atomic(&self, id: u32, addr: u64, x: u64, y: u64) -> Result<u64> {
        let op = (id - 0x10) / 7;
        let size = [4, 8, 1, 2, 1, 2, 4][((id - 0x10) % 7) as usize];
        self.access(addr as usize, size)?;
        ensure!(addr.is_multiple_of(size as u64), "unaligned atomic");
        if op == 0 {
            let word = self.word(addr as usize).load(SeqCst);
            return Ok((word >> ((addr & 7) * 8)) & (u64::MAX >> (64 - 8 * size)));
        }
        if size == 8 && op == 1 {
            self.word(addr as usize).store(x, SeqCst);
            return Ok(0);
        }
        let mask = u64::MAX >> (64 - 8 * size);
        Ok(self.update(addr as usize, size, SeqCst, |old| match op {
            1 | 7 => x,
            2 => old.wrapping_add(x),
            3 => old.wrapping_sub(x),
            4 => old & x,
            5 => old | x,
            6 => old ^ x,
            8 => {
                if old == x & mask {
                    y
                } else {
                    old
                }
            }
            _ => unreachable!(),
        }))
    }
}

#[cfg(all(test, any(windows, target_os = "linux")))]
mod sparse_tests {
    use super::*;

    #[cfg(windows)]
    fn backed(m: &SharedMemory) -> usize {
        use windows_sys::Win32::System::Memory::*;
        let mut total = 0;
        let mut at = 0;
        while at < m.len() {
            let mut info = MEMORY_BASIC_INFORMATION::default();
            // SAFETY: this query only inspects the live reservation.
            assert_ne!(
                unsafe { VirtualQuery(m.base().add(at).cast(), &mut info, size_of_val(&info)) },
                0
            );
            if info.State == MEM_COMMIT {
                total += info.RegionSize.min(m.len() - at);
            }
            at += info.RegionSize;
        }
        total
    }

    #[cfg(target_os = "linux")]
    fn backed(m: &SharedMemory) -> usize {
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
        let mut vec = vec![0u8; m.len() / page];
        // SAFETY: mincore writes one byte per page of the live mapping.
        assert_eq!(
            unsafe { libc::mincore(m.base().cast(), m.len(), vec.as_mut_ptr()) },
            0
        );
        vec.into_iter().filter(|x| x & 1 != 0).count() * page
    }

    #[test]
    fn rom_page_lifetime_and_growth() {
        let image: Vec<_> = (0..PAGE * 3 + 12).map(|i| 1 + (i / PAGE) as u8).collect();
        let rom = Rom::from_bytes(&image).unwrap();
        let page = PAGE as u64;
        for sparse in [true, false] {
            let m = SharedMemory::allocate(1, 65536, sparse, Some(rom.clone()), None).unwrap();
            for (offset, len) in [
                (0, 0),
                (0, 1),
                (1, page),
                (4 * page, page),
                (page, u64::MAX),
                (u64::MAX - 65535, page),
            ] {
                assert_eq!(m.map_rom(offset, len), None);
            }
            let first = m.map_rom(page, page * 2).unwrap();
            assert_eq!(first % page, 0);
            assert_eq!(m.len(), PAGE);
            let second = m.map_rom(page, page).unwrap();
            assert!(second + page <= first);
            assert!(m.rom_bytes(first + page - 1, 2) == Some(&[2, 3][..]));
            assert!(m.checked_ptr(first, 1).is_err());
            assert!(m.write(first - 1, &[9, 10]).is_err());
            assert!(m.grow(65535).is_none());
            assert!(m.unmap_rom(first, page).is_none());
            assert!(m.unmap_rom(first + page, page).is_none());
            let pinned = m.rom_bytes(first, 4).unwrap();
            let worker = m.clone();
            std::thread::spawn(move || {
                worker.unmap_rom(first, page * 2).unwrap();
                assert!(worker.unmap_rom(first, page * 2).is_none());
                assert!(worker.read(first, &mut [0; 1]).is_err());
                assert_eq!(worker.map_rom(2 * page, 2 * page), Some(first));
            })
            .join()
            .unwrap();
            assert_eq!(pinned, &[2; 4]);
            assert_eq!(m.rom_bytes(first + page + 11, 2), Some(&[4, 0][..]));
            m.unmap_rom(second, page).unwrap();
            m.unmap_rom(first, page * 2).unwrap();
            assert_eq!(m.map_rom(0, 4 * page), Some(first - 2 * page));
            m.unmap_rom(first - 2 * page, 4 * page).unwrap();
            if sparse {
                assert_eq!(m.grow(65535), Some(1));
                let mut b = [1; 4];
                m.read(first, &mut b).unwrap();
                assert_eq!(b, [0; 4]);
            }
        }
        assert!(SharedMemory::new(1, 65537).is_err());
    }

    #[test]
    fn sparse_growth_does_not_back_the_reservation() {
        let memories: Vec<_> = (0..16)
            .map(|_| SharedMemory::sparse32(1).unwrap())
            .collect();
        for m in &memories {
            assert_eq!(m.grow(65535), Some(1));
            assert_eq!(backed(m), 0);
        }
        #[cfg(windows)]
        let page = 4096;
        #[cfg(target_os = "linux")]
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
        for (i, m) in memories.iter().enumerate() {
            for a in [0, 1 << 31, u32::MAX as u64] {
                m.write(a, &[1 + i as u8]).unwrap();
            }
            assert_eq!(backed(m), 3 * page);
        }
        eprintln!(
            "16 x 4 GiB, 0 bytes after growth, {} bytes for 48 touched host pages",
            48 * page
        );
    }

    #[test]
    fn sparse_fault_handler_retries_valid_accesses_only() {
        // Exercise the explicit pager on Linux even under overcommit 0/1.
        // No global kernel configuration changes are necessary.
        let mut m = SharedMemory::sparse32(0).unwrap();
        Arc::get_mut(&mut m.0).unwrap().pager = Some(Pager::for_host());
        assert_eq!(m.grow(2), Some(0));
        let wasm = wat::parse_str(
            r#"(module
            (import "env" "memory" (memory 2 65536 shared))
            (func (export "read") (param i32) (result i32) (i32.load (local.get 0)))
            (func (export "store") (param i32) (i32.store (local.get 0) (i32.const 42))))"#,
        )
        .unwrap();
        let engine = crate::Engine::new(crate::Config {
            sparse: true,
            ..Default::default()
        })
        .unwrap();
        let module = engine.compile(&wasm).unwrap();
        let mut instance = crate::Linker::new()
            .instantiate_with_memory(&module, (), None, None, Some(&m))
            .unwrap();
        assert_eq!(instance.call::<_, i32>("read", 0).unwrap(), 0);
        instance.call::<_, ()>("store", 65534).unwrap();
        assert_eq!(instance.call::<_, i32>("read", 65534).unwrap(), 42);
        assert!(instance.call::<_, i32>("read", 131069).is_err());
        assert!(!m.fault_in(131072));
    }

    #[test]
    fn snapshots_check_the_entire_range_before_allocating() {
        let memory = SharedMemory::sparse32(1).unwrap();
        memory.write(65533, b"abc").unwrap();
        let copy = memory.snapshot(65533, 3).unwrap();
        memory.write(65533, b"def").unwrap();
        assert_eq!(copy, b"abc");
        assert!(memory.snapshot(65536, 0).unwrap().is_empty());
        for (addr, n) in [(65533, 4), (u64::MAX, 1), (1, usize::MAX)] {
            assert!(memory.snapshot(addr, n).is_err());
        }
    }

    #[test]
    fn writes_of_nothing_change_nothing() {
        let original: [u8; 64] = std::array::from_fn(|i| i as u8 + 1);
        let mut now = [0; 64];
        let memory = SharedMemory::new(1, 1).unwrap();
        let other = SharedMemory::new(1, 1).unwrap();
        memory.write(0, &original).unwrap();
        for at in 0..16usize {
            memory.write(at as u64, &[]).unwrap();
            memory.fill(at, 0, 0).unwrap();
            memory.copy(at, 40, 0).unwrap();
            other.transfer(0, &memory, at, 0).unwrap();
            memory.read(0, &mut now).unwrap();
            assert_eq!(now, original, "at {at}");
        }
        // An empty data segment is such a write.
        let wasm = wat::parse_str(
            r#"(module (memory 1) (data (i32.const 0) "abcdefgh") (data (i32.const 3) ""))"#,
        )
        .unwrap();
        let module = crate::Engine::new(Default::default()).unwrap().compile(&wasm).unwrap();
        let instance = crate::Linker::new().instantiate(&module, ()).unwrap();
        instance.memory().read(0, &mut now[..8]).unwrap();
        assert_eq!(&now[..8], b"abcdefgh");
    }

    #[test]
    fn sparse_transfer_is_exact_across_host_page_boundaries() {
        let a = SharedMemory::sparse32(2).unwrap();
        let b = SharedMemory::sparse32(2).unwrap();
        let bytes: Vec<_> = (0..9003).map(|i| i as u8).collect();
        for s in 0..8 {
            a.write(65528 + s, &bytes).unwrap();
            for d in 0..8 {
                let mut out = vec![255; bytes.len() + 2];
                b.write(65527 + d, &out).unwrap();
                a.transfer(65528 + s as usize, &b, 65528 + d as usize, bytes.len())
                    .unwrap();
                b.read(65527 + d, &mut out).unwrap();
                assert_eq!((out[0], out[out.len() - 1]), (255, 255));
                assert_eq!(&out[1..out.len() - 1], &bytes);
            }
        }
    }

    #[test]
    fn memories_of_one_budget_grow_to_it_together() {
        let budget = Budget::new(10);
        let a = SharedMemory::sparse32_within(2, Some(budget.clone())).unwrap();
        let b = SharedMemory::sparse32_within(2, Some(budget.clone())).unwrap();
        assert_eq!(budget.left(), 6);
        assert_eq!(a.grow(5), Some(2));
        assert_eq!(b.grow(2), None, "one page is left");
        assert_eq!(b.grow(1), Some(2));
        assert_eq!(a.grow(1), None);
        assert_eq!(a.grow(0), Some(7), "asking for nothing still answers");
        assert_eq!((a.len() + b.len()) / PAGE, 10);
        // A memory too large for what is left is not made.
        assert!(SharedMemory::sparse32_within(1, Some(budget)).is_err());
    }
}
