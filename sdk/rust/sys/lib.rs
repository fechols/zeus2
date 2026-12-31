//! Generated Wasm C ABI. Prefer the safe zeus crate.
#![allow(
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals,
    improper_ctypes
)]
#[cfg(target_pointer_width = "32")]
include!("bindings.rs");
#[cfg(target_pointer_width = "64")]
include!("bindings64.rs");

// The support library supplies the WASM import names from turbo.h.
unsafe extern "C" {
    #[link_name = "zeus_rank"]
    pub fn turboRank() -> u32;
    #[link_name = "zeus_ranks"]
    pub fn turboCount() -> u32;
    #[link_name = "zeus_frame_rank"]
    pub fn turboSetFrameRank(rank: u32) -> i32;
    #[link_name = "zeus_message"]
    pub fn zeus_turbo(
        op: u32,
        peer: u32,
        port: u32,
        data: *mut core::ffi::c_void,
        len: u32,
        status: *mut core::ffi::c_void,
    ) -> i32;
}
