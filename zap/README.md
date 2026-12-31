# Zap

Zap validates and compiles a wasm32 module before play. It uses `wasmparser` and its own machine code emitters, linker and runtime. Zeus 2 targets Windows and Linux on x86-64-v3, Linux on the Pi 5's Cortex-A76 and macOS on Apple silicon.

## Embedding

Use the workspace copy in `zap` as a path dependency. Use a release build for the compiler itself. The following host accepts a module with an imported memory and a `zeus.cpu` function. Adapt the import names and signatures to the guest.

```rust
use zap::{Engine, Instance, Linker, SharedMemory};

fn load(engine: &Engine, wasm: &[u8], cpu: u32) -> zap::Result<Instance<u32>> {
    let module = engine.compile(wasm)?;
    let mut linker = Linker::<u32>::new();
    if module.memory_import().is_some() {
        linker.memory(SharedMemory::for_type(module.memory_type().unwrap())?);
    }
    linker.func_wrap("zeus", "cpu", |caller, (): ()| Ok(*caller.data));
    linker.instantiate(&module, cpu)
}
```

Create one `Engine::new(Default::default())?` and keep its worker pool alive. Call `instance.call::<_, ()>("_start", ())?` for a WASI command module (the console itself calls `_initialize` and `main`). Instantiation runs the Wasm start section if present. The exported `_start` is a separate guest entry point. The [crate example](src/lib.rs) is tested with `cargo test`.

- `compile_with_progress` runs a callback on the calling thread after each batch. Return `false` to cancel. Call it from a loader thread if the main thread draws the loading screen. Use `CompileStats::body_bytes` for progress and `mb_per_sec()` for throughput.
- To run several guest CPUs, compile once, bind a clone of the same `SharedMemory` for the imported memory and instantiate once per CPU. Each instance owns its globals, tables, stack and host state. Coordinate any repeated guest initialization in the host.
- `Module::imports`, `memory_import`, `exports` and `export_type` describe the guest. Use `Linker::func` and `Instance::call_values` for dynamic signatures. The typed API accepts numeric and v128 scalars, tuples of up to nine values, and `()`. Host calls can access application state and checked memory through `Caller`.
- The console host lives in [runtime](../runtime/src/lib.rs). The [SDK](../sdk/README.md) describes cartridge entry points.

## Compilation and storage

Functions are validated while lowering to machine instructions. The compiler reuses parser allocations, keeps frequently used locals in registers and the values between an instruction and its use in scratch registers, folds integer constants and fuses integer and float comparisons with the branch or `select` that follows. The memory's address stays in a register, and a `br_table` of four or more targets jumps through a table. It emits scalar arithmetic, SIMD and atomic data operations inline, using the host CPU's available instructions. Bulk operations, allocation, thread waits, notifications and exceptions use dedicated runtime routines. A call of a function known by its number is a branch to it, whose distance is written once every function has its place. Indirect calls and exports use an indexed array of resolved addresses, and so does every call of a module whose code is too large for a branch to reach, which is compiled a second time for it.

Windows x64 can keep five integer locals in registers, Linux x64 four and AArch64 eight. On x64, XMM2 through XMM5 hold pending results and XMM6 through XMM15 can hold locals. Windows callees preserve the latter. Linux callers spill them across calls, so the compiler weighs their uses against the cost of those spills.

For loops in bodies of up to 1,024 Wasm bytes, Zap can count local uses by loop depth to choose integer locals. Windows x64 also reuses those counts when more than ten floating-point or vector locals compete for the preserved XMM registers.

For bodies from 1,025 through 4,096 bytes, Windows x64 considers loop depth for integer locals when Zap detects a likely loop and more candidates than registers. It keeps the leading candidate from its byte counts and ranks the others by loop depth. Larger bodies keep the byte counts for integer locals.

Zap uses spare preserved registers to keep up to one integer and one floating-point constant across loop iterations. It considers the first four candidates of each kind, weighted by loop depth. Only bodies of at most 1,024 bytes get a new scan for constants alone. AArch64 can also encode repeated bit masks directly and combine a wrapping integer multiply with the following add or subtract. Floating-point multiply and add retain separate rounding.

When an equality or inequality comparison feeds a same-width floating-point `select`, Zap can use the comparison directly. AArch64 uses `FCSEL`. On x64 with AVX, the comparison mask can feed a blend that writes the selected bits to the destination register. For unsigned 32-bit division and remainder by a constant, x64 uses shifts and masks for powers of two and a 64-bit reciprocal product for other nonzero divisors.

`memory.copy` and `memory.fill` pass all three operands in native argument registers. A constant length can go straight into the last argument register. The helpers check the ranges before writing and use aligned 64-bit atomic loads and stores for whole words and masked atomic updates at partial edges. After aligning the destination, a forward copy selects a loop for the source's byte offset. Two adjacent source words supply a misaligned result, and the second word carries over to the next result. Overlapping copies that move bytes up run backwards.

Workers compile independent groups of functions. One writer copies the previous group into its final memory location in Wasm order while the next group compiles. Output is deterministic across worker counts. `Config::threads` defaults to the physical core count. `working_bytes` defaults to 192 MiB and guides batching and maximum function size. It is a scheduling budget. The input, native image, module metadata, individual large code expansions and runtime memory require additional space.

- **Program lifetime.** `compile` creates a private anonymous mapping and returns a ready-to-link module. The compiler reserves virtual space for 32-bit code offsets and commits only the pages it fills. The host removes write access before sharing the module. Dropping the last reference releases the mapping.

  Hardened macOS playback uses one [allowlisted JIT callback](https://developer.apple.com/documentation/apple-silicon/porting-just-in-time-compilers-to-apple-silicon) per process. The callback copies a read-only staging image into a single Apple silicon JIT allocation. The executable margins contain zero-filled UDF instructions. See the [macOS isolation model](../SECURITY.md#macos-27-on-apple-silicon).
- **Cross-compilation.** Set `Config::target` to `Target::Aarch64Linux`, `Aarch64Macos`, `X64Linux` or `X64Windows`. A foreign image is readable for inspection but cannot be instantiated. `Module::code_range` maps a Wasm function index, including imports, into `native_code()`.

## Current limits

Zeus 2 supports a single wasm32 linear memory of up to 65,536 pages (4 GiB), threads, shared memory, numeric types, multi-value functions, 32-bit funcref tables, bulk operations, standard and relaxed SIMD, and exception tags with `try_table`. Imports are functions and memory. Native code uses 32-bit offsets. The per-instance value stack defaults to 16 MiB.

Components, GC, tail calls, multiple memories and references crossing the host API are outside this profile. Zap is experimental and has not completed the full WebAssembly conformance suite or a sandbox security review. Zeus 2 keeps game execution in a separate, restricted process.

## Development

Run from the Zeus workspace root.

```sh
cargo test -p zap --locked --release
cargo clippy -p zap --locked --release --all-targets -- -D warnings
cargo test -p zeus-runtime --locked --release
```

The code generator keeps values in registers by rules that only its own lowerings can break ([code.rs](src/code.rs) lists them). `Config::canary` checks them while the code runs and traps where one is broken: `ZAP_CANARY=1 cargo test -p zap --release` runs every test under it, and a player built with `--features canary` (`tools/build.py --canary`, never a release) compiles a cartridge under it when `ZEUS_ZAP_CANARY=1`. Checked code is about ten times slower, and nine times larger on x64 and thirty times on AArch64, where a large module then no longer fits the reach of a direct call.

To measure the generated code, `cargo run -p zap --release --example bench` builds the kernels in [bench/kernels](bench/kernels/src/lib.rs) for wasm32 and for the host, times both and compares their checksums. It needs the `wasm32-wasip1-threads` target. The [example](examples/bench.rs) lists the options for compile-only runs, other machines, native code dumps and a count of a module's instructions.

For paired timings, save the player and the `bench` example from each build. Build Chopper 2 with `CHOPPER_FIXED_QUALITY=standard sh zeus2/build.sh` in its repository and save that build's `main.wasm` before building other scenarios. On an idle Windows desktop or Pi 5, run the following from the Zeus root with Python 3.10 or later and `psutil` installed.

```sh
python3 tools/benchmark-zap.py --out results \
    --players old/zeus2 new/zeus2 --benches old/bench new/bench \
    --game chopper2-fixed-standard.zcart --physics chopper2-physics.zcart \
    --module main.wasm --kernels zap_kernels.wasm --native native
```

Use an empty output directory. Omit any workload flag to skip it. The runner alternates order over seven pairs of 30-second flights, five physics runs per build, eleven compilation pairs and five kernel pairs. It estimates rank 1 CPU time per fresh picture from OS thread counters over the measured interval. Windows also reports thread cycles per picture as a cross-check. The logs and player reports accompany `summary.json`.

Each ratio is the median of new time divided by old time within a pair. The overall time ratio gives equal weight to the 13-kernel geometric mean and windowed play, which combines p95 picture interval and render CPU time with a geometric mean. Lower is faster. Use `--copy` for the fallback display path or `--headless` for 900 fixed steps in a separate run.

Tests exercise native execution, host imports, traps, threads, tables,
exceptions, SIMD, cancellation and deterministic compilation. The game tests also
cover page faults, simultaneous VMs and resumed execution after a trap.
