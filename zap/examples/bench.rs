//! Measure the code Zap generates.
//!
//! ```sh
//! cargo run -p zap --release --example bench
//! cargo run -p zap --release --example bench -- --compile game/main.wasm
//! ```
//!
//! The first builds the kernels in `zap/bench/kernels` for wasm32 and for
//! the host, runs both and compares time and checksums. On a machine with
//! no Rust toolchain pass the two files built elsewhere:
//! `bench --wasm zap_kernels.wasm --native ./native`. `--no-native` leaves
//! the host's build out. `--interruptible` compiles as a Turbo cartridge
//! is compiled, `--canary` with the checks of `Config::canary`, and
//! `--table-calls` with every call by way of the function table.
//! `--json FILE` also writes the table. Any other argument is
//! the name of a kernel to run, and with none all run. `--dump FILE` with
//! one name writes that kernel's native code instead of running it, and
//! `--target aarch64-linux` (or `x64-linux`, `x64-windows`) before it
//! writes the code for another machine than this one.
//!
//! `--compile FILE` only compiles a module, five times, and reports how
//! fast and how much native code came of it. With `--dump FILE` it writes
//! all of that code instead, and beside it a `.map` of where each function's
//! is (its number, offset and length). `--census FILE` counts a module's
//! instructions by kind, and what follows each float comparison.
use anyhow::{Context, Result, bail, ensure};
use std::{
    fmt::Write as _,
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};
use zap::{Config, Engine, Linker, SharedMemory};

const WASM_TARGET: &str = "wasm32-wasip1-threads";
const RUNS: usize = 5;

struct Row {
    name: String,
    work: u32,
    zap_ns: u128,
    native_ns: Option<u128>,
}

fn main() -> Result<()> {
    let mut wasm = None;
    let mut native = None;
    let mut use_native = true;
    let mut json = None;
    let mut compile = None;
    let mut census_of = None;
    let mut only = Vec::new();
    let mut dump = None;
    let mut config = Config::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut path = || args.next().map(PathBuf::from).with_context(|| format!("{arg} needs a file"));
        match arg.as_str() {
            "--wasm" => wasm = Some(path()?),
            "--native" => native = Some(path()?),
            "--json" => json = Some(path()?),
            "--compile" => compile = Some(path()?),
            "--census" => census_of = Some(path()?),
            "--dump" => dump = Some(path()?),
            "--no-native" => use_native = false,
            "--interruptible" => config.interruptible = true,
            "--canary" => config.canary = true,
            "--table-calls" => config.direct_calls = false,
            "--target" => {
                config.target = match args.next().as_deref() {
                    Some("aarch64-macos") => zap::Target::Aarch64Macos,
                    Some("aarch64-linux") => zap::Target::Aarch64Linux,
                    Some("x64-linux") => zap::Target::X64Linux,
                    Some("x64-windows") => zap::Target::X64Windows,
                    _ => bail!("--target is aarch64-macos, aarch64-linux, x64-linux or x64-windows"),
                }
            }
            name if !name.starts_with('-') => only.push(arg),
            _ => bail!("unknown option {arg}"),
        }
    }
    if let Some(file) = census_of {
        return census(&file);
    }
    let engine = Engine::new(config)?;
    pin();
    if let Some(file) = compile {
        return compile_only(&engine, &file, dump.as_deref());
    }

    let kernels = Path::new(env!("CARGO_MANIFEST_DIR")).join("bench/kernels");
    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/kernels");
    let wasm = match wasm {
        Some(file) => file,
        None => {
            cargo(&kernels, &target, &["rustc", "--lib", "--target", WASM_TARGET, "--crate-type", "cdylib"])?;
            target.join(WASM_TARGET).join("release/zap_kernels.wasm")
        }
    };
    let native = match native {
        Some(file) => Some(file),
        None if use_native => {
            cargo(&kernels, &target, &["build", "--bin", "native"])?;
            Some(target.join("release").join(format!("native{}", std::env::consts::EXE_SUFFIX)))
        }
        None => None,
    };

    let bytes = std::fs::read(&wasm).with_context(|| format!("reading {}", wasm.display()))?;
    let module = engine.compile(&bytes)?;
    let stats = module.stats().clone();
    if let Some(file) = dump {
        // For a disassembler: `llvm-objdump -D -b binary -m i386:x86-64`.
        ensure!(only.len() == 1, "--dump needs the name of one kernel");
        let index = module
            .exports()
            .find(|(n, k, _)| *n == only[0] && *k == zap::ExternalKind::Func)
            .with_context(|| format!("no kernel is named {}", only[0]))?
            .2;
        let range = module.code_range(index).context("no code for that function")?;
        return std::fs::write(&file, &module.native_code()[range]).with_context(|| format!("writing {}", file.display()));
    }
    let mut linker = Linker::<()>::new();
    if module.memory_import().is_some() {
        linker.memory(SharedMemory::for_type(module.memory_type().context("no memory type")?)?);
    }
    let mut instance = linker.instantiate(&module, ())?;
    if module.export_type("_initialize").is_some() {
        instance.call::<_, ()>("_initialize", ())?;
    }

    let mut rows = Vec::new();
    let mut sums = Vec::new();
    for i in 0.. {
        let at = instance.call::<u32, u64>("kernel_name", i)?;
        if at == 0 {
            break;
        }
        let mut name = vec![0; (at >> 32) as usize];
        instance.memory().read(at & 0xffff_ffff, &mut name)?;
        let name = String::from_utf8(name)?;
        if !only.is_empty() && !only.contains(&name) {
            continue;
        }
        let work = instance.call::<u32, u32>("kernel_work", i)?;
        let mut best = u128::MAX;
        let mut sum = 0;
        for _ in 0..RUNS {
            let start = Instant::now();
            sum = instance.call::<u32, u64>(&name, work)?;
            best = best.min(start.elapsed().as_nanos());
        }
        eprintln!("{name}: {:.1} ms", best as f64 / 1e6);
        rows.push(Row { name, work, zap_ns: best, native_ns: None });
        sums.push(sum);
    }
    ensure!(!rows.is_empty(), "no kernel has that name");

    if let Some(native) = native {
        let out = Command::new(&native)
            .args(&only)
            .output()
            .with_context(|| format!("running {}", native.display()))?;
        ensure!(out.status.success(), "{} failed", native.display());
        for line in String::from_utf8(out.stdout)?.lines() {
            let [name, work, ns, sum] = line.split(' ').collect::<Vec<_>>()[..] else {
                bail!("unexpected line from the native kernels: {line}")
            };
            let i = rows.iter().position(|r| r.name == name).with_context(|| format!("unknown kernel {name}"))?;
            ensure!(rows[i].work == work.parse::<u32>()?, "{name}: the two builds differ in their work counts");
            ensure!(
                sums[i] == sum.parse::<u64>()?,
                "{name}: Zap's code returned {} and the host's {sum}",
                sums[i]
            );
            rows[i].native_ns = Some(ns.parse()?);
        }
        ensure!(rows.iter().all(|r| r.native_ns.is_some()), "the native kernels left some out");
    }

    println!("{:<8} {:>10} {:>10} {:>7}", "kernel", "zap ms", "native ms", "ratio");
    let mut log_ratio = 0.0;
    for r in &rows {
        match r.native_ns {
            Some(n) => {
                let ratio = r.zap_ns as f64 / n as f64;
                log_ratio += ratio.ln();
                println!("{:<8} {:>10.2} {:>10.2} {:>7.2}", r.name, r.zap_ns as f64 / 1e6, n as f64 / 1e6, ratio)
            }
            None => println!("{:<8} {:>10.2}", r.name, r.zap_ns as f64 / 1e6),
        }
    }
    let mean = rows[0].native_ns.map(|_| (log_ratio / rows.len() as f64).exp());
    if let Some(mean) = mean {
        println!("{:<8} {:>10} {:>10} {:>7.2}", "geomean", "", "", mean);
    }
    println!(
        "module: {} bytes of function bodies, {} bytes of native code ({:.2}x)",
        stats.body_bytes,
        stats.code_bytes,
        stats.code_bytes as f64 / stats.body_bytes.max(1) as f64
    );

    if let Some(file) = json {
        let mut text = String::from("{\n  \"kernels\": {\n");
        for (i, r) in rows.iter().enumerate() {
            let native = r.native_ns.map_or("null".into(), |n| n.to_string());
            let comma = if i + 1 < rows.len() { "," } else { "" };
            writeln!(text, "    \"{}\": {{\"work\": {}, \"zap_ns\": {}, \"native_ns\": {native}}}{comma}", r.name, r.work, r.zap_ns)?;
        }
        writeln!(text, "  }},\n  \"geomean_ratio\": {},", mean.map_or("null".into(), |m| format!("{m:.4}")))?;
        writeln!(text, "  \"body_bytes\": {},\n  \"code_bytes\": {}\n}}", stats.body_bytes, stats.code_bytes)?;
        std::fs::write(&file, text).with_context(|| format!("writing {}", file.display()))?;
    }
    Ok(())
}

/// Keep the measuring thread on the processor it is on: one that moves
/// between cores of different speed gives two answers for the same code.
fn pin() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Threading::*;
        SetThreadAffinityMask(GetCurrentThread(), 1 << GetCurrentProcessorNumber());
        SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }
    #[cfg(target_os = "linux")]
    unsafe {
        let mut set: libc::cpu_set_t = std::mem::zeroed();
        libc::CPU_SET(libc::sched_getcpu() as usize, &mut set);
        libc::sched_setaffinity(0, size_of::<libc::cpu_set_t>(), &set);
    }
}

fn cargo(package: &Path, target: &Path, args: &[&str]) -> Result<()> {
    let mut command = Command::new("cargo");
    command
        .args(&args[..1])
        .args(["--release", "--locked", "--target-dir"])
        .arg(target)
        .args(&args[1..])
        .current_dir(package)
        // The features a cartridge's own build turns on.
        .env("CARGO_TARGET_WASM32_WASIP1_THREADS_RUSTFLAGS", "-Ctarget-feature=+simd128");
    // Wasm has 128-bit SIMD. Give the host's build of the kernels no wider
    // on x86-64, so the ratio compares code generators and not AVX2's
    // vector width, which no compiler of this Wasm could use.
    if cfg!(target_arch = "x86_64") && !args.contains(&WASM_TARGET) {
        command.env("RUSTFLAGS", "-Ctarget-cpu=x86-64-v2");
    }
    let status = command.status().context("running cargo")?;
    ensure!(status.success(), "cargo {} failed", args[0]);
    Ok(())
}

fn compile_only(engine: &Engine, file: &Path, dump: Option<&Path>) -> Result<()> {
    let bytes = std::fs::read(file).with_context(|| format!("reading {}", file.display()))?;
    // (A module in the text format is taken too.)
    let bytes = wat::parse_bytes(&bytes)?.into_owned();
    if let Some(out) = dump {
        let module = engine.compile(&bytes)?;
        // Beside the code, where each function's is: a profile's addresses
        // can be given the functions' names by it.
        let map: String = (0..module.function_count() as u32)
            .filter_map(|i| module.code_range(i).map(|r| format!("{i} {} {}\n", r.start, r.len())))
            .collect();
        std::fs::write(out.with_extension("map"), map)?;
        return std::fs::write(out, module.native_code()).with_context(|| format!("writing {}", out.display()));
    }
    let mut best: Option<zap::CompileStats> = None;
    for _ in 0..RUNS {
        let stats = engine.compile(&bytes)?.stats().clone();
        if best.as_ref().is_none_or(|b| stats.elapsed < b.elapsed) {
            best = Some(stats)
        }
    }
    let s = best.unwrap();
    println!(
        "{}: {} functions, {} bytes of bodies, {} bytes of native code ({:.2}x)",
        file.display(),
        s.functions,
        s.body_bytes,
        s.code_bytes,
        s.code_bytes as f64 / s.body_bytes.max(1) as f64
    );
    println!(
        "compiled in {:.1} ms on {} workers: {:.0} MB/s",
        s.elapsed.as_secs_f64() * 1e3,
        s.workers,
        s.mb_per_sec()
    );
    Ok(())
}

/// What a module's code is made of: its instructions by name, most
/// frequent first, then what uses the result of a float comparison and
/// how many targets its `br_table`s have.
fn census(file: &Path) -> Result<()> {
    use std::collections::HashMap;
    use wasmparser::{Operator, Parser, Payload};
    let bytes = std::fs::read(file).with_context(|| format!("reading {}", file.display()))?;
    let mut names: HashMap<String, u64> = HashMap::new();
    let mut after: HashMap<String, u64> = HashMap::new();
    let mut tables = [0u64; 6];
    let mut total = 0u64;
    for payload in Parser::new(0).parse_all(&bytes) {
        let Payload::CodeSectionEntry(body) = payload? else { continue };
        let mut compare = false;
        for op in body.get_operators_reader()? {
            let op = op?;
            let text = format!("{op:?}");
            let name = text.split([' ', '{', '(']).next().unwrap_or_default().to_string();
            if compare {
                *after.entry(name.clone()).or_default() += 1;
            }
            compare = name.len() == 5 && (name.starts_with("F32") || name.starts_with("F64")) && !name.ends_with("Abs")
                && ["Eq", "Ne", "Lt", "Gt", "Le", "Ge"].iter().any(|c| name.ends_with(c));
            if let Operator::BrTable { targets } = &op {
                let n = targets.len();
                tables[match n {
                    0..=4 => 0,
                    5..=8 => 1,
                    9..=16 => 2,
                    17..=64 => 3,
                    65..=256 => 4,
                    _ => 5,
                }] += 1;
            }
            *names.entry(name).or_default() += 1;
            total += 1;
        }
    }
    let show = |title: &str, map: &HashMap<String, u64>, total: u64, limit: usize| {
        let mut rows: Vec<_> = map.iter().collect();
        rows.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        println!("{title}: {total}");
        for (name, n) in rows.into_iter().take(limit) {
            println!("  {name:<28} {n:>9} {:>6.2}%", *n as f64 * 100.0 / total.max(1) as f64)
        }
    };
    show("instructions", &names, total, usize::MAX);
    show("after a float comparison", &after, after.values().sum(), 16);
    println!("br_table targets: up to 4: {}, 8: {}, 16: {}, 64: {}, 256: {}, more: {}", tables[0], tables[1], tables[2], tables[3], tables[4], tables[5]);
    Ok(())
}
