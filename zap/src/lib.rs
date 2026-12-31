//! Eager native WebAssembly compilation for games.
//!
//! Compile once, then link any number of independent instances to a shared memory.
//! Zap validates Wasm and builds a private native image in memory.
//!
//! ```
//! use zap::{Engine, Linker};
//! # fn main() -> zap::Result<()> {
//! let wasm = wat::parse_str(r#"(module
//!   (import "zeus" "cpu" (func $cpu (result i32)))
//!   (func (export "score") (param i32) (result i32)
//!       local.get 0 call $cpu i32.add))"#)?;
//! let engine = Engine::new(Default::default())?;
//! let module = engine.compile(&wasm)?;
//! let mut linker = Linker::<i32>::new();
//! linker.func_wrap("zeus", "cpu", |caller, (): ()| Ok(*caller.data));
//! let mut game = linker.instantiate(&module, 2)?;
//! assert_eq!(game.call::<_, i32>("score", 40)?, 42);
//! # Ok(())
//! # }
//! ```
#![deny(unsafe_op_in_unsafe_fn)]
#[cfg(not(all(
    target_pointer_width = "64",
    target_endian = "little",
    any(
        all(target_arch = "aarch64", any(target_os = "linux", target_os = "macos")),
        all(target_arch = "x86_64", any(windows, target_os = "linux"))
    )
)))]
compile_error!("Zap supports Linux on x86-64 and AArch64, macOS on Apple silicon, and Windows on x86-64");

mod artifact;
mod code;
mod compile;
mod exceptions;
mod fault;
mod helpers;
mod memory;
mod intake;
mod meta;
#[cfg(test)]
mod native_tests;
mod reservation;
mod rom;
mod runtime;
#[cfg(test)]
mod simd;

pub use anyhow::{Error, Result};
pub use artifact::{Module, features};
pub use intake::limits;
pub use memory::{Budget, SharedMemory};
pub use rom::Rom;
pub use runtime::{Caller, Cancellation, Event, Instance, Linker, Scalar, SourceTrace, Value, WasmValues};
use std::time::Duration;
pub use wasmparser::{ExternalKind, FuncType, MemoryType, ValType};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Target {
    X64Windows = 1,
    X64Linux = 2,
    Aarch64Linux = 3,
    Aarch64Macos = 4,
}
impl Target {
    pub const fn is_aarch64(self) -> bool {
        matches!(self, Self::Aarch64Linux | Self::Aarch64Macos)
    }
    pub const fn host() -> Self {
        if cfg!(target_os = "macos") {
            Self::Aarch64Macos
        } else if cfg!(target_arch = "aarch64") {
            Self::Aarch64Linux
        } else if cfg!(windows) {
            Self::X64Windows
        } else {
            Self::X64Linux
        }
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    pub target: Target,
    /// Deterministic scheduling and debugging use separate images.
    pub metered: bool,
    /// Poll the linker's cancellation flag at function and loop entries.
    pub interruptible: bool,
    pub debug: bool,
    /// Use virtual memory faults for scalar and vector wasm32 accesses.
    pub guard_pages: bool,
    /// Record all native memory accesses for first-touch commit.
    pub sparse: bool,
    /// Enable checked reads from the memory's read-only extension.
    pub rom: bool,
    pub unguarded: bool,
    pub address_map: bool,
    /// A call of a function known by its number is a branch to it. Off,
    /// it goes by way of the table of function addresses, as every call
    /// of a module does whose code is too large for a branch to reach.
    pub direct_calls: bool,
    /// For tests: check after every instruction that the registers that
    /// hold waiting values, and the address kept for a local, are as the
    /// compiler takes them to be, and trap if one is not. A cartridge is
    /// compiled with it only by a player built with the `canary` feature.
    pub canary: bool,
    /// Upper bound on compiler workers.
    pub threads: usize,
    /// Budget for in-flight compiler batches, excluding the input and native image.
    pub working_bytes: usize,
    /// Size of the virtual value stack per instance.
    pub stack_bytes: usize,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            target: Target::host(),
            metered: false,
            interruptible: false,
            debug: false,
            guard_pages: true,
            sparse: false,
            rom: false,
            unguarded: false,
            address_map: false,
            direct_calls: true,
            canary: false,
            threads: num_cpus::get_physical().max(1),
            working_bytes: 192 << 20,
            stack_bytes: 16 << 20,
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct CompileStats {
    /// Full input size including custom sections.
    pub wasm_bytes: u64,
    /// Sum of function body sizes including declared locals, excluding size prefixes.
    pub body_bytes: u64,
    pub code_bytes: u64,
    pub functions: usize,
    pub total_functions: usize,
    pub workers: usize,
    pub elapsed: Duration,
    pub batches: usize,
}
impl CompileStats {
    /// Decimal megabytes of Wasm function bodies per second.
    pub fn mb_per_sec(&self) -> f64 {
        self.body_bytes as f64 / 1e6 / self.elapsed.as_secs_f64().max(1e-9)
    }
}

pub struct Engine {
    config: Config,
    cpu: code::Cpu,
    pool: rayon::ThreadPool,
}
impl Engine {
    /// Production entry point. Test-only configurations must never enter the player.
    pub fn for_cartridge(config: Config) -> Result<Self> {
        anyhow::ensure!(
            config.target == Target::host() && config.guard_pages && !config.unguarded
                && !config.debug && !config.rom && !config.metered && !config.address_map
                && (cfg!(feature = "canary") || !config.canary),
            "invalid cartridge compilation profile"
        );
        Self::build(config)
    }

    /// For tests and tools. `ZAP_CANARY=1` in the environment turns
    /// `Config::canary` on here, so that a whole test run is checked.
    pub fn new(mut config: Config) -> Result<Self> {
        config.canary |= std::env::var_os("ZAP_CANARY").is_some_and(|v| v == "1");
        Self::build(config)
    }
    fn build(config: Config) -> Result<Self> {
        anyhow::ensure!(
            config.threads > 0 && config.working_bytes >= 4 << 20,
            "invalid compiler budget"
        );
        anyhow::ensure!(
            (4096..=1usize << 30).contains(&config.stack_bytes),
            "invalid stack size"
        );
        let workers = config.threads.min(config.working_bytes / (4 << 20));
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(workers)
            .build()?;
        Ok(Self {
            cpu: code::Cpu::detect(config.target),
            config,
            pool,
        })
    }
    pub fn config(&self) -> &Config {
        &self.config
    }
}
