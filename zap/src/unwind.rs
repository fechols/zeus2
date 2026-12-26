//! Windows x64 unwind records for Code::begin. Each function pushes
//! zero, one or two pairs from r12..r15, then rbx, rbp and 40 bytes
//! for shadow space and the caller's module offset.
const STRIDE: usize = 20;
pub const SIZE: usize = 3 * STRIDE;

pub fn templates() -> [u8; SIZE] {
    let mut bytes = [0; SIZE];
    for (pairs, info) in bytes.chunks_mut(STRIDE).enumerate() {
        let pushes = 2 * pairs as u8;
        let end = 2 * pushes + 6;
        // UNWIND_INFO version 1, no handlers, no frame register. The
        // instructions are recorded in reverse order by ending offset.
        info[..10].copy_from_slice(&[
            1,
            end,
            3 + pushes,
            0,
            end,
            0x42,
            end - 4,
            0x50,
            end - 5,
            0x30,
        ]);
        for (i, r) in (0..pushes).rev().enumerate() {
            info[10 + 2 * i] = 2 * (r + 1);
            info[11 + 2 * i] = (12 + r) << 4;
        }
    }
    bytes
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub use windows::Table;

#[cfg(all(windows, target_arch = "x86_64"))]
mod windows {
    use super::STRIDE;
    use anyhow::{Result, ensure};
    use windows_sys::Win32::System::Diagnostics::Debug::{
        IMAGE_RUNTIME_FUNCTION_ENTRY as Entry, RtlAddFunctionTable, RtlDeleteFunctionTable,
    };

    pub struct Table(Vec<Entry>);

    impl Table {
        pub fn register(code: &[u8], offsets: &[u32]) -> Result<Self> {
            let mut entries = Vec::with_capacity(offsets.len());
            let base = code.len().next_multiple_of(4);
            for (i, &start) in offsets.iter().enumerate() {
                let end = offsets.get(i + 1).copied().unwrap_or(code.len() as u32);
                let bytes = &code[start as usize..end as usize];
                let pairs = if bytes.starts_with(&[0x41, 0x54, 0x41, 0x55, 0x41, 0x56, 0x41, 0x57])
                {
                    2
                } else if bytes.starts_with(&[0x41, 0x54, 0x41, 0x55]) {
                    1
                } else {
                    0
                };
                ensure!(
                    bytes[pairs * 4..].starts_with(&[0x53, 0x55, 0x48, 0x83, 0xec, 40]),
                    "unknown x64 prologue"
                );
                let mut e = Entry {
                    BeginAddress: start,
                    EndAddress: end,
                    ..Default::default()
                };
                e.Anonymous.UnwindInfoAddress = (base + pairs * STRIDE) as u32;
                entries.push(e);
            }
            // SAFETY: the sorted table and the mapped templates stay at
            // stable addresses until the owning image is dropped.
            ensure!(
                unsafe {
                    RtlAddFunctionTable(
                        entries.as_ptr(),
                        entries.len() as u32,
                        code.as_ptr() as u64,
                    )
                },
                "failed to register Windows unwind data"
            );
            Ok(Self(entries))
        }
    }
    impl Drop for Table {
        fn drop(&mut self) {
            // SAFETY: registration succeeded, both allocations are still live.
            unsafe {
                RtlDeleteFunctionTable(self.0.as_ptr());
            }
        }
    }
}
