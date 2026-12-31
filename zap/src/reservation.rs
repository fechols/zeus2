//! Stable virtual address space shared by the code allocator and linear memory.
use anyhow::{Result, bail, ensure};
use std::io;

pub(crate) struct Reservation {
    // During compilation: `guard` inaccessible bytes, `reserve` usable ones,
    // `guard` inaccessible bytes again.
    whole: *mut u8,
    guard: usize,
    pub reserve: usize,
}

// SAFETY: the mapping is stable. Only raw pointers are exposed. The owner
// synchronizes access and keeps the mapping alive for each use.
unsafe impl Send for Reservation {}
unsafe impl Sync for Reservation {}
impl Drop for Reservation {
    fn drop(&mut self) {
        // SAFETY: this owns the whole mapping until the last use.
        unsafe {
            #[cfg(windows)]
            {
                use windows_sys::Win32::System::Memory::*;
                VirtualFree(self.whole.cast(), 0, MEM_RELEASE);
            }
            #[cfg(unix)]
            libc::munmap(self.whole.cast(), self.reserve + 2 * self.guard);
        }
    }
}

/// Read-write memory that was never executable and is not a file's:
/// committed whole, with address space on either side that is never
/// accessible. An instance's value stack is one.
pub(crate) struct Private {
    region: Reservation,
    len: usize,
}
impl Private {
    pub fn new(len: usize, guard: usize) -> Result<Self> {
        let len = len.next_multiple_of(65536).max(65536);
        let region = Reservation::guarded(len, guard)?;
        // SAFETY: a fresh reservation, none of it in use.
        unsafe { region.commit(0, len) }.map_err(|e| anyhow::anyhow!("commit {len} bytes: {e}"))?;
        Ok(Self { region, len })
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn as_ptr(&self) -> *const u8 {
        self.region.as_ptr()
    }
    pub fn as_mut_ptr(&mut self) -> *mut u8 {
        self.region.as_ptr()
    }
}

/// A table that is written once and is read-only from then until it is
/// dropped: its own pages, never a part of the heap, with address space on
/// either side that is never accessible. What generated code calls and
/// reads through is kept in these (the functions' addresses, their
/// signatures, an instance's record and its host functions), so that a
/// stray write elsewhere in the process cannot redirect it.
pub(crate) struct Sealed<T> {
    region: Reservation,
    len: usize,
    bytes: usize,
    items: std::marker::PhantomData<T>,
}
// SAFETY: the table owns its items as a boxed slice would, and nothing can
// write them once it is made.
unsafe impl<T: Send> Send for Sealed<T> {}
unsafe impl<T: Sync> Sync for Sealed<T> {}
impl<T> Sealed<T> {
    pub fn new(mut items: Vec<T>) -> Result<Self> {
        const { assert!(align_of::<T>() <= 4096 && size_of::<T>() != 0) };
        let bytes = items
            .len()
            .checked_mul(size_of::<T>())
            .and_then(|n| n.max(1).checked_next_multiple_of(65536))
            .ok_or_else(|| anyhow::anyhow!("table too large"))?;
        let region = Reservation::guarded(bytes, 65536)?;
        // SAFETY: a fresh reservation, none of it in use; the items are
        // moved into it (the vector keeps its buffer and none of them).
        unsafe {
            region
                .commit(0, bytes)
                .map_err(|e| anyhow::anyhow!("commit {bytes} bytes: {e}"))?;
            std::ptr::copy_nonoverlapping(items.as_ptr(), region.as_ptr().cast::<T>(), items.len());
        }
        let len = items.len();
        // SAFETY: they were moved out just above.
        unsafe { items.set_len(0) };
        let mut table = Self {
            region,
            len,
            bytes,
            items: std::marker::PhantomData,
        };
        table.region.seal(bytes, false)?;
        Ok(table)
    }
    pub fn as_ptr(&self) -> *const T {
        self.region.as_ptr().cast()
    }
    /// Where it is and how many bytes of it are read-only, for tests.
    pub fn span(&self) -> (usize, usize) {
        (self.region.as_ptr() as usize, self.bytes)
    }
}
impl<T> std::ops::Deref for Sealed<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        // SAFETY: `len` initialized items, which nothing writes.
        unsafe { std::slice::from_raw_parts(self.as_ptr(), self.len) }
    }
}
impl<T> Drop for Sealed<T> {
    fn drop(&mut self) {
        if std::mem::needs_drop::<T>() {
            for i in 0..self.len {
                // SAFETY: each item is read out once, which needs no write
                // access to the table, and dropped.
                drop(unsafe { self.as_ptr().add(i).read() });
            }
        }
    }
}

impl Reservation {
    /// Address space for code: nothing accessible for 64 MiB on either side.
    pub fn new(reserve: usize) -> Result<Self> {
        Self::guarded(reserve, 64 << 20)
    }

    /// Address space with no guard of its own: linear memory lays out its.
    pub fn reserve(reserve: usize, sparse: bool) -> Result<Self> {
        Self::map(reserve, 0, sparse)
    }

    /// `reserve` bytes, none accessible yet, between two spans of `guard`
    /// bytes that never are.
    pub fn guarded(reserve: usize, guard: usize) -> Result<Self> {
        Self::map(reserve, guard, false)
    }

    fn map(reserve: usize, guard: usize, _sparse: bool) -> Result<Self> {
        let page = 65536;
        ensure!(guard.is_multiple_of(page), "guard not page aligned");
        let total = reserve
            .checked_next_multiple_of(page)
            .and_then(|n| n.checked_add(guard.checked_mul(2)?))
            .filter(|n| *n != 0 && *n <= isize::MAX as usize);
        let Some(total) = total else {
            bail!("reservation too large")
        };
        // SAFETY: reserve a fresh, inaccessible mapping at an OS-chosen address.
        #[cfg(windows)]
        let whole = unsafe {
            use windows_sys::Win32::System::Memory::*;
            VirtualAlloc(std::ptr::null(), total, MEM_RESERVE, PAGE_NOACCESS)
        };
        #[cfg(unix)]
        let whole = unsafe {
            let flags = libc::MAP_PRIVATE | libc::MAP_ANONYMOUS;
            #[cfg(target_os = "linux")]
            let flags = flags | if _sparse { libc::MAP_NORESERVE } else { 0 };
            let p = libc::mmap(std::ptr::null_mut(), total, libc::PROT_NONE, flags, -1, 0);
            if p == libc::MAP_FAILED {
                std::ptr::null_mut()
            } else {
                #[cfg(target_os = "linux")]
                if _sparse {
                    libc::madvise(p, total, libc::MADV_NOHUGEPAGE);
                }
                p
            }
        };
        if whole.is_null() {
            bail!("reserve memory: {}", io::Error::last_os_error())
        }
        Ok(Self {
            whole: whole.cast(),
            guard,
            reserve,
        })
    }

    pub fn as_ptr(&self) -> *mut u8 {
        // SAFETY: inside the one mapping.
        unsafe { self.whole.add(self.guard) }
    }

    /// # Safety
    /// This must be an unused page-aligned range, disjoint from all live pages.
    pub unsafe fn commit(&self, offset: usize, bytes: usize) -> io::Result<()> {
        assert!(offset <= self.reserve && bytes <= self.reserve - offset);
        // SAFETY: the caller exclusively owns this part of the reservation.
        unsafe {
            let start = self.as_ptr().add(offset).cast();
            #[cfg(windows)]
            {
                use windows_sys::Win32::System::Memory::*;
                if VirtualAlloc(start, bytes, MEM_COMMIT, PAGE_READWRITE).is_null() {
                    return Err(io::Error::last_os_error());
                }
            }
            #[cfg(unix)]
            if libc::mprotect(start, bytes, libc::PROT_READ | libc::PROT_WRITE) != 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }

    /// Remove write access before publishing the code to any instance.
    /// Only code compiled for this host receives execute permission.
    pub fn seal(&mut self, len: usize, execute: bool) -> Result<()> {
        ensure!(len <= self.reserve, "code outside reservation");
        if len == 0 {
            return Ok(());
        }
        #[cfg(target_os = "macos")]
        if execute {
            unsafe extern "C" {
                fn zap_needs_jit() -> i32;
                fn zap_publish(src: *const u8, len: usize, reserve: usize, guard: usize) -> *mut u8;
            }
            // SAFETY: process-wide setting fixed before compiling. Relocations
            // are relative to the image. Entry addresses are built after seal.
            if unsafe { zap_needs_jit() != 0 } {
                self.seal(len, false)?;
                let guard = self.guard;
                let reserve = len.next_multiple_of(65536);
                // SAFETY: the C publisher copies these initialized pages into
                // a fresh MAP_JIT mapping with UDF padding on each side.
                // Assignment drops the original staging reservation.
                let whole = unsafe { zap_publish(self.as_ptr(), len, reserve, guard) };
                ensure!(!whole.is_null(), "could not publish hardened JIT code: {}", io::Error::last_os_error());
                *self = Self { whole, guard, reserve };
                return Ok(());
            }
        }
        // SAFETY: the mapping is private and the compiler has finished writing.
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::System::{
                Diagnostics::Debug::FlushInstructionCache, Memory::*, Threading::GetCurrentProcess,
            };
            let protect = if execute {
                PAGE_EXECUTE_READ
            } else {
                PAGE_READONLY
            };
            let mut previous = 0;
            if VirtualProtect(self.as_ptr().cast(), len, protect, &mut previous) == 0
                || (execute
                    && FlushInstructionCache(GetCurrentProcess(), self.as_ptr().cast(), len) == 0)
            {
                return Err(io::Error::last_os_error().into());
            }
        }
        #[cfg(unix)]
        unsafe {
            let protect = if execute {
                libc::PROT_READ | libc::PROT_EXEC
            } else {
                libc::PROT_READ
            };
            if libc::mprotect(self.as_ptr().cast(), len, protect) != 0 {
                return Err(io::Error::last_os_error().into());
            }
            // An ARM core fetches instructions from a cache of its own,
            // which what was just written is not yet in.
            #[cfg(target_arch = "aarch64")]
            if execute {
                flush_instructions(self.as_ptr() as usize, len);
            }
        }
        Ok(())
    }
}

#[cfg(target_os = "macos")]
unsafe fn flush_instructions(start: usize, len: usize) {
    unsafe extern "C" {
        fn sys_icache_invalidate(start: *mut libc::c_void, len: usize);
    }
    // SAFETY: the complete sealed image is mapped and readable.
    unsafe { sys_icache_invalidate(start as _, len) };
}

/// Make newly written code what the processor executes: write each data
/// cache line back and drop each instruction cache line, as the
/// architecture asks of whoever writes code (what `__clear_cache` does).
///
/// # Safety
/// The range is mapped readable.
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
unsafe fn flush_instructions(start: usize, len: usize) {
    use core::arch::asm;
    // SAFETY: CTR_EL0 and these cache operations are open to user code on
    // Linux; the addresses are the caller's readable range.
    unsafe {
        let ctr: u64;
        asm!("mrs {}, ctr_el0", out(reg) ctr, options(nomem, nostack, preserves_flags));
        let (data, code) = (4usize << (ctr >> 16 & 15), 4usize << (ctr & 15));
        let end = start + len;
        let mut at = start & !(data - 1);
        while at < end {
            asm!("dc cvau, {}", in(reg) at, options(nostack, preserves_flags));
            at += data;
        }
        asm!("dsb ish", options(nostack, preserves_flags));
        let mut at = start & !(code - 1);
        while at < end {
            asm!("ic ivau, {}", in(reg) at, options(nostack, preserves_flags));
            at += code;
        }
        asm!("dsb ish", "isb", options(nostack, preserves_flags));
    }
}
