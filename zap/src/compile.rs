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
}

#[derive(Copy, Clone)]
struct Block {
    base: u32,
    args: u32,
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
            validation: Default::default(),
            reader: Default::default(),
        };
        t.c.cpu = cpu;
        let mut starts = Vec::with_capacity(jobs.len());
        t.c.bytes
            .reserve(jobs.iter().map(|j| j.1.as_bytes().len() * 5).sum());
        for Job(f, b) in jobs {
            starts.push(u32::try_from(t.c.bytes.len())?);
            let index = f.index;
            t.function(f, b)
                .with_context(|| format!("function {index}"))?;
        }
        Ok(Self {
            bytes: t.c.bytes,
            sites: t.c.sites,
            lines: t.lines,
            starts,
        })
    }
}

impl Translator<'_> {
    fn flush(&mut self) {
        // A pending vector result lives in the copy scratch register.
        // Spill it before copying any deferred local reads.
        if let Some(&(s, Arg::Fp(0))) = self.pending.last() {
            self.c.vstore(0, s);
            self.pending.pop();
        }
        for (s, src) in self.pending.drain(..) {
            if let Arg::Fp(r) = src {
                self.c.vstore(r, s)
            } else if let Arg::Slot(i) = src {
                self.c.copy(i, s)
            } else {
                self.c.load(0, src);
                self.c.store(s)
            }
        }
    }
    fn operand(&mut self, slot: u32, top: bool) -> Arg {
        if let Some(&(i, v)) = self.pending.last()
            && i == slot
        {
            self.pending.pop();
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
    fn vector_result(&mut self, s: u32, assignment: bool, reg: u8) {
        if assignment || reg != 0 {
            self.pending.push((s, Arg::Fp(reg)))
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
            self.c.copy(sp - b.args + i, b.base + i)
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
        let mut peak = locals.max(sig.results().len() as u32);
        let params = sig.params().len() as u32;
        let mut ops = OperatorsReader::new_with_allocs(reader, take(&mut self.reader));
        let data = body.as_bytes();
        let start = body.range().start;
        let arm = self.c.target == Target::Aarch64Linux;
        let mut gprs = [u32::MAX; 8];
        let registers = &mut gprs[..if arm { 8 } else { 4 }];
        let mut vectors = [u32::MAX; 12];
        // This cheap hint only decides whether saving callee-saved registers
        // is worthwhile. A coincidental byte pattern is harmless.
        if !instrument && locals > 0 && data.len() >= 24 && data.windows(2).any(|b| b == [3, 0x40])
        {
            // Count likely one-byte local indices. This is only a priority
            // estimate; every index used for codegen comes from the validator.
            let mut heat = [0u32; 64];
            for pair in data.windows(2) {
                if (0x20..=0x22).contains(&pair[0]) && pair[1] < 64 {
                    heat[pair[1] as usize] += 1
                }
            }
            for i in 0..locals.min(64) {
                if !matches!(
                    v.get_local_type(i),
                    Some(wasmparser::ValType::I32 | wasmparser::ValType::I64)
                ) {
                    continue;
                }
                let mut candidate = i;
                if heat[i as usize] == 0 {
                    continue;
                }
                for reg in registers.iter_mut() {
                    if *reg == u32::MAX {
                        *reg = candidate;
                        break;
                    }
                    if heat[candidate as usize] > heat[*reg as usize] {
                        std::mem::swap(&mut candidate, reg)
                    }
                }
            }
            if data.len() <= 1024 {
                for (dst, i) in vectors.iter_mut().take(if arm { 12 } else { 4 }).zip(
                    (0..locals.min(64)).filter(|&i| {
                        matches!(
                            v.get_local_type(i),
                            Some(
                                wasmparser::ValType::V128
                                    | wasmparser::ValType::F32
                                    | wasmparser::ValType::F64
                            )
                        )
                    }),
                ) {
                    *dst = i
                }
            }
        }
        self.c.cached = registers.iter().take_while(|&&r| r != u32::MAX).count();
        // One cache line for the likely locals. 0..8 are integer registers,
        // 8 and above encode vector registers. Other locals stay in the frame.
        let mut locations = [u8::MAX; 64];
        for (r, &i) in registers.iter().enumerate().take(self.c.cached) {
            locations[i as usize] = r as u8;
        }
        for (r, &i) in vectors
            .iter()
            .enumerate()
            .take_while(|&(_, &i)| i != u32::MAX)
        {
            locations[i as usize] = 8 + Code::vector_register(r);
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
        self.c.begin();
        self.c.function = Some(index);
        self.c.locations = self.config.address_map;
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
        self.blocks.push(crate::compile::Block {
            base: locals,
            args: sig.results().len() as u32,
            target: end,
            end,
            otherwise: None,
            handler: self.c.exit,
        });
        if locals > params {
            if locals - params <= 3 {
                self.c.clear_locals(params, locals)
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
        self.c.spill(false);
        let mut skipped = 0u32;
        let mut fused = false;
        let mut selected = false;
        let mut shifted = None;
        let mut canonical = 0;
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
                    MemoryCopy { .. } => Some(BULK + 10),
                    MemoryFill { .. } => Some(BULK + 11),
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
            let fail = self.block(0).handler;
            match op {
                LocalGet { local_index } => {
                    self.pending.push((before, local(local_index)));
                    continue;
                }
                LocalSet { local_index } | LocalTee { local_index } => {
                    let dst = local(local_index);
                    // Materialize aliases before overwriting their source.
                    // (And any long run of operands not yet written: each
                    // assignment looks through them all, which a function
                    // of 200,000 of them made fifty seconds of compiling.)
                    if self.pending.len() > 64 || self.pending.iter().any(|&(i, x)| {
                        i != before - 1
                            && match (x, dst) {
                                (Arg::Slot(i), Arg::Slot(j)) => i == j,
                                (Arg::Reg(i), Arg::Reg(j)) | (Arg::Fp(i), Arg::Fp(j)) => i == j,
                                _ => false,
                            }
                    }) {
                        self.flush()
                    }
                    let vector = v.get_local_type(local_index) == Some(wasmparser::ValType::V128);
                    let src = self.operand(before - 1, !vector);
                    match dst {
                        Arg::Reg(r) => self.c.cache(r, src),
                        Arg::Fp(r) => self.c.vload(r, src),
                        _ if vector => match src {
                            Arg::Slot(i) => self.c.copy(i, local_index),
                            Arg::Fp(r) => self.c.vstore(r, local_index),
                            _ => bail!("bad vector operand"),
                        },
                        _ => {
                            self.c.load(0, src);
                            self.c.store(local_index)
                        }
                    }
                    if code == 0x22 {
                        self.pending.push((before - 1, dst))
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
                    self.pending.push((before, Arg::Imm(value.bits() as u64)));
                    continue;
                }
                F64Const { value } => {
                    self.pending.push((before, Arg::Imm(value.bits())));
                    continue;
                }
                Drop => {
                    self.operand(before - 1, false);
                    continue;
                }
                Select if take(&mut selected) => {
                    self.vector_result(after - 1, assignment, 0);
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
                        let dst = self.vector_destination(assignment);
                        self.c.memory(k, memory, off, s, address, Arg::Fp(dst));
                        self.simd_result(s, assignment, dst, next)
                    } else {
                        self.c.memory(k, memory, off, s, address, value)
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
                    self.c.unsigned_div(code, a, d);
                    self.c.store(after - 1);
                    continue;
                }
                Select | TypedSelect { .. }
                    if v.get_operand_type(0) != Some(Some(wasmparser::ValType::V128)) =>
                {
                    let cond = self.operand(before - 1, false);
                    let b = self.operand(before - 2, false);
                    let a = self.operand(before - 3, false);
                    self.c.select_scalar(after - 1, a, b, cond);
                    continue;
                }
                _ if matches!(code,0x92..=0x95|0xa0..=0xa3|0x5d..=0x60|0x63..=0x66) => {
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
                        && !matches!(self.pending.last(),Some((i,Arg::Imm(_))) if *i==before-3)
                    {
                        let no = self.operand(before - 3, false);
                        let yes = self.operand(before - 4, false);
                        self.c.fp_select(code, a, b, yes, no);
                        selected = true;
                    } else if code < 0x67 {
                        self.c.fp_compare(after - 1, code, a, b)
                    } else {
                        let dst = self.vector_destination(assignment);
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
                    self.c.convert(after - 1, code, a);
                    continue;
                }
                _ => {}
            }
            if matches!(code,0x6a..=0x6c|0x71..=0x78|0x7c..=0x7e|0x83..=0x8a) {
                let b = self.operand(before - 1, false);
                let a = self.operand(before - 2, true);
                // The next two instructions consume this shifted register.
                // Both still pass through the validator before any code runs.
                if arm
                    && matches!(code,0x74..=0x76|0x86..=0x88)
                    && matches!(a, Arg::Reg(_))
                    && let Arg::Imm(n) = b
                    && let [0x20, i, op, ..] = next
                    && *i < 128
                    && (if code < 0x80 {
                        matches!(op, 0x71..=0x73)
                    } else {
                        matches!(op, 0x83..=0x85)
                    })
                {
                    let kind = match code {
                        0x74 | 0x86 => 0,
                        0x75 | 0x87 => 2,
                        _ => 1,
                    };
                    let amount = n as u32 & if code < 0x80 { 31 } else { 63 };
                    shifted = Some((kind << 22) | (amount << 10));
                    self.pending.push((after - 1, a));
                    continue;
                }
                if let (Arg::Imm(x), Arg::Imm(y)) = (a, b)
                    && let Some(val) = fold(code, x, y)
                {
                    self.pending.push((after - 1, Arg::Imm(val)));
                } else {
                    if arm {
                        let dst = if assignment
                            && self.pending.is_empty()
                            && let Some(&i) = next.get(1)
                            && i < 128
                            && let Arg::Reg(r) = local(i as u32)
                        {
                            Some(r)
                        } else {
                            None
                        };
                        if let Some(bits) = shifted.take() {
                            self.c.arm_alu(code, b, a, bits, dst)
                        } else {
                            self.c.arm_alu(code, a, b, 0, dst)
                        }
                        if let Some(r) = dst {
                            self.pending.push((after - 1, Arg::Reg(r)));
                            continue;
                        }
                    } else {
                        self.c.alu(code, a, b)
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
                if matches!(code, 0x45 | 0x50)
                    && self.pending.is_empty()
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
                if !instrument && bytes.get(1) == Some(&0x0d) && self.pending.is_empty() {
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
                self.c.cmp(code, a, b, None);
                self.c.store(after - 1);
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
                self.c.numeric(k, a, b, s);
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
                    let dst = self.vector_destination(assignment);
                    self.c.shift_i32x4(id, a, n as u32, dst);
                    self.simd_result(after - 1, assignment, dst, next);
                    continue;
                }
                if arm && matches!(id,0x0f..=0x14|0x87..=0x8a|0xa7..=0xaa|0xc7..=0xca) {
                    let a = self.operand(before - 1, true);
                    let dst = self.vector_destination(assignment);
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
                        let dst = self.vector_destination(assignment);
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
                    let dst = self.vector_destination(assignment);
                    if self
                        .c
                        .simd(id, [a, b, c], s, lane, offset, dst)
                    {
                        self.simd_result(s, assignment, dst, next)
                    }
                    continue;
                }
            }
            self.flush();
            match op {
                Nop => {}
                Unreachable => self.c.ret(TRAP),
                GlobalGet { global_index } => self.c.global(false, global_index, before),
                GlobalSet { global_index } => self.c.global(true, global_index, before - 1),
                Block { .. } | Loop { .. } | If { .. } | TryTable { .. } => {
                    let frame = v.get_control_frame(0).unwrap();
                    let (args, results) = match frame.block_type {
                        BlockType::Empty => (0, 0),
                        BlockType::Type(_) => (0, 1),
                        BlockType::FuncType(i) => {
                            let t = &self.m.types[i as usize];
                            (t.params().len() as u32, t.results().len() as u32)
                        }
                    };
                    let end = self.c.label();
                    let mut block = crate::compile::Block {
                        base: locals + frame.height as u32,
                        args: results,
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
                            self.c.load(0, Arg::Slot(before - 1));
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
                    self.c.bind(b.end);
                    if self.blocks.is_empty() {
                        for i in 0..b.args {
                            if locals == 0 {
                                break;
                            }
                            if sig.results()[i as usize] == wasmparser::ValType::V128 {
                                self.c.copy(locals + i, i)
                            } else {
                                self.c.load(0, Arg::Slot(locals + i));
                                self.c.store(i)
                            }
                        }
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
                    self.c.load(0, Arg::Slot(before - 1));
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
                    self.c.load(0, Arg::Slot(before - 1));
                    let mut copies = Vec::new();
                    for (i, d) in targets.targets().enumerate() {
                        let d = d?;
                        let b = self.block(d);
                        let label = if b.args == 0 || b.base + b.args == before - 1 {
                            b.target
                        } else {
                            let l = self.c.label();
                            copies.push((l, d));
                            l
                        };
                        self.c.case(i as u32, label);
                    }
                    self.branch(targets.default(), before - 1);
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
                    self.c.copy(before - 2, before - 3);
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
