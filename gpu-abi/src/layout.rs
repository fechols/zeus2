//! What the header's own description leaves out, in one kind of cartridge.

use super::{Ptr, Size};
use crate::Plain;

/// `WGPUStringView`: `length` bytes at `data`, or a C string if `length`
/// is [`STRLEN`]; no string at all if `data` is 0 with that length.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct StringView {
    pub data: Ptr,
    pub length: Size,
}
unsafe impl Plain for StringView {}
impl StringView {
    /// `WGPU_STRING_VIEW_INIT`: no string.
    pub const INIT: Self = Self { data: 0, length: STRLEN };
}

/// `WGPU_STRLEN`: a cartridge's `SIZE_MAX`.
pub const STRLEN: Size = Size::MAX;

/// `WGPUChainedStruct`: what an extension structure begins with.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ChainedStruct {
    pub next: Ptr,
    pub s_type: u32,
}
unsafe impl Plain for ChainedStruct {}

/// `WGPU...CallbackInfo` of a callback with a mode (all but one).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct CallbackInfo {
    pub next_in_chain: Ptr,
    pub mode: u32,
    pub callback: Ptr,
    pub userdata1: Ptr,
    pub userdata2: Ptr,
}
unsafe impl Plain for CallbackInfo {}
impl CallbackInfo {
    /// The header's initialiser of every such structure: no callback.
    pub const INIT: Self = Self { next_in_chain: 0, mode: 0, callback: 0, userdata1: 0, userdata2: 0 };
}

/// `WGPUUncapturedErrorCallbackInfo`: a callback with no mode.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ImmediateCallbackInfo {
    pub next_in_chain: Ptr,
    pub callback: Ptr,
    pub userdata1: Ptr,
    pub userdata2: Ptr,
}
unsafe impl Plain for ImmediateCallbackInfo {}
impl ImmediateCallbackInfo {
    /// `WGPU_UNCAPTURED_ERROR_CALLBACK_INFO_INIT`: no callback.
    pub const INIT: Self = Self { next_in_chain: 0, callback: 0, userdata1: 0, userdata2: 0 };
}

