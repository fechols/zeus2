//! Windows x64 unwind records for Code::begin. Each function pushes
//! zero, one or two pairs from r12..r15, then rbx, rbp, rsi and optionally rdi. It takes
//! 48 bytes for shadow space and the caller's module offset. One that
//! keeps float locals in xmm6 and up takes 16 more for each, and saves
//! them above the first 48. Saving rdi adds eight bytes of padding.
const STRIDE: usize = 64;
/// A function saves at most xmm6..xmm15.
const XMMS: usize = 10;
pub const SIZE: usize = 4 * (XMMS + 1) * STRIDE;

/// One record per integer save layout and XMM count. Layout 3 adds rdi.
pub fn templates() -> [u8; SIZE] {
    let mut bytes = [0; SIZE];
    for (n, info) in bytes.chunks_mut(STRIDE).enumerate() {
        let (pairs, xmms) = (n / (XMMS + 1), (n % (XMMS + 1)) as u8);
        let pushes = 2 * pairs.min(2) as u8;
        let rdi = u8::from(pairs == 3);
        // Where the push of rsi ends, then `sub rsp` (four bytes, or seven
        // with a 32-bit size), then each nine-byte movaps.
        let pushed = 2 * pushes + 3;
        let taken = pushed + rdi + if xmms == 0 { 4 } else { 7 };
        // The instructions in reverse order, each by the offset it ends at.
        let mut codes = Vec::new();
        for i in (0..xmms).rev() {
            // UWOP_SAVE_XMM128, and the offset from rsp in units of 16.
            codes.extend([taken + 9 * (i + 1), 0x08 | (6 + i) << 4, 3 + i, 0])
        }
        if xmms == 0 {
            codes.extend([taken, 0x52 + (rdi << 4)])
        } else {
            // UWOP_ALLOC_LARGE, and the size in units of 8.
            codes.extend([taken, 0x01, 6 + rdi + 2 * xmms, 0])
        }
        if rdi != 0 {
            codes.extend([pushed + 1, 0x70])
        }
        codes.extend([pushed, 0x60, pushed - 1, 0x50, pushed - 2, 0x30]);
        for r in (0..pushes).rev() {
            codes.extend([2 * (r + 1), (12 + r) << 4])
        }
        // UNWIND_INFO version 1, no handlers, no frame register.
        info[..4].copy_from_slice(&[1, taken + 9 * xmms, (codes.len() / 2) as u8, 0]);
        info[4..4 + codes.len()].copy_from_slice(&codes);
    }
    bytes
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub use windows::Table;

#[cfg(all(windows, target_arch = "x86_64"))]
mod windows {
    use super::{STRIDE, XMMS};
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
                let rest = bytes[pairs * 4..]
                    .strip_prefix(&[0x53, 0x55, 0x56])
                    .ok_or_else(|| anyhow::anyhow!("unknown x64 prologue"))?;
                let (rest, layout, frame) = if pairs == 2 && rest.starts_with(&[0x57]) {
                    (&rest[1..], 3, 56)
                } else {
                    (rest, pairs, 48)
                };
                let xmms = if rest.starts_with(&[0x48, 0x83, 0xec, frame as u8]) {
                    0
                } else {
                    let size = rest
                        .strip_prefix(&[0x48, 0x81, 0xec])
                        .and_then(|b| b.first_chunk::<4>())
                        .map_or(0, |b| u32::from_le_bytes(*b) as usize);
                    ensure!(
                        (frame + 16..=frame + 16 * XMMS).contains(&size)
                            && (size - frame).is_multiple_of(16),
                        "unknown x64 prologue"
                    );
                    (size - frame) / 16
                };
                let mut e = Entry {
                    BeginAddress: start,
                    EndAddress: end,
                    ..Default::default()
                };
                e.Anonymous.UnwindInfoAddress = (base + (layout * (XMMS + 1) + xmms) * STRIDE) as u32;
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
