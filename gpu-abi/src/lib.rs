//! `webgpu.h` as the console's GPU reads it from a cartridge's memory: the
//! functions' numbers, the enumerations, and every structure laid out as
//! the cartridge's compiler lays it out.
//!
//! Guests use little-endian ILP32 or LP64. No native addresses cross this boundary.
//!
//! `abi.rs` and `structs.rs` are generated from the header; what is here is
//! the little the header's own description leaves out.

#![no_std]
extern crate alloc;

use alloc::vec::Vec;

mod abi;
pub use abi::*;
pub mod spirv;

/// The structures as a wasm32 cartridge lays them out (ILP32): a pointer,
/// an object's handle and a `size_t` are 4 bytes.
// (The directory its `#[path]`s are in: one that exists, as Linux needs.)
#[path = "."]
pub mod abi32 {
    /// A pointer or an object's handle in a structure.
    pub type Ptr = u32;
    /// `size_t`.
    pub type Size = u32;
    #[path = "layout.rs"]
    mod layout;
    #[path = "structs.rs"]
    mod structs;
    pub use crate::abi::*;
    pub use layout::*;
    pub use structs::*;
}

/// The structures as a wasm64 cartridge lays them out (LP64): a pointer,
/// an object's handle and a `size_t` are 8 bytes.
// (The directory its `#[path]`s are in: one that exists, as Linux needs.)
#[path = "."]
pub mod abi64 {
    /// A pointer or an object's handle in a structure.
    pub type Ptr = u64;
    /// `size_t`.
    pub type Size = u64;
    #[path = "layout.rs"]
    mod layout;
    #[path = "structs.rs"]
    mod structs;
    pub use crate::abi::*;
    pub use layout::*;
    pub use structs::*;
}

/// A structure any bytes of its size are a value of (integers, floats and
/// structures of them), so it can be read from a cartridge's memory.
///
/// # Safety
/// Every bit pattern must be a valid value: no references, no `bool`, no
/// Rust enumerations.
pub unsafe trait Plain: Copy {
    /// The value in the first bytes of `bytes`, which must be enough.
    fn from_bytes(bytes: &[u8]) -> Self {
        assert!(bytes.len() >= size_of::<Self>());
        // SAFETY: there are enough bytes, and any bytes are a value.
        unsafe { core::ptr::read_unaligned(bytes.as_ptr().cast()) }
    }

    /// Its bytes, as a cartridge would read them.
    fn bytes(&self) -> Vec<u8> {
        // SAFETY: a plain value's bytes, padding included, are read as
        // bytes (padding is never looked at by a cartridge).
        unsafe { core::slice::from_raw_parts((self as *const Self).cast::<u8>(), size_of::<Self>()) }.to_vec()
    }
}

unsafe impl Plain for u8 {}
unsafe impl Plain for u16 {}
unsafe impl Plain for u32 {}
unsafe impl Plain for i32 {}
unsafe impl Plain for u64 {}
unsafe impl Plain for f32 {}
unsafe impl Plain for f64 {}

#[cfg(test)]
mod tests {
    use core::mem::offset_of;

    #[test]
    fn the_layout_is_a_wasm32_cartridges() {
        use crate::abi32::*;
        assert_eq!((size_of::<Ptr>(), size_of::<Size>(), STRLEN), (4, 4, u32::MAX));
        assert_eq!((size_of::<StringView>(), size_of::<ChainedStruct>(), size_of::<CallbackInfo>()), (8, 8, 20));
        // A pointer and a string (12 bytes), then 64 bits, aligned to 8.
        assert_eq!((size_of::<BufferDescriptor>(), offset_of!(BufferDescriptor, usage), offset_of!(BufferDescriptor, size)), (40, 16, 24));
        assert_eq!((size_of::<SurfaceTexture>(), offset_of!(SurfaceTexture, status)), (12, 8));
        assert_eq!(offset_of!(FragmentState, targets), 28);
    }
}
