use std::{
    collections::BTreeMap,
    fs::File,
    io,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    ptr,
};
use windows_sys::Win32::System::SystemServices::MEM_COALESCE_PLACEHOLDERS;
use windows_sys::Win32::{
    Foundation::INVALID_HANDLE_VALUE,
    System::{Memory::*, Threading::GetCurrentProcess},
};

pub(super) struct Section(OwnedHandle);
impl Section {
    fn new(f: Option<&File>, size: usize) -> io::Result<Self> {
        let h = unsafe {
            CreateFileMappingW(
                f.map_or(INVALID_HANDLE_VALUE, |f| f.as_raw_handle()),
                ptr::null(),
                if f.is_some() {
                    PAGE_READONLY
                } else {
                    PAGE_READWRITE
                },
                (size >> 32) as u32,
                size as u32,
                ptr::null(),
            )
        };
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(unsafe { OwnedHandle::from_raw_handle(h) }))
    }
    pub fn file(f: &File) -> io::Result<Self> {
        Self::new(Some(f), 0)
    }
    pub fn copy(bytes: &[u8], size: usize) -> io::Result<Self> {
        let section = Self::new(None, size)?;
        // Only this temporary view is writable. It is never in guest space.
        unsafe {
            let view = MapViewOfFile(section.0.as_raw_handle(), FILE_MAP_WRITE, 0, 0, size);
            if view.Value.is_null() {
                return Err(io::Error::last_os_error());
            }
            ptr::copy_nonoverlapping(bytes.as_ptr(), view.Value.cast(), bytes.len());
            if UnmapViewOfFile(view) == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(section)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Part {
    Hole,
    Ram,
    View,
}

/// The OS requires each replacement to exactly equal one placeholder.
/// Remember every split so rollback and Drop never release unrelated VA.
pub(crate) struct Arena {
    base: *mut u8,
    parts: BTreeMap<usize, (usize, Part)>,
}
// SAFETY: the base is stable, changes require exclusive access. No view
// can be made writable by a guest or released outside this arena.
unsafe impl Send for Arena {}
unsafe impl Sync for Arena {}

impl Arena {
    pub fn new(len: usize, _sparse: bool) -> anyhow::Result<Self> {
        let base = unsafe {
            VirtualAlloc2(
                GetCurrentProcess(),
                ptr::null(),
                len,
                MEM_RESERVE | MEM_RESERVE_PLACEHOLDER,
                PAGE_NOACCESS,
                ptr::null_mut(),
                0,
            )
        };
        if base.is_null() {
            return Err(io::Error::last_os_error().into());
        }
        Ok(Self {
            base: base.cast(),
            parts: BTreeMap::from([(0, (len, Part::Hole))]),
        })
    }
    pub fn base(&self) -> *mut u8 {
        self.base
    }
    fn split(&mut self, at: usize) -> io::Result<()> {
        let (&start, &(end, kind)) = self.parts.range(..=at).next_back().unwrap();
        if at == start || at == end {
            return Ok(());
        }
        if at > end || kind != Part::Hole {
            return Err(io::Error::other("cannot split an occupied address range"));
        }
        if unsafe {
            VirtualFree(
                self.base.add(start).cast(),
                at - start,
                MEM_RELEASE | MEM_PRESERVE_PLACEHOLDER,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        self.parts.insert(start, (at, Part::Hole));
        self.parts.insert(at, (end, Part::Hole));
        Ok(())
    }
    fn prepare(&mut self, at: usize, n: usize) -> io::Result<()> {
        self.split(at)?;
        self.split(at + n)?;
        // A released view or failed map may have left multiple holes.
        let (end, kind) = self.parts[&at];
        if kind != Part::Hole || end > at + n {
            return Err(io::Error::other("address range is occupied"));
        }
        if end != at + n {
            if self
                .parts
                .range(at..at + n)
                .any(|(_, (_, k))| *k != Part::Hole)
            {
                return Err(io::Error::other("address range is occupied"));
            }
            if unsafe {
                VirtualFree(
                    self.base.add(at).cast(),
                    n,
                    MEM_RELEASE | MEM_COALESCE_PLACEHOLDERS,
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
            let mut next = end;
            while next < at + n {
                next = self.parts.remove(&next).unwrap().0;
            }
            self.parts.insert(at, (at + n, Part::Hole));
        }
        Ok(())
    }
    pub fn grow(&mut self, at: usize, n: usize, lazy: bool) -> io::Result<()> {
        self.prepare(at, n)?;
        let flags = MEM_RESERVE | MEM_REPLACE_PLACEHOLDER | if lazy { 0 } else { MEM_COMMIT };
        let p = unsafe {
            VirtualAlloc2(
                GetCurrentProcess(),
                self.base.add(at).cast(),
                n,
                flags,
                PAGE_READWRITE,
                ptr::null_mut(),
                0,
            )
        };
        if p.is_null() {
            return Err(io::Error::last_os_error());
        }
        self.parts.insert(at, (at + n, Part::Ram));
        Ok(())
    }
    pub(super) fn map(
        &mut self,
        at: usize,
        n: usize,
        file: &Section,
        offset: usize,
    ) -> io::Result<()> {
        self.prepare(at, n)?;
        let view = unsafe {
            MapViewOfFile3(
                file.0.as_raw_handle(),
                GetCurrentProcess(),
                self.base.add(at).cast(),
                offset as u64,
                n,
                MEM_REPLACE_PLACEHOLDER,
                PAGE_READONLY,
                ptr::null_mut(),
                0,
            )
        };
        if view.Value.is_null() {
            return Err(io::Error::last_os_error());
        }
        self.parts.insert(at, (at + n, Part::View));
        Ok(())
    }
    pub(super) fn unmap(&mut self, at: usize, n: usize) -> io::Result<()> {
        // A window crossing the padded last page has two OS views. A
        // retry after an OS error may have already released the tail.
        match self.parts.get(&at) {
            Some(&(end, Part::Hole)) if end == at + n => return Ok(()),
            Some(&(end, Part::View)) if end == at + n => {}
            _ => return Err(io::Error::other("invalid ROM view")),
        }
        if unsafe {
            UnmapViewOfFile2(
                GetCurrentProcess(),
                MEMORY_MAPPED_VIEW_ADDRESS {
                    Value: self.base.add(at).cast(),
                },
                MEM_PRESERVE_PLACEHOLDER,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        self.parts.insert(at, (at + n, Part::Hole));
        Ok(())
    }
}

impl Drop for Arena {
    fn drop(&mut self) {
        for (&start, &(_, kind)) in &self.parts {
            // SAFETY: each entry describes an entire live OS allocation.
            unsafe {
                let p = self.base.add(start).cast();
                if kind == Part::View {
                    UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: p });
                } else {
                    VirtualFree(p, 0, MEM_RELEASE);
                }
            }
        }
    }
}
