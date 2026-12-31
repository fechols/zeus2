use crate::reservation::Reservation;
use std::{fs::File, io, os::fd::AsRawFd};

pub(super) enum Section {
    File(File),
    #[cfg(target_os = "macos")]
    Anonymous(Reservation),
}
impl Section {
    pub fn file(f: &File) -> io::Result<Self> {
        Ok(Self::File(f.try_clone()?))
    }
    #[cfg(target_os = "macos")]
    pub fn copy(bytes: &[u8], size: usize) -> io::Result<Self> {
        // Darwin has no memfd. Build the immutable tail or in-memory ROM
        // before any guest can see it, without opening a temporary file.
        let mut region = Reservation::reserve(size, false).map_err(io::Error::other)?;
        assert!(bytes.len() <= size);
        unsafe {
            region.commit(0, size)?;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), region.as_ptr(), bytes.len());
        }
        region.seal(size, false).map_err(io::Error::other)?;
        Ok(Self::Anonymous(region))
    }
    #[cfg(target_os = "linux")]
    pub fn copy(bytes: &[u8], size: usize) -> io::Result<Self> {
        use std::{io::Write, os::fd::FromRawFd};
        // The private fd never leaves Zap. All views are PROT_READ.
        let fd = unsafe { libc::memfd_create(c"zap-rom".as_ptr(), libc::MFD_CLOEXEC) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        let mut f = unsafe { File::from_raw_fd(fd) };
        f.set_len(size as u64)?;
        f.write_all(bytes)?;
        Ok(Self::File(f))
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
        match file {
            Section::File(f) => self.replace(at, n, f.as_raw_fd(), offset),
            #[cfg(target_os = "macos")]
            Section::Anonymous(src) => {
                unsafe extern "C" {
                    fn zap_remap(dst: *mut u8, src: *const u8, bytes: usize) -> i32;
                }
                assert!(n > 0 && at <= self.0.reserve && n <= self.0.reserve - at);
                assert!(offset <= src.reserve && n <= src.reserve - offset);
                // SAFETY: both ranges are page aligned and inside live reservations.
                let err = unsafe { zap_remap(self.base().add(at), src.as_ptr().add(offset), n) };
                if err != 0 {
                    return Err(io::Error::other(format!("remapping ROM: Mach error {err}")));
                }
                Ok(())
            }
        }
    }
    pub(super) fn unmap(&mut self, at: usize, n: usize) -> io::Result<()> {
        self.replace(at, n, -1, 0)
    }
}
