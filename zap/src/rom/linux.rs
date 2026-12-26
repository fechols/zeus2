use crate::reservation::Reservation;
use std::{
    fs::File,
    io::{self, Write},
    os::fd::{AsRawFd, FromRawFd},
};

pub(super) struct Section(File);
impl Section {
    pub fn file(f: &File) -> io::Result<Self> {
        Ok(Self(f.try_clone()?))
    }
    pub fn copy(bytes: &[u8], size: usize) -> io::Result<Self> {
        // The private fd never leaves Zap. All views are PROT_READ.
        let fd = unsafe { libc::memfd_create(c"zap-rom".as_ptr(), libc::MFD_CLOEXEC) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let mut f = unsafe { File::from_raw_fd(fd) };
        f.set_len(size as u64)?;
        f.write_all(bytes)?;
        Ok(Self(f))
    }
}

pub(crate) struct Arena(Reservation);
impl Arena {
    pub fn new(len: usize, sparse: bool) -> anyhow::Result<Self> {
        Ok(Self(Reservation::reserve(len, sparse)?))
    }
    pub fn base(&self) -> *mut u8 {
        self.0.as_ptr()
    }
    pub fn grow(&mut self, start: usize, n: usize, lazy: bool) -> io::Result<()> {
        if !lazy {
            // SAFETY: growth holds the memory lock and excludes ROM aliases.
            unsafe {
                self.0.commit(start, n)?;
            }
        }
        Ok(())
    }
    fn replace(&mut self, at: usize, n: usize, fd: i32, offset: usize) -> io::Result<()> {
        assert!(n > 0 && at <= self.0.reserve && n <= self.0.reserve - at);
        let (prot, flags) = if fd < 0 {
            (libc::PROT_NONE, libc::MAP_ANONYMOUS)
        } else {
            (libc::PROT_READ, 0)
        };
        // SAFETY: this entire page-aligned interval is exclusively reserved
        // by this arena. Never expose a free hole between mappings.
        let p = unsafe {
            libc::mmap(
                self.base().add(at).cast(),
                n,
                prot,
                libc::MAP_PRIVATE | libc::MAP_FIXED | flags,
                fd,
                offset as libc::off_t,
            )
        };
        if p == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    pub(super) fn map(
        &mut self,
        at: usize,
        n: usize,
        file: &Section,
        offset: usize,
    ) -> io::Result<()> {
        self.replace(at, n, file.0.as_raw_fd(), offset)
    }
    pub(super) fn unmap(&mut self, at: usize, n: usize) -> io::Result<()> {
        self.replace(at, n, -1, 0)
    }
}
