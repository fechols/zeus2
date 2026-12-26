//! Immutable ROM. A permanent view serves checked host reads even if a
//! concurrent munmap revokes the guest alias. Only a short final page
//! needs copying for disk-backed images.
use crate::memory::PAGE;
use anyhow::{Result, ensure};
use std::{fs::File, io, sync::Arc};

pub(crate) const LIMIT32: usize = 1 << 32;

#[cfg(windows)]
#[path = "rom/windows.rs"]
mod os;
#[cfg(unix)]
#[path = "rom/linux.rs"]
mod os;
pub(crate) use os::Arena;
use os::Section;

struct Image {
    view: Arena,
    data: Option<Section>,
    tail: Option<Section>,
    full: usize,
    size: usize,
}

#[derive(Clone)]
pub struct Rom(Arc<Image>);

impl Rom {
    /// # Safety
    /// The underlying regular file must remain immutable while any copy
    /// of this ROM (including a guest view) is live.
    pub unsafe fn file(file: &File, bytes: &[u8]) -> Result<Self> {
        ensure!(
            file.metadata()?.len() == bytes.len() as u64,
            "cartridge changed size"
        );
        let full = bytes.len() / PAGE * PAGE;
        let data = (full != 0).then(|| Section::file(file)).transpose()?;
        let tail = (full < bytes.len())
            .then(|| Section::copy(&bytes[full..], PAGE))
            .transpose()?;
        Self::new(data, tail, full, bytes.len())
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self> {
        let n = bytes
            .len()
            .checked_next_multiple_of(PAGE)
            .ok_or_else(|| io::Error::other("ROM too large"))?;
        Self::new(Some(Section::copy(bytes, n)?), None, n, bytes.len())
    }

    fn new(data: Option<Section>, tail: Option<Section>, full: usize, size: usize) -> Result<Self> {
        let n = size.next_multiple_of(PAGE);
        ensure!(
            n > 0 && n <= isize::MAX as usize,
            "invalid ROM length"
        );
        let mut view = Arena::new(n, false)?;
        if let Some(s) = &data {
            view.map(0, full, s, 0)?;
        }
        if let Some(s) = &tail {
            view.map(full, PAGE, s, 0)?;
        }
        Ok(Self(Arc::new(Image {
            view,
            data,
            tail,
            full,
            size,
        })))
    }

    pub fn size(&self) -> usize {
        self.0.size
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        // SAFETY: the full view was initialized above. Only the guest's
        // separate aliases change during mapping and unmapping.
        unsafe {
            std::slice::from_raw_parts(self.0.view.base(), self.size().next_multiple_of(PAGE))
        }
    }

    pub(crate) fn map(
        &self,
        arena: &mut Arena,
        at: usize,
        offset: usize,
        len: usize,
    ) -> io::Result<()> {
        let n = len.min(self.0.full.saturating_sub(offset));
        if n > 0 {
            arena.map(at, n, self.0.data.as_ref().unwrap(), offset)?;
        }
        if n < len {
            if let Err(e) = arena.map(at + n, PAGE, self.0.tail.as_ref().unwrap(), 0) {
                if n > 0 {
                    arena.unmap(at, n)?;
                }
                return Err(e);
            }
        }
        Ok(())
    }

    pub(crate) fn unmap(
        &self,
        arena: &mut Arena,
        at: usize,
        offset: usize,
        len: usize,
    ) -> io::Result<()> {
        let n = len.min(self.0.full.saturating_sub(offset));
        if n < len {
            arena.unmap(at + n, PAGE)?;
        }
        if n > 0 {
            arena.unmap(at, n)?;
        }
        Ok(())
    }
}
