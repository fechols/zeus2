//! Function-at-a-time, interleaved validation and lowering. Operand slots
//! follow locals, and a callee consumes its argument area in place.
use crate::{Target, code::*, helpers::*, intake::limits, meta::Meta};
use anyhow::{Context, Result, bail, ensure};
use std::mem::take;
use wasmparser::{
    BlockType, Catch as Clause, FuncToValidate, FuncValidatorAllocations, FunctionBody, Operator,
    OperatorsReader, OperatorsReaderAllocations, ValidatorResources,
};

pub(crate) struct Job<'a>(pub FuncToValidate<ValidatorResources>, pub FunctionBody<'a>);
pub(crate) struct Batch {
    pub bytes: Vec<u8>,
    pub starts: Vec<u32>,
    pub sites: Vec<(u32, u32)>,
    pub lines: Vec<(u32, u32)>,
    /// See `Code::calls`.
    pub calls: Vec<(u32, u32)>,
}

/// What `Translator::watch` left in the registers for its next look.
struct Watched {
    /// `Code::epoch` then.
    epoch: u64,
    /// The scratch registers that hold the mark of an unused one.
    unused: u32,
    /// The integer and the float registers whose waiting values were
    /// copied to their slots, each with its slot.
    held: Vec<(u8, u32)>,
    floats: Vec<(u8, u32)>,
}

#[derive(Copy, Clone)]
struct Block {
    base: u32,
    args: u32,
    /// Bit `i` is set if argument `i` is a v128 (see `vectors`).
    vectors: u64,
    target: Label,
    end: Label,
    otherwise: Option<Label>,
    handler: Label,
}

struct Translator<'a> {
    m: &'a Meta,
    config: &'a crate::Config,
    lines: Vec<(u32, u32)>,
    c: Code,
    blocks: Vec<Block>,
    // Delayed constants and local reads, ordered by virtual stack slot.
    pending: Vec<(u32, Arg)>,
    // Whether each local of the function at hand is a v128.
    vector_locals: Vec<bool>,
    /// On x64, the next instruction is a `local.tee` of a local in the
    /// frame: a float result for it is made in a register that it can
    /// wait in, and not in the scratch one.
    tee: bool,
    /// Under `Config::canary`, what the code before the instruction at
    /// hand left behind.
    canary: Option<Watched>,
    /// The lowest slot that an operand was taken from since `watch`: an
    /// instruction that is lowered together with the next ones takes
    /// theirs too.
    low: u32,
    validation: FuncValidatorAllocations,
    reader: OperatorsReaderAllocations,
}

impl Batch {
    pub fn imports(meta: &Meta, target: Target) -> Result<Self> {
        let mut c = Code::new(target);
        let mut starts = vec![];
        for i in 0..meta.imports.len() {
            starts.push(c.bytes.len() as u32);
            let t = meta.sig(i as u32);
            c.begin();
            c.helper(HOST, 0, i as u64, Some(c.exit));
            c.ret(OK);
            c.finish(t.params().len().max(t.results().len()) as u32)?;
        }
        Ok(Self {
            bytes: c.bytes,
            sites: vec![],
            lines: vec![],
            calls: vec![],
            starts,
        })
    }
    pub fn compile(jobs: Vec<Job<'_>>, m: &Meta, config: &crate::Config, cpu: Cpu) -> Result<Self> {
        let mut t = Translator {
            m,
            c: Code::new(config.target),
            config,
            lines: vec![],
            blocks: vec![],
            pending: vec![],
            vector_locals: vec![],
            tee: false,
            canary: None,
            low: u32::MAX,
            validation: Default::default(),
            reader: Default::default(),
        };
        t.c.cpu = cpu;
        t.c.linked = config.direct_calls;
        let mut starts = Vec::with_capacity(jobs.len());
        t.c.bytes
            .reserve(jobs.iter().map(|j| j.1.as_bytes().len() * 5).sum());
        let arm = config.target == Target::Aarch64Linux;
        for Job(f, b) in jobs {
            let start = t.c.bytes.len();
            starts.push(u32::try_from(start)?);
            let index = f.index;
            // (On AArch64 a function may have to be compiled twice.)
            let again = arm.then(|| {
                let again = FuncToValidate {
                    resources: f.resources.clone(),
                    index: f.index,
                    ty: f.ty,
                    features: f.features,
                };
                (again, b.clone(), t.c.sites.len(), t.lines.len(), t.c.calls.len())
            });
            let mut done = t.function(f, b);
            // A conditional branch reaches a megabyte forward. In a
            // function where one would have to go further, each is
            // written as a branch over an unconditional one.
            if let (true, Some((f, b, sites, lines, calls))) = (done.is_err() && t.c.far, again) {
                t.c.bytes.truncate(start);
                t.c.calls.truncate(calls);
                t.c.sites.truncate(sites);
                t.lines.truncate(lines);
                t.blocks.clear();
                t.pending.clear();
                t.c.long = true;
                done = t.function(f, b);
                t.c.long = false
            }
            done.with_context(|| format!("function {index}"))?;
        }
        Ok(Self {
            bytes: t.c.bytes,
            sites: t.c.sites,
            lines: t.lines,
            calls: t.c.calls,
            starts,
        })
    }
}

impl Translator<'_> {
    fn flush(&mut self) {
        self.settle(true)
    }
    /// Writes every waiting value to its slot. With `through`, the last
    /// goes by way of the result register for an immediate use.
    fn settle(&mut self, through: bool) {
        // A pending vector result lives in the copy scratch register.
        // Spill it before copying any deferred local reads.
        if let Some(&(s, Arg::Fp(0))) = self.pending.last() {
            self.c.vstore(0, s);
            self.pending.pop();
        }
        let last = self.pending.len().wrapping_sub(1);
        let x64 = self.c.target != Target::Aarch64Linux;
        for (n, (s, src)) in self.pending.drain(..).enumerate() {
            match src {
                Arg::Fp(r) => {
                    self.c.vstore(r, s);
                    // (As `release` does.)
                    if x64 && (2..6).contains(&r) && self.c.vectors[r as usize - 2] == s {
                        self.c.vectors[r as usize - 2] = u32::MAX
                    }
                }
                // (Only a local's slot is ever pending.)
                Arg::Slot(i) => self.c.copy(i, s, self.vector_locals.get(i as usize).is_none_or(|&v| v)),
                Arg::Reg(r) if n != last || !through => self.c.save(r, s),
                // The last one goes through the result register, where
                // the branch that often follows looks for its condition.
                _ => {
                    self.c.load(0, src);
                    self.c.store(s)
                }
            }
        }
    }
    /// The value waiting at `p` of `pending` reads a local that is about
    /// to change: it is copied to a scratch register, where it waits as a
    /// result does. False if no register is free for it.
    fn detach(&mut self, p: usize, float: bool) -> bool {
        let (slot, src) = self.pending[p];
        if float {
            let reg = if self.c.target == Target::Aarch64Linux {
                // (The register that a result made at this depth gets:
                // see `vector_destination`.)
                if p >= 8 || self.config.debug || self.config.metered {
                    return false;
                }
                24 + p as u8
            } else {
                let Some(reg) = self.xmm() else { return false };
                reg
            };
            match src {
                // (A scalar in the frame is read as wide as it was written.)
                Arg::Slot(i) if !self.vector_locals.get(i as usize).is_none_or(|&v| v) => {
                    self.c.fload(reg, src)
                }
                _ => self.c.vload(reg, src),
            }
            self.claim(reg, slot);
            self.pending[p] = (slot, Arg::Fp(reg))
        } else {
            let Some(reg) = self.destination(None) else { return false };
            self.c.cache(reg, src);
            self.pending[p] = (slot, Arg::Reg(reg))
        }
        true
    }
    /// A result that was in one of x64's scratch vector registers has been
    /// used or written to its slot: the register is free.
    fn release(&mut self, r: u8, slot: u32) {
        if self.c.target != Target::Aarch64Linux
            && (2..6).contains(&r)
            && self.c.vectors[r as usize - 2] == slot
        {
            self.c.vectors[r as usize - 2] = u32::MAX
        }
    }
    /// A free vector register for a result on x64: one of XMM2..5 that
    /// holds no local. `Code::vectors` says which slot each one's value
    /// belongs to, so a lowering that needs the register saves it there.
    fn xmm(&self) -> Option<u8> {
        if self.c.target == Target::Aarch64Linux
            || self.config.debug
            || self.config.metered
            || self.pending.len() > 12
        {
            return None;
        }
        (0..4).find(|&i| self.c.vectors[i] == u32::MAX).map(|i| i as u8 + 2)
    }
    /// The register an integer result goes to in place of its slot: that
    /// of the local the next instruction sets, given as `assigned`, unless
    /// a value still to be used is in it, or else a free scratch register.
    fn destination(&self, assigned: Option<u8>) -> Option<u8> {
        if self.config.debug || self.config.metered || self.pending.len() > 12 {
            return None;
        }
        let used = self.pending.iter().fold(0u32, |m, &(_, a)| match a {
            Arg::Reg(r) => m | 1 << r,
            _ => m,
        });
        if let Some(r) = assigned
            && used >> r & 1 == 0
        {
            return Some(r);
        }
        self.c.temps().find(|r| used >> r & 1 == 0)
    }
    /// Under `Config::canary`, between two instructions: what the last one
    /// left in the registers that hold waiting values must be what was
    /// there before it, wherever it did not put a result; then the
    /// registers are marked and copied for the next one. `joined` is
    /// whether code may arrive here from elsewhere, and `floor` the
    /// first slot that the last instruction took an operand from: a
    /// value at or above it is not the one that waited there before.
    /// `set` is whether the instruction at hand sets a local, by itself
    /// or as the `select` that was lowered with the comparison before it:
    /// the last one may then have put its result in that local's register
    /// already, and until this one has dropped the address kept for the
    /// local, that address is the old one, which nothing reads.
    fn watch(&mut self, joined: bool, floor: u32, set: bool) {
        // (Each look is through all that waits: not through a run of
        // thousands of operands, which no register holds anyway.)
        let floor = floor.min(std::mem::replace(&mut self.low, u32::MAX));
        if self.pending.len() > 64 {
            self.canary = None;
            return;
        }
        let arm = self.c.target == Target::Aarch64Linux;
        let floats = if arm { 24..32u8 } else { 2..6 };
        let temps = self.c.temps();
        let waits = |p: &[(u32, Arg)], r: u8, s: u32| p.iter().any(|&(i, a)| i == s && a == Arg::Reg(r));
        let used = self.pending.iter().fold(0u32, |m, &(_, a)| match a {
            Arg::Reg(r) if temps.contains(&r) => m | 1 << r,
            _ => m,
        });
        let before = self.canary.take().filter(|c| !joined && c.epoch == self.c.epoch);
        let (mut marked, mut held, mut fheld) = (0u32, vec![], vec![]);
        if let Some(Watched { unused: was, held: ints, floats: fps, .. }) = before {
            for r in temps.clone().filter(|r| was >> r & 1 != 0 && used >> r & 1 == 0) {
                self.c.still_unused(r);
                marked |= 1 << r
            }
            for (r, s) in ints {
                if s < floor && waits(&self.pending, r, s) {
                    self.c.still_holds(r, s);
                    held.push((r, s))
                }
            }
            for (r, s) in fps {
                if s < floor && self.pending.iter().any(|&(i, a)| i == s && a == Arg::Fp(r)) {
                    self.c.still_holds_float(r, s);
                    fheld.push((r, s))
                }
            }
            if arm && !set {
                self.c.still_near()
            }
        }
        let checked = marked;
        for r in temps.clone().filter(|r| (used | checked) >> r & 1 == 0) {
            self.c.unused(r);
            marked |= 1 << r
        }
        for p in 0..self.pending.len() {
            match self.pending[p] {
                (s, Arg::Reg(r)) if temps.contains(&r) && !held.contains(&(r, s)) => {
                    self.c.remember(r, s);
                    held.push((r, s))
                }
                (s, Arg::Fp(r)) if floats.contains(&r) && !fheld.contains(&(r, s)) => {
                    self.c.remember_float(r, s);
                    fheld.push((r, s))
                }
                _ => {}
            }
        }
        self.canary = Some(Watched { epoch: self.c.epoch, unused: marked, held, floats: fheld })
    }
    /// After an instruction that was offered `dest` for its result.
    fn kept(&mut self, slot: u32, dest: Option<u8>) {
        if self.c.placed()
            && let Some(r) = dest
        {
            self.pending.push((slot, Arg::Reg(r)))
        }
    }
    /// After a float result that `Code::numeric` was offered `dest` for.
    fn float_kept(&mut self, slot: u32, dest: Option<u8>) {
        if self.c.fdest.take().is_none()
            && let Some(r) = dest
        {
            self.claim(r, slot);
            self.pending.push((slot, Arg::Fp(r)))
        }
    }
    /// A result goes to vector register `r`: if that is one of x64's
    /// scratch ones, it holds the value of `slot` from here on.
    fn claim(&mut self, r: u8, slot: u32) {
        if self.c.target != Target::Aarch64Linux && (2..6).contains(&r) {
            self.c.vectors[r as usize - 2] = slot
        }
    }
    fn operand(&mut self, slot: u32, top: bool) -> Arg {
        self.low = self.low.min(slot);
        if let Some(&(i, v)) = self.pending.last()
            && i == slot
        {
            self.pending.pop();
            if let Arg::Fp(r) = v {
                self.release(r, slot)
            }
            return v;
        }
        if top && self.c.top == Some(slot) {
            Arg::Top
        } else {
            Arg::Slot(slot)
        }
    }
    fn vector_destination(&self, assignment: bool) -> u8 {
        // Pending values are popped in reverse order. Give each of the
        // first eight a distinct volatile NEON register until it is consumed
        // or flushed at a call or control-flow boundary.
        if self.c.target == Target::Aarch64Linux && !assignment && self.pending.len() < 8 {
            24 + self.pending.len() as u8
        } else {
            0
        }
    }
    /// As `vector_destination`, for a vector that the next instruction
    /// sets to the local in register `assigned`: that register, on
    /// AArch64, unless a value still to be used is in it. `others` are
    /// the operands after the first, which a lowering of more than one
    /// instruction may read after it has written its result.
    fn vector_target(&self, assignment: bool, assigned: Option<u8>, others: [Arg; 2]) -> u8 {
        match assigned {
            Some(r)
                if self.c.target == Target::Aarch64Linux
                    && !others.iter().any(|a| matches!(a, Arg::Fp(x) if *x == r))
                    && !self.pending.iter().any(|&(_, a)| matches!(a, Arg::Fp(x) if x == r)) =>
            {
                r
            }
            _ => self.vector_destination(assignment),
        }
    }
    /// As `vector_destination`, for a float: the register of the local
    /// that the next instruction sets, if a call keeps that register and
    /// no value still to be used is in it. On x64 otherwise a free scratch
    /// register, or the copy scratch register for a local in the frame.
    fn float_destination(&self, assignment: bool, assigned: Option<u8>) -> u8 {
        match assigned {
            Some(r) if !self.pending.iter().any(|&(_, a)| matches!(a, Arg::Fp(x) if x == r)) => r,
            _ if self.c.target == Target::Aarch64Linux => self.vector_destination(assignment),
            _ if assignment && !self.tee => 0,
            _ => self.xmm().unwrap_or(0),
        }
    }
    fn vector_result(&mut self, s: u32, assignment: bool, reg: u8) {
        if assignment || reg != 0 {
            self.claim(reg, s);
            self.pending.push((s, Arg::Fp(reg)))
        } else if let Some(r) = self.xmm() {
            self.c.vload(r, Arg::Fp(0));
            self.c.vectors[r as usize - 2] = s;
            self.pending.push((s, Arg::Fp(r)))
        } else {
            self.c.vstore(0, s)
        }
    }
    fn simd_result(&mut self, s: u32, assignment: bool, reg: u8, next: &[u8]) {
        // Windows leaves only two scratch XMM registers. A known immediate
        // consumer can reuse XMM0 as its left operand without spilling.
        let chain = !assignment && self.c.target != Target::Aarch64Linux && consumes_xmm0(next);
        self.vector_result(s, assignment || chain, reg)
    }
    fn block(&self, depth: u32) -> Block {
        self.blocks[self.blocks.len() - 1 - depth as usize]
    }
    fn branch(&mut self, d: u32, sp: u32) {
        let b = self.block(d);
        for i in 0..b.args {
            self.c.copy(sp - b.args + i, b.base + i, i >= 64 || b.vectors >> i & 1 != 0)
        }
        self.c.jump(b.target)
    }
    fn function(
        &mut self,
        f: FuncToValidate<ValidatorResources>,
        body: FunctionBody<'_>,
    ) -> Result<()> {
        use Operator::*;
        let index = f.index;
        let sig = self.m.sig(index);
        let instrument = self.config.debug || self.config.metered;
        crate::intake::locals(&body, sig.params().len())?;
        let mut v = f.into_validator(take(&mut self.validation));
        let mut reader = body.get_binary_reader();
        // (As the validator reads it, whoever made the body's reader.)
        reader.set_features(crate::artifact::features());
        v.read_locals(&mut reader)?;
        let locals = v.len_locals();
        self.vector_locals.clear();
        self.vector_locals
            .extend((0..locals).map(|i| v.get_local_type(i) == Some(wasmparser::ValType::V128)));
        let mut peak = locals.max(sig.results().len() as u32);
        let params = sig.params().len() as u32;
        let mut ops = OperatorsReader::new_with_allocs(reader, take(&mut self.reader));
        let data = body.as_bytes();
        let start = body.range().start;
        let arm = self.c.target == Target::Aarch64Linux;
        let mut gprs = [u32::MAX; 8];
        let win = self.c.target == Target::X64Windows;
        let registers = &mut gprs[..if arm {
            8
        } else if win {
            5
        } else {
            4
        }];
        let mut vectors = [u32::MAX; 14];
        // On x64 reserve xmm2..5 for pending operands and scratch.
        let volatile = if arm { 0..12 } else { 4..14 };
        // The float locals for registers that a call keeps: d8..d15 on
        // AArch64, and on Windows xmm6..xmm15, which also take a v128.
        let mut floats = [u32::MAX; 10];
        let kept = if arm { 8 } else if win { 10 } else { 0 };
        let mut int_literal = None;
        let mut fp_literal = None;
        // This cheap hint only decides whether saving callee-saved registers
        // is worthwhile. A coincidental byte pattern is harmless.
        // (Without a loop a local is worth a register that the prologue
        // saves only if it is used several times over.)
        let looped = data.windows(2).any(|b| b == [3, 0x40]);
        let least = if looped { 1 } else { 4 };
        if !instrument && locals > 0 && data.len() >= 24 {
            // Count likely one-byte local indices. This is only a priority
            // estimate; every index used for codegen comes from the validator.
            let mut heat = [0u32; 256];
            for at in data.windows(3) {
                if (0x20..=0x22).contains(&at[0]) {
                    if at[1] < 128 {
                        heat[at[1] as usize] += 1
                    } else if at[2] < 2 {
                        heat[(at[1] & 127) as usize | (at[2] as usize) << 7] += 1
                    }
                }
            }
            let integer = |i| {
                matches!(
                    v.get_local_type(i),
                    Some(wasmparser::ValType::I32 | wasmparser::ValType::I64)
                )
            };
            let mut integer_count = 0;
            for i in 0..locals.min(256) {
                if heat[i as usize] >= least && integer(i) {
                    integer_count += 1;
                    prefer(registers, i, &heat);
                }
            }
            let preserved = |i: u32| {
                heat[i as usize] >= least.max(2)
                    && match v.get_local_type(i) {
                        Some(wasmparser::ValType::F32 | wasmparser::ValType::F64) => true,
                        Some(wasmparser::ValType::V128) => win,
                        _ => false,
                    }
            };
            let mut float_count = 0;
            if kept != 0 {
                // The same choice by use, for floats read or written more
                // than once: a call leaves these registers as they are, so
                // the function's size and its calls do not count against them.
                for i in 0..locals.min(256) {
                    if preserved(i) {
                        float_count += 1;
                        prefer(&mut floats[..kept], i, &heat);
                    }
                }
            }
            // The registers that a call does not keep, for vectors and
            // the floats left over: each is saved before every call and
            // loaded after it, so a local gets one only if its uses
            // outnumber that, counted by how deep in loops they are.
            let wanted = |i: u32| {
                heat[i as usize] >= 2
                    && !floats.contains(&i)
                    && matches!(
                        v.get_local_type(i),
                        Some(
                            wasmparser::ValType::V128
                                | wasmparser::ValType::F32
                                | wasmparser::ValType::F64
                        )
                    )
            };
            // In small loops under register pressure, prioritize the
            // innermost uses. In large functions keep the cheap estimate:
            // moving a frequently used base out of a register can expand
            // every memory access in an unrolled section.
            let pressure = data.len() <= 1024
                && locals as usize > registers.len()
                && registers.last().is_some_and(|&i| i != u32::MAX);
            let want_vectors = !win && looped && (0..locals.min(256)).any(wanted);
            // Reuse the loop counts. Only small bodies with spare registers
            // can justify counting solely for constants.
            let spare_int = registers.last() == Some(&u32::MAX);
            let spare_fp = kept > 0 && floats[kept - 1] == u32::MAX;
            let literals = data.len() <= 1024 && (spare_int || spare_fp);
            // In medium bodies, require more likely integer candidates
            // than registers. Keep the existing scan budget for literals.
            let medium =
                win && (1025..=4096).contains(&data.len()) && integer_count > registers.len();
            let scan = pressure || want_vectors || literals;
            if looped && (scan || medium) {
                let counts = weigh(&body, arm)?;
                let uses = &counts.uses;
                let calls = counts.calls;
                if spare_int {
                    int_literal = counts.ints.best();
                }
                if spare_fp && scan {
                    fp_literal = counts.fps.best();
                }
                if pressure || medium {
                    // In a medium body keep the top local from the byte
                    // counts. Use loop depth to rank the other registers.
                    let (fixed, ranked) = registers.split_at_mut(usize::from(medium));
                    ranked.fill(u32::MAX);
                    for i in 0..locals.min(256) {
                        if uses[i as usize] != 0 && fixed.first() != Some(&i) && integer(i) {
                            prefer(ranked, i, uses);
                        }
                    }
                }
                if want_vectors {
                    for i in 0..locals.min(256) {
                        if uses[i as usize] > 2 * calls && wanted(i) {
                            prefer(&mut vectors[volatile.clone()], i, uses);
                        }
                    }
                }
                // Windows keeps all ten XMM locals across calls. Reuse the
                // small-loop counts to choose among them without another scan.
                if win && float_count > kept && data.len() <= 1024 {
                    floats.fill(u32::MAX);
                    for i in 0..locals.min(256) {
                        if preserved(i) {
                            prefer(&mut floats[..kept], i, uses);
                        }
                    }
                }
            }
        }
        self.c.cached = registers.iter().take_while(|&&r| r != u32::MAX).count();
        self.c.floats = floats.iter().take_while(|&&r| r != u32::MAX).count();
        // One cache line for the likely locals. 0..8 are integer registers,
        // 8 and above encode vector registers. Other locals stay in the frame.
        let mut locations = [u8::MAX; 256];
        for (r, &i) in registers.iter().enumerate().take(self.c.cached) {
            locations[i as usize] = r as u8;
        }
        for r in volatile.clone().take_while(|&r| vectors[r] != u32::MAX) {
            locations[vectors[r] as usize] = 8 + self.c.vector_register(r);
        }
        // (The first of the registers that a call keeps.)
        let first_kept = if arm { 8 } else { 6 };
        for (r, &i) in floats.iter().enumerate().take(self.c.floats) {
            locations[i as usize] = 8 + first_kept + r as u8;
        }
        let local = |i: u32| match locations.get(i as usize).copied() {
            None | Some(u8::MAX) => Arg::Slot(i),
            Some(r) if r < 8 => Arg::Reg(r),
            Some(r) => Arg::Fp(r - 8),
        };
        // What this function's native code may come to, looked at before
        // every instruction: nothing a module says makes more.
        let first = self.c.bytes.len();
        let room = crate::intake::native(data.len());
        let fp_locals = self.c.floats;
        let int_reg = self.c.cached as u8;
        let fp_reg = first_kept + fp_locals as u8;
        self.c.cached += usize::from(int_literal.is_some());
        self.c.floats += usize::from(fp_literal.is_some());
        self.c.begin();
        self.c.function = Some(index);
        self.c.locations = self.config.address_map || self.config.canary;
        // A concurrent unmap can revoke an explicitly checked memory32
        // load before the native instruction. Register its trap site too.
        self.c.sparse = self.config.sparse || self.config.rom;
        self.c.rom = self.config.rom;
        self.c.functions = u32::try_from(self.m.functions.len())?;
        self.c.unguarded = self.config.unguarded;
        self.c.guard_pages = self.config.guard_pages && !self.config.debug;
        if self.config.debug {
            self.c.helper(
                ENTER,
                0,
                (u64::from(locals) << 32) | index as u64,
                Some(self.c.exit),
            );
        }
        let end = self.c.label();
        // (A branch out of the function copies its results straight to
        // where the caller reads them.)
        self.blocks.push(crate::compile::Block {
            base: 0,
            args: sig.results().len() as u32,
            vectors: vectors_of(sig.results()),
            target: end,
            end,
            otherwise: None,
            handler: self.c.exit,
        });
        if locals > params {
            // (A call to the runtime costs more than sixteen stores.)
            if locals - params <= 16 {
                self.c.clear_locals(params, locals, &locations)
            } else {
                self.c.helper(ZERO, params, (locals - params) as u64, None)
            }
        }
        for (r, &i) in registers.iter().enumerate() {
            if i != u32::MAX {
                self.c.cache(
                    r as u8,
                    if i < params {
                        Arg::Slot(i)
                    } else {
                        Arg::Imm(0)
                    },
                )
            }
        }
        self.c.vectors = vectors;
        for r in volatile.take_while(|&r| vectors[r] != u32::MAX) {
            let i = vectors[r];
            let src = if i < params { Arg::Slot(i) } else { Arg::Imm(0) };
            self.c.vload(self.c.vector_register(r), src)
        }
        for (r, &i) in floats.iter().enumerate().take(fp_locals) {
            let rd = first_kept + r as u8;
            if i >= params {
                self.c.vload(rd, Arg::Imm(0))
            } else if self.vector_locals[i as usize] {
                self.c.vload(rd, Arg::Slot(i))
            } else {
                self.c.fload(rd, Arg::Slot(i))
            }
        }
        if let Some(bits) = int_literal {
            self.c.cache(int_reg, Arg::Imm(bits));
        }
        if let Some(bits) = fp_literal {
            self.c.fload(fp_reg, Arg::Imm(bits));
        }
        let literal = |bits| {
            if fp_literal == Some(bits) { Arg::Fp(fp_reg) } else { Arg::Imm(bits) }
        };
        let mut skipped = 0u32;
        let mut fused = false;
        let mut selected = None;
        let mut picked = false;
        let mut shifted = None;
        let mut product = false;
        let mut canonical = 0;
        // (Under `Config::canary`: the last instruction bound a label or
        // branched, so what the registers held before it says nothing.)
        let (mut joined, mut floor) = (true, 0);
        self.canary = None;
        while !ops.eof() {
            let (op, pos) = ops.read_with_offset()?;
            let before = locals + v.operand_stack_height();
            let dead = v.get_control_frame(0).is_some_and(|f| f.unreachable);
            ensure!(
                (self.c.bytes.len() - first) as u64 <= room,
                "the function's native code is past {room} bytes"
            );
            match &op {
                BrTable { targets } => ensure!(
                    u64::from(targets.len()) <= limits::BR_TABLE,
                    "a br_table has {} targets: one has at most {}",
                    targets.len(),
                    limits::BR_TABLE
                ),
                TryTable { try_table } => ensure!(
                    try_table.catches.len() as u64 <= limits::CATCHES,
                    "a try_table has more than {} catch clauses",
                    limits::CATCHES
                ),
                _ => {}
            }
            // (For `watch`: the lowest slot that the instruction reads.)
            let taken = match op.operator_arity(&v) {
                Some((takes, _)) if self.config.canary => before.saturating_sub(takes),
                _ => 0,
            };
            v.op(pos, &op)?;
            if matches!(op, Block { .. } | Loop { .. } | If { .. } | TryTable { .. }) {
                // (The function's own frame is one of them.)
                ensure!(
                    u64::from(v.control_stack_height()) <= limits::NESTING + 1,
                    "a function nests more than {} blocks",
                    limits::NESTING
                );
            }
            let after = locals.checked_add(v.operand_stack_height()).context("function frame overflow")?;
            peak = peak.max(after);
            // (Before any slot of it is addressed: `Code::finish` has the same limit.)
            ensure!(peak < 1 << 26, "function frame too large");
            if skipped != 0 || dead && !matches!(op, Else | End) {
                match op {
                    Block { .. } | Loop { .. } | If { .. } | TryTable { .. } => skipped += 1,
                    End => skipped -= 1,
                    _ => {}
                }
                continue;
            }
            let bytes = &data[(pos - start) as usize..];
            let code = bytes[0];
            #[cfg(test)]
            {
                self.c.service = match op {
                    MemoryGrow { .. } => Some(GROW),
                    MemoryInit { .. } => Some(BULK + 8),
                    MemoryCopy { .. } => Some(MEMORY_COPY),
                    MemoryFill { .. } => Some(MEMORY_FILL),
                    TableInit { .. } => Some(BULK + 12),
                    TableCopy { .. } => Some(BULK + 14),
                    TableGrow { .. } => Some(BULK + 15),
                    TableFill { .. } => Some(BULK + 17),
                    Throw { .. } => Some(THROW),
                    ThrowRef => Some(RETHROW),
                    TryTable { .. } => Some(CATCH),
                    MemoryAtomicNotify { .. } => Some(ATOMIC),
                    MemoryAtomicWait32 { .. } => Some(ATOMIC + 1),
                    MemoryAtomicWait64 { .. } => Some(ATOMIC + 2),
                    _ => None,
                };
            }
            if self.config.canary {
                // (So that the trap can say where.)
                self.c.site(pos as u32);
                self.watch(joined, floor, matches!(bytes, [0x21 | 0x22, ..] | [0x1b, 0x21 | 0x22, ..]));
                floor = taken;
                joined = matches!(
                    op,
                    Block { .. } | Loop { .. } | If { .. } | Else | End | TryTable { .. } | Br { .. } | BrIf { .. }
                        | BrTable { .. } | Return | Unreachable | Throw { .. } | ThrowRef
                );
            }
            if self.config.address_map {
                self.lines.push((self.c.bytes.len() as u32, pos as u32));
                if matches!(code,0x00|0x08|0x0a|0x10|0x11|0x25..=0x40|0x6d..=0x70|0x7f..=0x82|0xa8..=0xb1|0xfc..=0xfe)
                {
                    self.c.site(pos as u32);
                }
            }
            if instrument {
                self.flush();
                if self.config.metered {
                    // The next tick is after the operation's result is
                    // materialized and before any branch target or use.
                    let slot = if canonical == 0 { 0 } else { before - 1 };
                    self.c.helper(TICK, slot, canonical, Some(self.c.exit));
                    canonical = match code {
                        0x8d..=0x97 | 0xb6 => 1,
                        0x9b..=0xa5 | 0xbb => 2,
                        0xfd => match uleb(&mut &bytes[1..]) {
                            0x5e | 0x67..=0x6a | 0xe3..=0xe9 | 0x105..=0x106 | 0x10d..=0x10e => 3,
                            0x5f
                            | 0x74
                            | 0x75
                            | 0x7a
                            | 0x94
                            | 0xef..=0xf5
                            | 0x107..=0x108
                            | 0x10f..=0x110 => 4,
                            _ => 0,
                        },
                        _ => 0,
                    };
                }
                if self.config.debug {
                    self.c
                        .helper(STEP, 0, (u64::from(before) << 32) | pos, Some(self.c.exit));
                }
            }
            // A debugger or a metered CPU may suspend at any instruction.
            let next = if instrument {
                &[][..]
            } else {
                &data[(ops.original_position() - start) as usize..]
            };
            let assignment = matches!(next.first(), Some(0x21 | 0x22));
            // The register of the local that the next instruction sets.
            let set = set_local(next);
            self.tee = !arm && next.first() == Some(&0x22) && matches!(set.map(local), Some(Arg::Slot(_)));
            let (assigned, float_assigned) = match set.map(local) {
                Some(Arg::Reg(r)) => (Some(r), None),
                // (On AArch64 no waiting result is ever in a local's
                // register, whichever it is.)
                Some(Arg::Fp(r)) if arm || r >= first_kept => (None, Some(r)),
                _ => (None, None),
            };
            // Whether this instruction leaves an integer: one can wait in
            // an integer register for its use.
            let integer = matches!(
                v.get_operand_type(0),
                Some(Some(wasmparser::ValType::I32 | wasmparser::ValType::I64))
            );
            let fail = self.block(0).handler;
            match op {
                LocalGet { local_index } => {
                    self.pending.push((before, local(local_index)));
                    continue;
                }
                // An integer global comes and goes without a frame slot:
                // a function with a stack frame reads and writes the
                // stack pointer on its way in and out.
                GlobalGet { global_index } if integer => {
                    let dest = self.destination(assigned);
                    self.c.dest = dest;
                    self.c.global_get(global_index, before);
                    self.kept(before, dest);
                    continue;
                }
                GlobalSet { global_index }
                    if !self.m.vector_globals.get(global_index as usize).is_none_or(|&v| v)
                        && !matches!(self.pending.last(), Some(&(i, Arg::Fp(_))) if i == before - 1) =>
                {
                    let value = self.operand(before - 1, true);
                    self.c.global_set(global_index, value);
                    continue;
                }
                LocalSet { local_index } | LocalTee { local_index } => {
                    let dst = local(local_index);
                    // Materialize aliases before overwriting their source.
                    // (And any long run of operands not yet written: each
                    // assignment looks through them all, which a function
                    // of 200,000 of them made fifty seconds of compiling.)
                    // (An alias moves to a scratch register of its own if
                    // one is free, and the other values stay as they are.)
                    if self.pending.len() > 64 {
                        self.flush()
                    } else {
                        let float = !matches!(
                            v.get_local_type(local_index),
                            Some(wasmparser::ValType::I32 | wasmparser::ValType::I64)
                        );
                        let mut p = 0;
                        while p < self.pending.len() {
                            let (i, x) = self.pending[p];
                            let alias = i != before - 1
                                && match (x, dst) {
                                    (Arg::Slot(i), Arg::Slot(j)) => i == j,
                                    (Arg::Reg(i), Arg::Reg(j)) | (Arg::Fp(i), Arg::Fp(j)) => i == j,
                                    _ => false,
                                };
                            if alias && !self.detach(p, float) {
                                self.flush();
                                break;
                            }
                            p += 1
                        }
                    }
                    let vector = v.get_local_type(local_index) == Some(wasmparser::ValType::V128);
                    let src = self.operand(before - 1, !vector);
                    match dst {
                        Arg::Reg(r) => {
                            // (Also when the value was made in the
                            // register and nothing is left to move.)
                            self.c.forget(r);
                            self.c.cache(r, src)
                        }
                        Arg::Fp(r) if vector => self.c.vload(r, src),
                        Arg::Fp(r) => self.c.fload(r, src),
                        _ if vector => match src {
                            Arg::Slot(i) => self.c.copy(i, local_index, true),
                            Arg::Fp(r) => self.c.vstore(r, local_index),
                            _ => bail!("bad vector operand"),
                        },
                        _ => match src {
                            // (A float goes from its register as it is.)
                            Arg::Fp(r) => self.c.fstore(r, local_index),
                            Arg::Reg(r) => self.c.save(r, local_index),
                            _ => {
                                self.c.load(0, src);
                                self.c.store(local_index)
                            }
                        },
                    }
                    if code == 0x22 {
                        match (src, dst) {
                            // The register also holds the tee result. If it
                            // names a local, the alias check above protects it.
                            (Arg::Reg(_), Arg::Slot(_)) => self.pending.push((before - 1, src)),
                            // A float written to the frame from a register
                            // that it can wait in is used from there.
                            (Arg::Fp(r), Arg::Slot(_)) if !arm && !vector && (2..6).contains(&r) => {
                                self.claim(r, before - 1);
                                self.pending.push((before - 1, src))
                            }
                            _ => self.pending.push((before - 1, dst)),
                        }
                    }
                    continue;
                }
                V128Const { value } => {
                    let dst = self.vector_destination(assignment);
                    self.c.vector_constant(dst, value.i128() as u128);
                    self.simd_result(before, assignment, dst, next);
                    continue;
                }
                I32Const { value } => {
                    self.pending.push((before, Arg::Imm(value as u32 as u64)));
                    continue;
                }
                I64Const { value } => {
                    self.pending.push((before, Arg::Imm(value as u64)));
                    continue;
                }
                F32Const { value } => {
                    self.pending.push((before, literal(value.bits() as u64)));
                    continue;
                }
                F64Const { value } => {
                    self.pending.push((before, literal(value.bits())));
                    continue;
                }
                Drop => {
                    self.operand(before - 1, false);
                    continue;
                }
                // (The integer comparison before it made the result.)
                Select if take(&mut picked) => continue,
                Select if selected.is_some() => {
                    let dst = selected.take().unwrap_or(0);
                    self.vector_result(after - 1, assignment, dst);
                    continue;
                }
                _ if matches!(code, 0x28..=0x3e)
                    || matches!(op, V128Load { .. } | V128Store { .. }) =>
                {
                    let (k, off) = if code == 0xfd {
                        let mut tail = &bytes[1..];
                        let id = uleb(&mut tail);
                        (if id == 0 { 0xfc } else { 0xfd }, memarg(tail))
                    } else {
                        (code, memarg(&bytes[1..]))
                    };
                    let write = matches!(k, 0x36..=0x3e | 0xfd);
                    let s = if write { before - 2 } else { before - 1 };
                    let value = if write {
                        self.operand(s + 1, false)
                    } else {
                        Arg::Slot(s)
                    };
                    let address = self.operand(s, true);
                    let memory = self.m.memory.unwrap();
                    if k == 0xfc {
                        let dst = self.vector_target(assignment, float_assigned, [Arg::Imm(0); 2]);
                        self.c.memory(k, memory, off, s, address, Arg::Fp(dst));
                        self.simd_result(s, assignment, dst, next)
                    } else if matches!(k, 0x2a | 0x2b) {
                        let dst = self.float_destination(assignment, float_assigned);
                        self.c.memory(k, memory, off, s, address, Arg::Fp(dst));
                        self.vector_result(s, assignment, dst)
                    } else {
                        let dest = if !write && integer { self.destination(assigned) } else { None };
                        self.c.dest = dest;
                        self.c.memory(k, memory, off, s, address, value);
                        self.kept(s, dest)
                    }
                    continue;
                }
                _ if matches!(code, 0x6e | 0x70 | 0x80 | 0x82)
                    && matches!(self.pending.last(), Some((s,Arg::Imm(d))) if *s==before-1 && *d>0) =>
                {
                    let Arg::Imm(d) = self.operand(before - 1, false) else {
                        unreachable!()
                    };
                    let a = self.operand(before - 2, true);
                    let dest = self.destination(assigned);
                    self.c.unsigned_div(code, a, d);
                    self.c.dest = dest;
                    self.c.store(after - 1);
                    self.kept(after - 1, dest);
                    continue;
                }
                Select | TypedSelect { .. }
                    if v.get_operand_type(0) != Some(Some(wasmparser::ValType::V128)) =>
                {
                    let cond = self.operand(before - 1, false);
                    let b = self.operand(before - 2, false);
                    let a = self.operand(before - 3, false);
                    // AArch64 has FCSEL. On x64 use memory operands for
                    // the comparison and conditional move out of the frame.
                    if (arm || matches!((a, b, cond), (Arg::Fp(_), Arg::Slot(_), Arg::Slot(_))))
                        && matches!(
                            v.get_operand_type(0),
                            Some(Some(wasmparser::ValType::F32 | wasmparser::ValType::F64))
                        )
                    {
                        let dst = self.float_destination(assignment, float_assigned);
                        self.c.fp_pick(a, b, cond, dst);
                        self.vector_result(after - 1, assignment, dst);
                        continue;
                    }
                    let dest = if integer { self.destination(assigned) } else { None };
                    self.c.dest = dest;
                    self.c.select_scalar(after - 1, a, b, cond);
                    self.kept(after - 1, dest);
                    continue;
                }
                // A float comparison that only decides a branch: the
                // branch reads the comparison's flags, and no 0 or 1 is
                // made. (An `i32.eqz` between them turns it around.)
                _ if (0x5b..=0x66).contains(&code)
                    && let Some((negate, d)) = match next {
                        [0x0d, d, ..] => Some((false, *d)),
                        [0x45, 0x0d, d, ..] => Some((true, *d)),
                        _ => None,
                    }
                    && d < 128
                    && (d as usize) < self.blocks.len()
                    && self.block(d as u32).args == 0 =>
                {
                    let b = self.operand(before - 1, false);
                    let a = self.operand(before - 2, false);
                    self.c
                        .fp_branch(code, a, b, negate, self.block(d as u32).target);
                    fused = true;
                    continue;
                }
                _ if matches!(code,0x92..=0x95|0xa0..=0xa3|0x5b..=0x66) => {
                    let b = self.operand(before - 1, false);
                    let a = self.operand(before - 2, false);
                    if code < 0x67
                        && next.first() == Some(&0x1b)
                        && before >= locals + 4
                        && v.get_operand_type(1)
                            == Some(Some(if code < 0x61 {
                                wasmparser::ValType::F32
                            } else {
                                wasmparser::ValType::F64
                            }))
                        // (On x64 a constant other than zero for the
                        // second value is taken only in some forms.)
                        && (arm
                            || !matches!(self.pending.last(), Some((i, Arg::Imm(n))) if *i == before - 3 && *n != 0)
                            || {
                                let no = self.pending[self.pending.len() - 1].1;
                                let yes = match self.pending.len().checked_sub(2).map(|p| self.pending[p]) {
                                    Some((i, x)) if i == before - 4 => x,
                                    _ => Arg::Slot(before - 4),
                                };
                                self.c.selects(code, a, b, yes, no)
                            })
                    {
                        let no = self.operand(before - 3, false);
                        let yes = self.operand(before - 4, false);
                        // To the register of the local that the `select`
                        // is assigned to, if there is one.
                        let rest = &next[1..];
                        let to = match set_local(rest).map(local) {
                            Some(Arg::Fp(r)) if r >= first_kept => Some(r),
                            _ => None,
                        };
                        let dst =
                            self.float_destination(matches!(rest.first(), Some(0x21 | 0x22)), to);
                        self.c.fp_select(code, a, b, yes, no, dst);
                        selected = Some(dst);
                    } else if code < 0x67 {
                        let dest = self.destination(assigned);
                        self.c.dest = dest;
                        self.c.fp_compare(after - 1, code, a, b);
                        self.kept(after - 1, dest)
                    } else {
                        let dst = self.float_destination(assignment, float_assigned);
                        self.c.fp_math(code, a, b, dst);
                        let chain = if code < 0xa0 {
                            next.first() == Some(&0x43) && matches!(next.get(5), Some(0x92..=0x95))
                        } else {
                            next.first() == Some(&0x44) && matches!(next.get(9), Some(0xa0..=0xa3))
                        };
                        // XMM0/V0 survives the immediate constant. The following
                        // arithmetic reads this value as its left operand.
                        self.vector_result(after - 1, assignment || chain, dst)
                    }
                    continue;
                }
                _ if matches!(code, 0xa7 | 0xac | 0xad | 0xbc | 0xbe) => {
                    let a = self.operand(before - 1, true);
                    let dest = if integer { self.destination(assigned) } else { None };
                    self.c.dest = dest;
                    self.c.convert(after - 1, code, a);
                    self.kept(after - 1, dest);
                    continue;
                }
                _ => {}
            }
            if matches!(code,0x6a..=0x6c|0x71..=0x78|0x7c..=0x7e|0x83..=0x8a) {
                // Leave both factors pending until the validator has seen
                // the add/sub. The product consumes one fewer virtual slot.
                if arm
                    && matches!(
                        (code, next.first()),
                        (0x6c, Some(0x6a | 0x6b)) | (0x7e, Some(0x7c | 0x7d))
                    )
                    && !matches!(self.pending.as_slice(), [.., (_, Arg::Imm(_)), (_, Arg::Imm(_))])
                {
                    product = true;
                    continue;
                }
                if take(&mut product) {
                    let rhs = self.operand(before, false);
                    let lhs = self.operand(before - 1, false);
                    let acc = self.operand(before - 2, true);
                    let dst = self.destination(assigned);
                    self.c.arm_madd(code, acc, lhs, rhs, dst);
                    if let Some(r) = dst {
                        self.pending.push((after - 1, Arg::Reg(r)));
                    } else {
                        self.c.store(after - 1)
                    }
                    continue;
                }
                let b = self.operand(before - 1, false);
                let a = self.operand(before - 2, true);
                // Fold a constant shift into the next ALU instruction.
                // The validator still sees each original operation.
                if matches!(code, 0x74..=0x76 | 0x86..=0x88)
                    && matches!(a, Arg::Reg(_))
                    && let Arg::Imm(n) = b
                {
                    let wide = code >= 0x80;
                    let add = if wide { 0x7c } else { 0x6a };
                    let kind = match code {
                        0x74 | 0x86 => 0,
                        0x75 | 0x87 => 2,
                        _ => 1,
                    };
                    let amount = n as u32 & if wide { 63 } else { 31 };
                    let logical = |op: u8| (add + 7..=add + 9).contains(&op);
                    let swap = arm
                        && matches!(next, [0x20, i, op, ..] if *i < 128 && (*op == add || logical(*op)));
                    let combine = if arm {
                        next.first()
                            .is_some_and(|&op| op == add || op == add + 1 || logical(op))
                    } else {
                        next.first() == Some(&add)
                            && kind == 0
                            && amount <= 3
                            && matches!(self.pending.last(), Some((i, Arg::Reg(_))) if *i + 1 == after - 1)
                    };
                    if swap || combine {
                        shifted = Some((kind, amount, swap));
                        self.pending.push((after - 1, a));
                        continue;
                    }
                }
                if let (Arg::Imm(x), Arg::Imm(y)) = (a, b)
                    && let Some(val) = fold(code, x, y)
                {
                    self.pending.push((after - 1, Arg::Imm(val)));
                } else {
                    // Keep folding and shift immediates ahead of the register.
                    let b = match b {
                        Arg::Imm(bits) if int_literal == Some(bits)
                            && matches!(code, 0x6a..=0x6c | 0x71..=0x73 | 0x7c..=0x7e | 0x83..=0x85) =>
                            Arg::Reg(int_reg),
                        _ => b,
                    };
                    // (A local in the frame is set from the result register.)
                    let dst = if assignment && assigned.is_none() && self.pending.is_empty() {
                        None
                    } else {
                        self.destination(assigned)
                    };
                    if arm {
                        if let Some((kind, amount, swap)) = shifted.take() {
                            let (lhs, rhs) = if swap { (b, a) } else { (a, b) };
                            self.c.arm_alu(code, lhs, rhs, (kind << 22) | (amount << 10), dst)
                        } else {
                            self.c.arm_alu(code, a, b, 0, dst)
                        }
                        if let Some(r) = dst {
                            self.pending.push((after - 1, Arg::Reg(r)));
                            continue;
                        }
                    } else if let Some((_, scale, _)) = shifted.take() {
                        let (Arg::Reg(base), Arg::Reg(index)) = (a, b) else {
                            unreachable!()
                        };
                        self.c.lea(code == 0x7c, base, index, scale as u8, dst);
                        if let Some(r) = dst {
                            self.pending.push((after - 1, Arg::Reg(r)));
                            continue;
                        }
                    } else {
                        if let Some(r) = dst
                            && self.c.alu_to(code, a, b, r)
                        {
                            self.pending.push((after - 1, Arg::Reg(r)));
                            continue;
                        }
                        self.c.alu(code, a, b);
                        if dst.is_some() {
                            self.c.dest = dst;
                            self.c.store(after - 1);
                            self.kept(after - 1, dst);
                            continue;
                        }
                    }
                    if assignment && self.pending.is_empty() {
                        self.c.top = Some(after - 1)
                    } else {
                        self.c.store(after - 1)
                    }
                }
                continue;
            }
            if (0x45..=0x5a).contains(&code) {
                if fused && code == 0x45 {
                    continue;
                }
                let b = if code == 0x45 || code == 0x50 {
                    Arg::Imm(0)
                } else {
                    self.operand(before - 1, false)
                };
                let a = self.operand(after - 1, true);
                // A comparison that only decides a `select` between two
                // integers: the select reads its flags.
                if !instrument
                    && !matches!(code, 0x45 | 0x50)
                    && next.first() == Some(&0x1b)
                    && before >= locals + 4
                    && matches!(
                        v.get_operand_type(1),
                        Some(Some(wasmparser::ValType::I32 | wasmparser::ValType::I64))
                    )
                {
                    let no = self.operand(before - 3, false);
                    let yes = self.operand(before - 4, false);
                    let to = match set_local(&next[1..]).map(local) {
                        Some(Arg::Reg(r)) => Some(r),
                        _ => None,
                    };
                    let dest = self.destination(to);
                    self.c.dest = dest;
                    self.c.cmp_select(code, a, b, yes, no, before - 4);
                    self.kept(before - 4, dest);
                    picked = true;
                    continue;
                }
                // (Values still pending are above the target block's base:
                // the branch taken leaves them behind, and the `br_if`
                // writes them out on the path that falls through.)
                if matches!(code, 0x45 | 0x50)
                    && let [0x45, 0x0d, d, ..] = next
                    && *d < 128
                    && (*d as usize) < self.blocks.len()
                    && self.block(*d as u32).args == 0
                {
                    self.c
                        .cmp(code + 2, a, b, Some(self.block(*d as u32).target));
                    fused = true;
                    continue;
                }
                if !instrument && bytes.get(1) == Some(&0x0d) {
                    // Keep the flags live across the decoder's next step.
                    if let Some(d) = bytes.get(2)
                        && *d < 128
                        && (*d as usize) < self.blocks.len()
                        && self.block(*d as u32).args == 0
                    {
                        self.c.cmp(code, a, b, Some(self.block(*d as u32).target));
                        fused = true;
                        continue;
                    }
                }
                let dest = self.destination(assigned);
                self.c.dest = dest;
                self.c.cmp(code, a, b, None);
                self.c.store(after - 1);
                self.kept(after - 1, dest);
                continue;
            }
            if (0x5b..=0xc4).contains(&code) || (code == 0xfc && uleb(&mut &bytes[1..]) < 8) {
                let k = if code == 0xfc {
                    0xc5 + uleb(&mut &bytes[1..]) as u8
                } else {
                    code
                };
                let s = after - 1;
                let b = if before > s + 1 {
                    self.operand(s + 1, false)
                } else {
                    Arg::Imm(0)
                };
                let a = self.operand(s, true);
                // A float result waits in a vector register as other
                // float results do, and an integer in an integer one.
                let (dest, float) = if integer {
                    (self.destination(assigned), None)
                } else if assignment {
                    // (The copy scratch register, for the local.set next,
                    // unless that sets a register.)
                    (None, Some(float_assigned.map_or(0, |r| self.float_destination(true, Some(r)))))
                } else if arm {
                    (None, Some(self.vector_destination(false)).filter(|&r| r != 0))
                } else {
                    (None, self.xmm())
                };
                self.c.dest = dest;
                self.c.fdest = float;
                self.c.numeric(k, a, b, s);
                self.kept(s, dest);
                self.float_kept(s, float);
                continue;
            }
            if code == 0xfd {
                let mut tail = &bytes[1..];
                let id = uleb(&mut tail) as u32;
                // LLVM emits these shifts in groups with constant counts. A
                // deferred constant supplies the instruction's immediate.
                if matches!(id, 0xab..=0xad)
                    && let Some(&(slot, Arg::Imm(n))) = self.pending.last()
                    && slot == before - 1
                {
                    self.pending.pop();
                    let a = self.operand(before - 2, false);
                    let dst = self.vector_target(assignment, float_assigned, [Arg::Imm(0); 2]);
                    self.c.shift_i32x4(id, a, n as u32, dst);
                    self.simd_result(after - 1, assignment, dst, next);
                    continue;
                }
                if arm && matches!(id,0x0f..=0x14|0x87..=0x8a|0xa7..=0xaa|0xc7..=0xca) {
                    let a = self.operand(before - 1, true);
                    let dst = self.vector_target(assignment, float_assigned, [Arg::Imm(0); 2]);
                    self.c.arm_vector_unary(id, a, dst);
                    self.simd_result(after - 1, assignment, dst, next);
                    continue;
                }
                if matches!(id,0x0d|0x23|0x24|0x4e|0x50|0x51|0x6e|0x8e|0xae|0xce|0x71|0x91|0xb1|0xd1|0x95|0xe4..=0xe7|0xf0..=0xf3)
                    || (matches!(id, 0x99 | 0xb5) && (arm || self.c.cpu.sse41))
                {
                    let b = self.operand(before - 1, false);
                    let a = self.operand(before - 2, false);
                    if let I8x16Shuffle { lanes } = op {
                        if !self.c.shuffle(a, b, lanes) {
                            self.c.general_shuffle(a, b, lanes, before - 2);
                        }
                        self.simd_result(after - 1, assignment, 0, next);
                    } else {
                        let dst = if !arm && self.c.cpu.avx && id != 0x24 && matches!(a, Arg::Fp(_)) {
                            self.float_destination(assignment, float_assigned)
                        } else {
                            self.vector_target(assignment, float_assigned, [Arg::Imm(0); 2])
                        };
                        self.c.vector_op(id, a, b, dst);
                        self.simd_result(after - 1, assignment, dst, next);
                    }
                    continue;
                }
                if id != 12 {
                    ensure!(id <= 0x113, "unsupported SIMD {id}");
                    let store = matches!(id, 88..=91);
                    let s = if store { after } else { after - 1 };
                    let c = if before >= s + 3 {
                        self.operand(s + 2, false)
                    } else {
                        Arg::Imm(0)
                    };
                    let b = if before >= s + 2 {
                        self.operand(s + 1, false)
                    } else {
                        Arg::Imm(0)
                    };
                    let a = self.operand(s, true);
                    let (offset, lane) = if id < 12 || (84..=93).contains(&id) {
                        uleb(&mut tail);
                        let offset = uleb(&mut tail);
                        (offset, if (84..=91).contains(&id) { tail[0] } else { 0 })
                    } else {
                        (0, if (21..=34).contains(&id) { tail[0] } else { 0 })
                    };
                    let dst = self.vector_target(assignment, float_assigned, [b, c]);
                    // (A lane or a mask taken out as an integer.)
                    let dest = if integer && !store { self.destination(assigned) } else { None };
                    self.c.dest = dest;
                    if self
                        .c
                        .simd(id, [a, b, c], s, lane, offset, dst)
                    {
                        self.simd_result(s, assignment, dst, next)
                    }
                    self.kept(s, dest);
                    continue;
                }
            }
            if matches!(op, MemoryCopy { .. } | MemoryFill { .. }) {
                let n = self.operand(before - 1, false);
                let value = self.operand(before - 2, false);
                let to = self.operand(before - 3, false);
                self.settle(false);
                let id = if matches!(op, MemoryCopy { .. }) { MEMORY_COPY } else { MEMORY_FILL };
                self.c.bulk(id, [to, value, n]);
                continue;
            }
            // A function's one result, if it waits in a register or is a
            // local, goes straight to the slot the caller reads it from.
            let mut placed = false;
            if matches!(op, End)
                && self.blocks.len() == 1
                && sig.results().len() == 1
                && locals > 0
                && let Some(last) = self.pending.last_mut()
                && last.0 == locals
            {
                last.0 = 0;
                placed = true
            }
            // (Nothing, and nothing that waits is written to the frame.)
            if matches!(op, Nop) {
                self.c.spoil(self.c.cpu.spoil);
                continue;
            }
            // A condition dies at its branch. Only the other operands need
            // frame slots at the control-flow boundary.
            let condition = if !fused && matches!(op, BrIf { .. } | BrTable { .. } | If { .. }) {
                Some(self.operand(before - 1, false))
            } else {
                None
            };
            self.settle(
                condition.is_none() && !matches!(op, Call { .. } | End | Br { .. } | Return),
            );
            match op {
                Nop => {}
                Unreachable => self.c.ret(TRAP),
                GlobalGet { global_index } | GlobalSet { global_index } => {
                    let set = matches!(op, GlobalSet { .. });
                    let vector = self.m.vector_globals.get(global_index as usize).is_none_or(|&v| v);
                    self.c.global(set, global_index, if set { before - 1 } else { before }, vector)
                }
                Block { .. } | Loop { .. } | If { .. } | TryTable { .. } => {
                    let frame = v.get_control_frame(0).unwrap();
                    let enter = matches!(op, Loop { .. });
                    let (args, results, vectors) = match frame.block_type {
                        BlockType::Empty => (0, 0, 0),
                        BlockType::Type(t) => (0, 1, if enter { 0 } else { vectors_of(&[t]) }),
                        BlockType::FuncType(i) => {
                            let t = &self.m.types[i as usize];
                            let vectors = vectors_of(if enter { t.params() } else { t.results() });
                            (t.params().len() as u32, t.results().len() as u32, vectors)
                        }
                    };
                    let end = self.c.label();
                    let mut block = crate::compile::Block {
                        base: locals + frame.height as u32,
                        args: results,
                        vectors,
                        target: end,
                        end,
                        otherwise: None,
                        handler: fail,
                    };
                    match op {
                        Loop { .. } => {
                            block.args = args;
                            block.target = self.c.label();
                            self.c.bind(block.target);
                            if self.config.interruptible {
                                self.c.poll_cancel();
                            }
                        }
                        If { .. } => {
                            let skip = self.c.label();
                            block.otherwise = Some(skip);
                            self.c.load(0, condition.unwrap());
                            self.c.test(false, skip)
                        }
                        TryTable { try_table } => {
                            let enter = self.c.label();
                            self.c.jump(enter);
                            block.handler = self.c.label();
                            self.c.bind(block.handler);
                            self.c.check_throw();
                            for catch in try_table.catches {
                                let (tag, label, reference) = match catch {
                                    Clause::One { tag, label } => (tag, label, false),
                                    Clause::OneRef { tag, label } => (tag, label, true),
                                    Clause::All { label } => (u32::MAX, label, false),
                                    Clause::AllRef { label } => (u32::MAX, label, true),
                                };
                                let b = self.block(label);
                                peak = peak.max(b.base + b.args);
                                self.c.helper(
                                    CATCH,
                                    b.base,
                                    tag as u64 | ((reference as u64) << 32),
                                    None,
                                );
                                self.c.catch(b.target);
                            }
                            self.c.jump(fail);
                            self.c.bind(enter)
                        }
                        _ => {}
                    }
                    self.blocks.push(block)
                }
                Else => {
                    let b = self.blocks.last_mut().unwrap();
                    self.c.jump(b.end);
                    self.c.bind(b.otherwise.take().unwrap())
                }
                End => {
                    let b = self.blocks.pop().context("unbalanced function")?;
                    if let Some(s) = b.otherwise {
                        self.c.bind(s)
                    }
                    if !self.blocks.is_empty() {
                        self.c.bind(b.end)
                    } else {
                        // (Falling off the end: a branch here has put
                        // the results in place itself.)
                        for i in 0..b.args {
                            if locals == 0 || placed {
                                break;
                            }
                            if sig.results()[i as usize] == wasmparser::ValType::V128 {
                                self.c.copy(locals + i, i, true)
                            } else {
                                self.c.load(0, Arg::Slot(locals + i));
                                self.c.store(i)
                            }
                        }
                        self.c.bind(b.end);
                        if self.config.debug {
                            self.c.helper(LEAVE, 0, 0, Some(self.c.exit));
                        }
                        self.c.ret(OK)
                    }
                }
                Br { relative_depth } => self.branch(relative_depth, before),
                Return => self.branch(self.blocks.len() as u32 - 1, before),
                BrIf { relative_depth } => {
                    if take(&mut fused) {
                        continue;
                    }
                    self.c.load(0, condition.unwrap());
                    let b = self.block(relative_depth);
                    if b.args == 0 || b.base + b.args == after {
                        self.c.test(true, b.target)
                    } else {
                        let next = self.c.label();
                        self.c.test(false, next);
                        self.branch(relative_depth, after);
                        self.c.bind(next)
                    }
                }
                BrTable { targets } => {
                    self.c.load(0, condition.unwrap());
                    let mut copies = Vec::new();
                    // More than a few targets go through a table of them:
                    // one jump, however many there are.
                    let table = targets.len() >= 4;
                    let mut labels = Vec::with_capacity(if table { targets.len() as usize + 1 } else { 0 });
                    for (i, d) in targets.targets().chain([Ok(targets.default())]).enumerate() {
                        let d = d?;
                        if !table && i as u32 == targets.len() {
                            break;
                        }
                        let b = self.block(d);
                        let label = if b.args == 0 || b.base + b.args == before - 1 {
                            b.target
                        } else {
                            let l = self.c.label();
                            copies.push((l, d));
                            l
                        };
                        if table {
                            labels.push(label)
                        } else {
                            self.c.case(i as u32, label)
                        }
                    }
                    if table {
                        self.c.switch(&labels)
                    } else {
                        self.branch(targets.default(), before - 1)
                    }
                    for (l, d) in copies {
                        self.c.bind(l);
                        self.branch(d, before - 1);
                        // (Each copies its block's results: many targets
                        // of many results are refused here, not after.)
                        ensure!(
                            (self.c.bytes.len() - first) as u64 <= room,
                            "the function's native code is past {room} bytes"
                        );
                    }
                }
                Call { function_index } => {
                    let s = before - self.m.sig(function_index).params().len() as u32;
                    self.c.call(Some(function_index), s, fail);
                }
                CallIndirect {
                    type_index,
                    table_index,
                } => {
                    let s = before - 1 - self.m.types[type_index as usize].params().len() as u32;
                    self.c.table(
                        table_index,
                        before - 1,
                        0x11,
                        self.m.signatures[type_index as usize],
                    );
                    self.c.call(None, s, fail);
                }
                Throw { tag_index } => {
                    let n = self.m.types[self.m.tags[tag_index as usize] as usize]
                        .params()
                        .len();
                    self.c
                        .helper(THROW, before - n as u32, tag_index as u64, None);
                    self.c.jump(fail)
                }
                ThrowRef => {
                    self.c.helper(RETHROW, before - 1, 0, None);
                    self.c.jump(fail)
                }
                RefNull { .. } => {
                    self.c.load(0, Arg::Imm(0));
                    self.c.store(before)
                }
                RefFunc { function_index } => {
                    self.c.load(0, Arg::Imm(function_index as u64 + 1));
                    self.c.store(before)
                }
                RefIsNull => {
                    self.c.cmp(0x45, Arg::Slot(before - 1), Arg::Imm(0), None);
                    self.c.store(before - 1)
                }
                Select | TypedSelect { .. } => {
                    let l = self.c.label();
                    self.c.load(0, Arg::Slot(before - 1));
                    self.c.test(true, l);
                    self.c.copy(before - 2, before - 3, true);
                    self.c.bind(l)
                }

                MemorySize { .. } => self.c.memory_size(before),
                MemoryGrow { .. } => self.c.helper(GROW, after - 1, 0, Some(self.c.exit)),
                TableGet { table } | TableSet { table } | TableSize { table } => {
                    let (op, s) = match op {
                        TableGet { .. } => (0x25, after - 1),
                        TableSet { .. } => (0x26, after),
                        _ => (0x10, before),
                    };
                    self.c
                        .table(table, s, op, 0)
                }
                DataDrop { data_index } => self.c.drop_segment(false, data_index),
                ElemDrop { elem_index } => self.c.drop_segment(true, elem_index),
                _ if code == 0xfc => {
                    let mut tail = &bytes[1..];
                    let id = uleb(&mut tail) as u32;
                    ensure!(id <= 17, "unsupported bulk opcode {id}");
                    let mut arg = if id >= 8 { uleb(&mut tail) } else { 0 };
                    if matches!(id, 12 | 14) {
                        arg |= uleb(&mut tail) << 32
                    }
                    let s = if id == 15 { after - 1 } else { after };
                    self.c.helper(BULK + id, s, arg, Some(self.c.exit))
                }
                _ if code == 0xfe => {
                    let mut tail = &bytes[1..];
                    let id = uleb(&mut tail) as u32;
                    ensure!(id <= 3 || (0x10..=0x4e).contains(&id), "unsupported atomic {id}");
                    let s = if matches!(id, 3 | 0x17..=0x1d) {
                        after
                    } else {
                        after - 1
                    };
                    let off = if id == 3 { 0 } else { memarg(tail) };
                    if id <= 2 {
                        self.c.helper(ATOMIC + id, s, off, Some(self.c.exit))
                    } else {
                        self.c.atomic(id, off, s)
                    }
                }

                _ => bail!("unsupported instruction {op:?} at {pos:#x}"),
            }
        }
        ops.finish()?;
        ensure!(self.blocks.is_empty(), "unterminated function");
        self.reader = ops.into_allocations();
        self.validation = v.into_allocations();
        self.c.finish(peak)
    }
}

// Keep the most frequently used locals in descending priority order.
// Equal scores keep the earlier local first.
fn prefer<T: Ord>(regs: &mut [u32], mut candidate: u32, scores: &[T; 256]) {
    for reg in regs {
        if *reg == u32::MAX {
            *reg = candidate;
            break;
        }
        if scores[candidate as usize] > scores[*reg as usize] {
            std::mem::swap(&mut candidate, reg)
        }
    }
}

/// Which of a block's first 64 arguments are v128: `Translator::branch`
/// moves any past them as if they were.
fn vectors_of(types: &[wasmparser::ValType]) -> u64 {
    types.iter().take(64).enumerate().fold(0, |m, (i, t)| m | u64::from(*t == wasmparser::ValType::V128) << i)
}

// Only skip one-byte local reads, which emit no code. Unknown or padded
// encodings use the normal path. All consumers are still validated normally.
fn consumes_xmm0(mut next: &[u8]) -> bool {
    let mut other = 0;
    while let [0x20, 0..=127, rest @ ..] = next {
        other += 1;
        if other > 2 {
            return false;
        }
        next = rest;
    }
    let id = match next {
        [0xfd, k @ 0..=127, ..] => *k as u32,
        [0xfd, k @ 128..=255, 1, ..] => *k as u32,
        [0xfd, k @ 128..=147, 2, ..] => *k as u32 + 128,
        _ => return false,
    };
    let rhs = match id {
        0x0d
        | 0x0e
        | 0x23..=0x4c
        | 0x4e..=0x51
        | 0x65..=0x66
        | 0x6b..=0x73
        | 0x76..=0x79
        | 0x7b
        | 0x82
        | 0x85..=0x86
        | 0x8b..=0x93
        | 0x95..=0x99
        | 0x9b..=0x9f
        | 0xab..=0xae
        | 0xb1
        | 0xb5..=0xba
        | 0xbc..=0xbf
        | 0xcb..=0xce
        | 0xd1
        | 0xd5..=0xdf
        | 0xe4..=0xeb
        | 0xf0..=0xf7
        | 0x100
        | 0x10d..=0x112 => 1,
        0x52 | 0x105..=0x10c | 0x113 => 2,
        0x4d
        | 0x53
        | 0x5e..=0x64
        | 0x67..=0x6a
        | 0x74
        | 0x75
        | 0x7a
        | 0x7c..=0x81
        | 0x83
        | 0x84
        | 0x87..=0x8a
        | 0x94
        | 0xa0..=0xa4
        | 0xa7..=0xaa
        | 0xc0..=0xc4
        | 0xc7..=0xca
        | 0xe0..=0xe3
        | 0xec..=0xef
        | 0xf8..=0xff
        | 0x101..=0x104 => 0,
        _ => return false,
    };
    other == rhs
}

// Only read immediates already checked by wasmparser, including padded LEBs.
fn uleb(bytes: &mut &[u8]) -> u64 {
    let mut n = 0;
    let mut shift = 0;
    loop {
        let b = bytes[0];
        *bytes = &bytes[1..];
        n |= ((b & 127) as u64) << shift;
        if b < 128 || shift >= 57 {
            return n;
        }
        shift += 7
    }
}
fn memarg(mut bytes: &[u8]) -> u64 {
    uleb(&mut bytes);
    uleb(&mut bytes)
}
fn fold(op: u8, a: u64, b: u64) -> Option<u64> {
    let r = match op {
        0x6a | 0x7c => a.wrapping_add(b),
        0x6b | 0x7d => a.wrapping_sub(b),
        0x6c | 0x7e => a.wrapping_mul(b),
        0x71 | 0x83 => a & b,
        0x72 | 0x84 => a | b,
        0x73 | 0x85 => a ^ b,
        _ => return None,
    };
    Some(if op < 0x7c { r as u32 as u64 } else { r })
}

/// The local that the instruction at the head of `next` sets, if it is a
/// `local.set` or `local.tee` of one of the first 256.
fn set_local(next: &[u8]) -> Option<u32> {
    match next {
        [0x21 | 0x22, i @ 0..=127, ..] => Some(*i as u32),
        [0x21 | 0x22, i @ 128..=255, j @ 0..=1, ..] => Some((*i & 127) as u32 | (*j as u32) << 7),
        _ => None,
    }
}

/// How often a function reads or writes each of its first 256 locals and
/// how often it calls, both counted eight times over for each loop they
/// are in: what decides which locals are worth a register that every
/// call costs a save and a load.
fn weigh(body: &FunctionBody<'_>, arm: bool) -> Result<Weigh> {
    let mut count = Weigh {
        arm,
        ints: Literals::default(),
        fps: Literals::default(),
        uses: [0; 256],
        calls: 0,
        loops: Vec::new(),
        weight: 1,
    };
    let mut reader = body.get_operators_reader()?;
    while !reader.eof() {
        reader.visit_operator(&mut count)?
    }
    Ok(count)
}

// A short list per register class. A missed candidate only costs an
// opportunity to hoist it. Never evict a local to make room for one.
#[derive(Default)]
struct Literals([(u64, u64); 4]);

impl Literals {
    fn add(&mut self, bits: u64, weight: u64) {
        if weight > 1 && bits != 0 {
            for (v, n) in &mut self.0 {
                if *n == 0 || *v == bits {
                    *v = bits;
                    *n += weight;
                    break;
                }
            }
        }
    }
    fn best(&self) -> Option<u64> {
        self.0.iter().filter(|(_, n)| *n >= 8).max_by_key(|(_, n)| n).map(|&(v, _)| v)
    }
}

/// The count of `weigh`, as a visitor: the parser then builds no value
/// for any of the instructions that it passes over.
struct Weigh {
    arm: bool,
    ints: Literals,
    fps: Literals,
    uses: [u64; 256],
    calls: u64,
    /// Whether each open block is a loop, and the weight inside them all.
    loops: Vec<bool>,
    weight: u64,
}

impl Weigh {
    fn int(&mut self, v: u64, wide: bool) {
        if self.weight == 1 {
            return;
        }
        let expensive = if self.arm {
            // Leave cheap MOVZ, MOVN and logical immediates alone.
            let signed = if wide { v as i64 } else { v as i32 as i64 };
            signed.unsigned_abs() > 65535 && v & 0xffff != 0 && Code::arm_mask(v, wide).is_none()
        } else {
            wide && v != v as i32 as i64 as u64
        };
        if expensive {
            self.ints.add(v, self.weight)
        }
    }
    fn float(&mut self, v: u64) {
        if !self.arm || Code::float_immediate(v).is_none() {
            self.fps.add(v, self.weight)
        }
    }
    fn local(&mut self, i: u32) {
        if let Some(n) = self.uses.get_mut(i as usize) {
            *n += self.weight
        }
    }
    fn open(&mut self, a_loop: bool) {
        self.loops.push(a_loop);
        // (Four deep is as hot as this estimate gets.)
        if a_loop && self.weight < 4096 {
            self.weight *= 8
        }
    }
    fn close(&mut self) {
        if self.loops.pop() == Some(true) {
            self.weight = 1 << (3 * self.loops.iter().filter(|&&l| l).count().min(4))
        }
    }
}

macro_rules! weigh {
    ($(@$proposal:ident $op:ident $({ $($arg:ident: $argty:ty),* })? => $visit:ident ($($ann:tt)*))*) => {
        $(fn $visit(&mut self $($(,$arg: $argty)*)?) {
            weigh!(@count self $op $($($arg)*)?)
        })*
    };
    (@count $s:ident LocalGet $i:ident) => { $s.local($i) };
    (@count $s:ident I32Const $v:ident) => { $s.int($v as u32 as u64, false) };
    (@count $s:ident I64Const $v:ident) => { $s.int($v as u64, true) };
    (@count $s:ident F32Const $v:ident) => { $s.float($v.bits() as u64) };
    (@count $s:ident F64Const $v:ident) => { $s.float($v.bits()) };
    (@count $s:ident LocalSet $i:ident) => { $s.local($i) };
    (@count $s:ident LocalTee $i:ident) => { $s.local($i) };
    (@count $s:ident Loop $b:ident) => {{ let _ = $b; $s.open(true) }};
    (@count $s:ident Block $b:ident) => {{ let _ = $b; $s.open(false) }};
    (@count $s:ident If $b:ident) => {{ let _ = $b; $s.open(false) }};
    (@count $s:ident Try $b:ident) => {{ let _ = $b; $s.open(false) }};
    (@count $s:ident TryTable $b:ident) => {{ let _ = $b; $s.open(false) }};
    (@count $s:ident End) => { $s.close() };
    (@count $s:ident Call $($a:ident)*) => {{ $(let _ = $a;)* $s.calls += $s.weight }};
    (@count $s:ident CallIndirect $($a:ident)*) => {{ $(let _ = $a;)* $s.calls += $s.weight }};
    (@count $s:ident ReturnCall $($a:ident)*) => {{ $(let _ = $a;)* $s.calls += $s.weight }};
    (@count $s:ident ReturnCallIndirect $($a:ident)*) => {{ $(let _ = $a;)* $s.calls += $s.weight }};
    (@count $s:ident MemoryGrow $($a:ident)*) => {{ $(let _ = $a;)* $s.calls += $s.weight }};
    (@count $s:ident MemoryCopy $($a:ident)*) => {{ $(let _ = $a;)* $s.calls += $s.weight }};
    (@count $s:ident MemoryFill $($a:ident)*) => {{ $(let _ = $a;)* $s.calls += $s.weight }};
    (@count $s:ident MemoryInit $($a:ident)*) => {{ $(let _ = $a;)* $s.calls += $s.weight }};
    (@count $s:ident Throw $($a:ident)*) => {{ $(let _ = $a;)* $s.calls += $s.weight }};
    (@count $s:ident $op:ident $($a:ident)*) => {{ $(let _ = $a;)* }};
}

impl<'a> wasmparser::VisitOperator<'a> for Weigh {
    type Output = ();
    fn simd_visitor(
        &mut self,
    ) -> Option<&mut dyn wasmparser::VisitSimdOperator<'a, Output = Self::Output>> {
        Some(self)
    }
    wasmparser::for_each_visit_operator!(weigh);
}

impl<'a> wasmparser::VisitSimdOperator<'a> for Weigh {
    wasmparser::for_each_visit_simd_operator!(weigh);
}
