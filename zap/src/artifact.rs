use crate::{
    CompileStats, Engine, Target,
    compile::{Batch, Job},
    memory::PAGE,
    meta::Meta,
    reservation::{Reservation, Sealed},
};
use anyhow::{Context, Result, ensure};
use rayon::prelude::*;
use std::{sync::Arc, time::Instant};
use wasmparser::{
    ExternalKind, FuncType, MemoryType, Parser, Payload, ValidPayload, Validator, WasmFeatures,
};

pub(crate) struct Image {
    lines: Vec<(u32, u32)>,
    pub meta: Meta,
    pub sites: Vec<(u32, u32)>,
    // Unregister before unmapping the associated code and UNWIND_INFO.
    #[cfg(all(windows, target_arch = "x86_64"))]
    _unwind: Option<unwind::Table>,
    pub code: Reservation,
    /// Each function's address, by its number: what a call goes through.
    /// Read-only once the module is made, like the code itself.
    pub entries: Sealed<usize>,
    /// Each function's signature, for an indirect call's check: likewise.
    pub signatures: Sealed<u32>,
    pub target: Target,
    pub stack_bytes: usize,
    pub sparse: bool,
    pub stats: CompileStats,
}
#[derive(Clone)]
pub struct Module(pub(crate) Arc<Image>);
impl Module {
    /// The spans of this module's that are read-only for as long as it
    /// lives, each an address and a length: the two tables generated code
    /// calls and checks through, and its code. For tests of their protection.
    #[doc(hidden)]
    pub fn sealed(&self) -> Vec<(usize, usize)> {
        let mut spans = vec![self.0.entries.span(), self.0.signatures.span()];
        if self.0.stats.code_bytes != 0 {
            spans.push((self.0.code.as_ptr() as usize, self.0.stats.code_bytes as usize));
        }
        spans
    }
    pub fn address_map(&self) -> Option<impl Iterator<Item = (usize, Option<u32>)> + '_> {
        Some(self.0.lines.iter().map(|&(a, b)| (a as usize, Some(b))))
    }
    pub fn next_instruction(&self, pc: u32) -> Option<u32> {
        self.0
            .lines
            .iter()
            .map(|&(_, off)| off)
            .filter(|&off| off >= pc)
            .min()
    }
    pub fn function_count(&self) -> usize {
        self.0.entries.len()
    }
    pub fn name(&self, index: u32) -> Option<&str> {
        self.0.meta.names.get(&index).map(String::as_str)
    }
    pub fn stats(&self) -> &CompileStats {
        &self.0.stats
    }
    pub fn target(&self) -> Target {
        self.0.target
    }
    pub fn memory_type(&self) -> Option<MemoryType> {
        self.0.meta.memory
    }
    pub fn memory_import(&self) -> Option<(&str, &str)> {
        self.0
            .meta
            .memory_name
            .as_ref()
            .map(|(m, n)| (m.as_str(), n.as_str()))
    }
    pub fn imports(&self) -> impl Iterator<Item = (&str, &str, &FuncType)> {
        let m = &self.0.meta;
        m.imports
            .iter()
            .enumerate()
            .map(|(i, (module, name))| (module.as_str(), name.as_str(), m.sig(i as u32)))
    }
    pub fn exports(&self) -> impl Iterator<Item = (&str, ExternalKind, u32)> {
        self.0
            .meta
            .exports
            .iter()
            .map(|(s, k, i)| (s.as_str(), *k, *i))
    }
    pub fn export_type(&self, name: &str) -> Option<&FuncType> {
        self.exports()
            .find(|(s, k, _)| *s == name && *k == ExternalKind::Func)
            .map(|(_, _, i)| self.0.meta.sig(i))
    }
    pub fn native_code(&self) -> &[u8] {
        // SAFETY: the module owns the initialized and sealed code for the
        // lifetime of this slice. Exclude any trailing Windows unwind data.
        unsafe {
            std::slice::from_raw_parts(self.0.code.as_ptr(), self.0.stats.code_bytes as usize)
        }
    }
    /// Byte range in native_code, indexed by the original Wasm function number.
    pub fn code_range(&self, index: u32) -> Option<std::ops::Range<usize>> {
        let base = self.0.code.as_ptr() as usize;
        let start = *self.0.entries.get(index as usize)? - base;
        let end = self
            .0
            .entries
            .get(index as usize + 1)
            .map_or(self.native_code().len(), |&n| n - base);
        Some(start..end)
    }

    /// Linux native frame metadata for sampled stacks. Like the Windows
    /// unwind table, check Code::begin's exact register saves. Each pair
    /// adds 16 bytes above the 32-byte frame including the return address.
    /// On AArch64 the pairs of d8..d15 follow those of x21..x28.
    #[cfg(target_os = "linux")]
    pub fn saved_pairs(&self, index: u32) -> Option<usize> {
        let bytes = self.native_code().get(self.code_range(index)?)?;
        let mut floats = None;
        for n in 0..=8 {
            let word = u32::from_le_bytes(bytes.get(n * 4..n * 4 + 4)?.try_into().ok()?);
            if cfg!(target_arch = "aarch64") {
                if word == 0xa9be53f3 { return Some(n); }
                if floats.is_none() && word == 0x6dbf27e8 { floats = Some(n) }
                let expected = match floats {
                    Some(first) => 0x6dbf27e8 + (n - first) as u32 * 0x802,
                    None => 0xa9bf5bf5 + n as u32 * 0x802,
                };
                if word != expected || n - floats.unwrap_or(0) >= 4 { break; }
            } else {
                if bytes[n*4..].starts_with(&[0x53,0x55,0x48,0x83,0xec,8]) { return Some(n); }
                if word != 0x55415441 + n as u32 * 0x02000200 { break; }
            }
        }
        None
    }

    /// A possible return from Code::helper. Never interpret an arbitrary
    /// host stack word as a call solely because it falls inside our code.
    #[cfg(target_os = "linux")]
    pub fn helper_return(&self, offset: usize) -> bool {
        let Some(b) = self.native_code().get(..offset) else { return false };
        if cfg!(target_arch = "aarch64") {
            b.ends_with(&0xd63f0120_u32.to_le_bytes())
        } else {
            [(0x10,0), (0x50,1), (0x90,4)].iter().any(|&(op,extra)|
                b.len() >= extra && b[..b.len()-extra].ends_with(&[0x48,0x8b,0x45,0,0xff,op]))
        }
    }
}

// Native offsets are 32-bit. Reserve the range once and back only the pages
// needed by finished batches. No second copy of the executable is required.
struct Sink {
    code: Reservation,
    len: usize,
    offsets: Vec<u32>,
    sites: Vec<(u32, u32)>,
    lines: Vec<(u32, u32)>,
    calls: Vec<(u32, u32)>,
}
/// A function is further from a call of it than a branch reaches: the
/// module is compiled once more, with its calls by way of the table.
#[derive(Debug)]
struct Unreached;
impl std::fmt::Display for Unreached {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a call does not reach its function")
    }
}
impl std::error::Error for Unreached {}
impl Sink {
    fn append(&mut self, bytes: &[u8]) -> Result<()> {
        let end = self.len + bytes.len();
        ensure!(end <= u32::MAX as usize, "native code exceeds 4 GiB");
        let committed = self.len.next_multiple_of(PAGE);
        // SAFETY: the writer has exclusive access. Commit only previously
        // unused pages, then copy into the unused tail of the mapping.
        unsafe {
            if end > committed {
                self.code
                    .commit(committed, end.next_multiple_of(PAGE) - committed)?;
            }
            std::ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                self.code.as_ptr().add(self.len),
                bytes.len(),
            );
        }
        self.len = end;
        Ok(())
    }
    fn batch(&mut self, b: Batch) -> Result<()> {
        let base = self.len as u32;
        self.append(&b.bytes)?;
        self.sites.extend(
            b.sites
                .into_iter()
                .map(|(pc, landing)| (base + pc, base + landing)),
        );
        self.lines
            .extend(b.lines.into_iter().map(|(a, w)| (base + a, w)));
        self.calls
            .extend(b.calls.into_iter().map(|(at, f)| (base + at, f)));
        self.offsets.extend(b.starts.into_iter().map(|v| v + base));
        Ok(())
    }
    /// Every function has its place: each call by a branch gets its
    /// distance.
    fn link(&mut self, arm: bool) -> Result<()> {
        for &(at, callee) in &self.calls {
            let to = *self.offsets.get(callee as usize).context("a call of no function")? as i64;
            let word = if arm {
                let distance = to - at as i64;
                if !(-(1 << 27)..1 << 27).contains(&distance) {
                    return Err(Unreached.into());
                }
                0x94000000 | ((distance >> 2) as u32 & 0x03ff_ffff)
            } else {
                match i32::try_from(to - (at as i64 + 4)) {
                    Ok(distance) => distance as u32,
                    Err(_) => return Err(Unreached.into()),
                }
            };
            ensure!(at as usize + 4 <= self.len, "a call outside the code");
            // SAFETY: the writer has exclusive access to the image, which
            // is committed and writable up to `len` until it is sealed.
            unsafe {
                std::ptr::copy_nonoverlapping(word.to_le_bytes().as_ptr(), self.code.as_ptr().add(at as usize), 4)
            }
        }
        Ok(())
    }
}

impl Engine {
    /// Compile all functions before exposing any executable code.
    pub fn compile(&self, wasm: &[u8]) -> Result<Module> {
        self.compile_with_progress(wasm, |_| true)
    }
    /// Report cumulative progress on the calling thread between batches.
    /// Returning false cancels the build and discards the private image.
    pub fn compile_with_progress(
        &self,
        wasm: &[u8],
        mut progress: impl FnMut(&CompileStats) -> bool,
    ) -> Result<Module> {
        match self.assemble(wasm, &mut progress, &self.config) {
            Err(e) if e.is::<Unreached>() => {
                let config = crate::Config { direct_calls: false, ..self.config.clone() };
                self.assemble(wasm, &mut progress, &config)
            }
            built => built,
        }
    }
    fn assemble(
        &self,
        wasm: &[u8],
        progress: &mut dyn FnMut(&CompileStats) -> bool,
        config: &crate::Config,
    ) -> Result<Module> {
        let start = Instant::now();
        let mut stats = CompileStats {
            wasm_bytes: wasm.len() as u64,
            ..Default::default()
        };
        let mut sink = Sink {
            code: Reservation::new(1 << 32)?,
            len: 0,
            offsets: vec![],
            sites: vec![],
            lines: vec![],
            calls: vec![],
        };
        let mut meta = Meta::default();
        crate::intake::module(wasm)?;
        let mut validator = Validator::new_with_features(features());
        let mut counts = crate::intake::Counts::default();
        let mut chunks = vec![];
        let mut ready: Vec<Batch> = Vec::new();
        let mut jobs = Vec::new();
        let mut size = 0;
        let workers = self.pool.current_num_threads();
        let mut imported = false;
        let mut inflight = 0;
        // The parser reads with the validator's features, not its own
        // default of all of them: a function's bytes are read once more by
        // hand (`compile.rs`), and must be written as the validator took
        // them to be. With multi-memory on in the reader alone, an access
        // could name its memory, and the hand read its number as the offset.
        let mut parser = Parser::new(0);
        parser.set_features(features());
        for item in parser.parse_all(wasm) {
            let p = item?;
            if let Payload::CodeSectionStart { count, .. } = &p {
                stats.total_functions = *count as usize;
            }
            // Each section's count and size, from its header: before the
            // validator and `Meta` read it and keep anything of it.
            counts.section(&p)?;
            let valid = validator.payload(&p)?;
            if let ValidPayload::Func(f, b) = valid {
                let len = b.as_bytes().len();
                ensure!(
                    len <= self.config.working_bytes / 32,
                    "function {} exceeds compiler budget",
                    f.index
                );
                stats.functions += 1;
                stats.body_bytes += len as u64;
                size += len;
                inflight += len;
                jobs.push(Job(f, b));
                let full = inflight >= self.config.working_bytes / 96;
                if size >= 64 << 10 || jobs.len() >= 2048 || full {
                    chunks.push(std::mem::take(&mut jobs));
                    size = 0;
                }
                if chunks.len() < workers * 2 && !full {
                    continue;
                }
            } else {
                let boundary = matches!(
                    p,
                    Payload::CodeSectionStart { .. } | Payload::DataSection(_) | Payload::End(_)
                );
                meta.read(p)?;
                if !boundary {
                    continue;
                }
                if !imported {
                    imported = true;
                    sink.batch(Batch::imports(&meta, self.config.target)?)?;
                }
                if !jobs.is_empty() {
                    chunks.push(std::mem::take(&mut jobs))
                }
            }
            if !chunks.is_empty() {
                inflight = 0;
                stats.workers = stats.workers.max(workers.min(chunks.len()));
                // Copy the previous group in Wasm order while the other
                // workers lower the next one.
                let (written, compiled) = self.pool.install(|| {
                    rayon::join(
                        || ready.drain(..).try_for_each(|b| sink.batch(b)),
                        || {
                            std::mem::take(&mut chunks)
                                .into_par_iter()
                                .map(|jobs| Batch::compile(jobs, &meta, config, self.cpu))
                                .collect::<Result<Vec<_>>>()
                        },
                    )
                });
                written?;
                ready = compiled?;
                stats.code_bytes =
                    sink.len as u64 + ready.iter().map(|b| b.bytes.len() as u64).sum::<u64>();
                stats.elapsed = start.elapsed();
                stats.batches += 1;
                ensure!(progress(&stats), "compilation cancelled");
            }
        }
        for b in ready {
            sink.batch(b)?
        }
        ensure!(
            sink.offsets.len() == meta.functions.len(),
            "missing compiled functions"
        );
        sink.link(self.config.target == Target::Aarch64Linux)?;
        let signatures = if meta.tables.is_empty() {
            vec![]
        } else {
            meta.functions
                .iter()
                .map(|&i| meta.signatures[i as usize])
                .collect()
        };
        stats.code_bytes = sink.len as u64;
        if self.config.target == Target::X64Windows {
            let padding = (4 - sink.len % 4) % 4;
            sink.append(&[0; 3][..padding])?;
            sink.append(&unwind::templates())?;
        }
        let Sink {
            mut code,
            len,
            offsets,
            sites,
            lines,
            calls: _,
        } = sink;
        ensure!(
            sites
                .iter()
                .all(|&(pc, landing)| pc < landing && u64::from(landing) < stats.code_bytes)
                && sites.windows(2).all(|s| s[0].0 < s[1].0),
            "invalid fault site"
        );
        code.seal(len, self.config.target == Target::host())?;
        #[cfg(windows)]
        let _unwind = if self.config.target == Target::X64Windows && !offsets.is_empty() {
            // SAFETY: the sealed mapping contains exactly this many code
            // bytes followed by the unwind templates. Drop the table first.
            let native =
                unsafe { std::slice::from_raw_parts(code.as_ptr(), stats.code_bytes as usize) };
            Some(unwind::Table::register(native, &offsets)?)
        } else {
            None
        };
        // What generated code calls and checks through: written once, here,
        // and read-only from now on.
        let entries = Sealed::new(
            offsets
                .into_iter()
                .map(|o| code.as_ptr() as usize + o as usize)
                .collect(),
        )?;
        let signatures = Sealed::new(signatures)?;
        stats.elapsed = start.elapsed();
        Ok(Module(Arc::new(Image {
            #[cfg(windows)]
            _unwind,
            lines,
            sites,
            meta,
            code,
            entries,
            signatures,
            target: self.config.target,
            stack_bytes: self.config.stack_bytes,
            sparse: self.config.sparse,
            stats,
        })))
    }
}

#[path = "unwind.rs"]
mod unwind;

/// What a module may use: the one set for the validator and for every
/// reader of a module's bytes. It is written out, not taken from the
/// parser's defaults, so that a newer parser adds nothing to it. Reference
/// types go as far as tables of `funcref` need: there is no `externref`.
pub fn features() -> WasmFeatures {
    WasmFeatures::FLOATS
        | WasmFeatures::MUTABLE_GLOBAL
        | WasmFeatures::SATURATING_FLOAT_TO_INT
        | WasmFeatures::SIGN_EXTENSION
        | WasmFeatures::MULTI_VALUE
        | WasmFeatures::BULK_MEMORY
        | WasmFeatures::REFERENCE_TYPES
        | WasmFeatures::SIMD
        | WasmFeatures::RELAXED_SIMD
        | WasmFeatures::THREADS
        | WasmFeatures::EXCEPTIONS
        | WasmFeatures::EXTENDED_CONST
}
