//! Encoders for the common register machine. RBX/X19 holds the value frame,
//! RBP/X20 the instance. Native return addresses never enter guest memory.
//!
//! # Registers a lowering may use
//!
//! The translator leaves values in registers across the instructions it
//! lowers without writing them to the frame first (those before the
//! `flush` in `Translator::function`). A lowering that writes a register
//! it does not own here corrupts such a value, and nothing reports it:
//! the game computes something else. This table is the rule for every
//! encoder in this module and the modules under it. `Code::gpr`,
//! `Code::xr`, `Code::temps` and `Code::vector_register` hold the same
//! numbers, and a change to either is a change to both.
//!
//! | | x64 | AArch64 |
//! | --- | --- | --- |
//! | Free to a lowering | rax, rcx, rdx, r8, xmm0, xmm1 | x9 to x13, x16, v0, v1, v6, v7 |
//! | Free only around a runtime call | rdi on Linux | x0 to x2 |
//! | Integer results waiting for their use | r9 to r11 | x3 to x7, x14, x15 |
//! | Integer locals | r12 to r15, also rdi on Windows | x21 to x28 |
//! | Float and vector results waiting for their use | xmm2 to xmm5 | v24 to v31 |
//! | Float and vector locals | xmm6 to xmm15 | v2 to v5, v16 to v23, d8 to d15 |
//! | The frame, the instance and the memory | rbx, rbp, rsi | x19, x20, x8 |
//! | The address in memory that one integer local points to | | x17 |
//! | Never | | x18, x29 |
//!
//! - A lowering writes the registers of the first row and the register it
//!   was given for its result. It may read an operand from any other, and
//!   only `Code::call`, `Code::helper` and `Code::bulk` write the second row.
//!   `Code::bulk` also writes the last argument into r9 on Windows or
//!   x3 on AArch64 after consuming all the other pending values.
//! - On x64 a sequence that needs one of xmm2 to xmm5 puts `scratch`
//!   around its use, which saves whatever is there. Its operands are read
//!   into xmm0 and xmm1 first.
//! - rsi/x8 holds the address of the memory, which never changes. On
//!   Windows every callee keeps rsi. On Linux and AArch64 a call does
//!   not, and passes an argument in it besides: `Code::returned` loads
//!   it again after each call of the runtime, and nothing else writes it.
//!   A compiled function returns with it loaded when it returns `OK`, so
//!   `Code::call` does not load it again; where a call fails, the code
//!   that follows calls the runtime before it reads memory.
//! - On AArch64 a local's register may be the destination of a vector
//!   result: the sequence then reads its other operands before it writes
//!   the result (`Translator::vector_target`).
//! - x17 is written by `Code::address` alone, and `Code::near` says which
//!   local's address it holds and how far from it the memory is known to
//!   reach. A label, a call and `Code::forget`, which `local.set` and
//!   `local.tee` of that local call, end what it says: a way to write a
//!   local's register that passes none of them makes a store go to the
//!   local's old address, or go unchecked.
//! - On Windows a function saves the registers among xmm6 to xmm15 that
//!   hold its locals, rsi and any rdi local. The table in `unwind.rs` describes
//!   those bytes to the system. A change to one is a change to the other.
//! - The "never" registers belong to the caller, and no prologue saves them.
//! - A lowering that changes rax/x9 clears `top` or ends in `store`:
//!   `top` says which value that register still holds.
//! - `Config::canary` checks these rules as the code runs. Between two
//!   instructions it marks each register of waiting integer results that
//!   holds none, copies each waiting integer and float to its frame slot,
//!   and after the next instruction traps (`CANARY`) if a mark or a value
//!   that still waits has changed, or if x17 is not the address `near`
//!   says it is. It sees only the instructions that run: `ZAP_CANARY=1`
//!   turns it on for every engine the tests make, `bench --canary` for
//!   the kernels, and a player built with the `canary` feature compiles
//!   a cartridge with it when `ZEUS_ZAP_CANARY=1`. It does not check the
//!   float registers that hold no waiting value, nor the locals.
//! - A new register for waiting results is first shown to be unused: by
//!   reading these modules, and by disassembling a large cartridge for
//!   the target (`cargo run -p zap --release --example bench -- --target
//!   aarch64-linux --compile game.wasm --dump code.bin`).
use crate::Target;
use anyhow::{Result, ensure};

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Arg {
    Slot(u32),
    Imm(u64),
    Reg(u8),
    Fp(u8),
    Top,
}
pub(crate) const OK: u32 = 0;
pub(crate) const TRAP: u32 = 1;
pub(crate) const STACK: u32 = 2;
pub(crate) const BOUNDS: u32 = 3;
pub(crate) const ERROR: u32 = 4;
pub(crate) const THROWN: u32 = 5;

mod scalar;
mod state;
mod vectors;

/// The local in integer register `reg` (x21..x28) points to memory that
/// is in bounds for `end` bytes, and with `held` x17 is the address it
/// points to.
#[derive(Clone, Copy)]
struct Near {
    reg: u32,
    end: u64,
    held: bool,
}

#[derive(Default, Clone, Copy)]
pub(crate) struct Cpu {
    pub ssse3: bool,
    pub sse41: bool,
    pub sse42: bool,
    pub avx2: bool,
    pub dotprod: bool,
    pub avx512dq: bool,
    pub avx512vl: bool,
    pub vbmi: bool,
    pub avx: bool,
    pub bitalg: bool,
    pub popcnt: bool,
    pub lzcnt: bool,
    pub bmi1: bool,
    pub lse: bool,
    /// For the test of `Config::canary`: a `nop` breaks a rule (see
    /// `Code::spoil`).
    pub spoil: u8,
}
impl Cpu {
    pub fn detect(target: Target) -> Self {
        if target != Target::host() {
            return Self::default();
        }
        #[cfg(target_arch = "x86_64")]
        return Self {
            ssse3: std::is_x86_feature_detected!("ssse3"),
            sse41: std::is_x86_feature_detected!("sse4.1"),
            sse42: std::is_x86_feature_detected!("sse4.2"),
            avx2: std::is_x86_feature_detected!("avx2"),
            popcnt: std::is_x86_feature_detected!("popcnt"),
            lzcnt: std::is_x86_feature_detected!("lzcnt"),
            bmi1: std::is_x86_feature_detected!("bmi1"),
            avx512vl: std::is_x86_feature_detected!("avx512vl")
                && std::is_x86_feature_detected!("avx512f"),
            vbmi: std::is_x86_feature_detected!("avx512vl")
                && std::is_x86_feature_detected!("avx512bw")
                && std::is_x86_feature_detected!("avx512vbmi"),
            avx512dq: std::is_x86_feature_detected!("avx512vl")
                && std::is_x86_feature_detected!("avx512dq"),
            avx: std::is_x86_feature_detected!("avx"),
            bitalg: std::is_x86_feature_detected!("avx512vl")
                && std::is_x86_feature_detected!("avx512bw")
                && std::is_x86_feature_detected!("avx512bitalg"),
            ..Self::default()
        };
        #[cfg(target_arch = "aarch64")]
        Self {
            dotprod: std::arch::is_aarch64_feature_detected!("dotprod"),
            lse: std::arch::is_aarch64_feature_detected!("lse"),
            ..Self::default()
        }
    }
}

// These branch targets are emitted once per function, only if referenced.
pub(crate) const DIV_ZERO: u32 = 6;
pub(crate) const OVERFLOW: u32 = 7;
pub(crate) const BAD_CONVERSION: u32 = 8;
pub(crate) const UNALIGNED: u32 = 9;
pub(crate) const TABLE_BOUNDS: u32 = 10;
pub(crate) const INVALID_CALL: u32 = 11;
pub(crate) const BAD_SIGNATURE: u32 = 12;
/// With `Config::canary`: a register was not what the compiler took it
/// to be.
pub(crate) const CANARY: u32 = 13;
/// What a scratch register with no waiting value holds under
/// `Config::canary`.
const UNUSED: u64 = 0x5a17_c0de;
pub(crate) type Label = usize;
/// In `Code::top`, an integer register (the number in an `Arg::Reg`)
/// and not a slot.
const HELD: u32 = 1 << 31;
pub(crate) struct Code {
    #[cfg(test)]
    pub service: Option<u32>,
    pub cpu: Cpu,
    traps: [Option<Label>; 8],
    pub bytes: Vec<u8>,
    pub target: Target,
    pub function: Option<u32>,
    pub unguarded: bool,
    pub guard_pages: bool,
    pub rom: bool,
    pub sparse: bool,
    /// How many functions the module has, its imports among them: no
    /// table's entry calls another.
    pub functions: u32,
    pub sites: Vec<(u32, u32)>,
    first_site: usize,
    /// Whether a call of a function known by its number is a branch to
    /// it, and where the distance of each such branch goes once every
    /// function has its place: the position, and the function called.
    pub linked: bool,
    pub calls: Vec<(u32, u32)>,
    pub locations: bool,
    labels: Vec<usize>,
    /// Where a branch's offset goes, its target, and whether the branch is
    /// the far half of a conditional pair on AArch64 (see `finish`).
    fixups: Vec<(usize, Label, bool)>,
    /// AArch64 conditional branches forward in their one-instruction
    /// form, and where each goes.
    shorts: Vec<(usize, Label)>,
    /// Write such branches in the form that reaches any distance.
    pub long: bool,
    /// The function just finished had one that did not reach.
    pub far: bool,
    /// The entries of jump tables: where one is, its target, and where
    /// its table starts, which the entry counts from.
    entries: Vec<(usize, Label, usize)>,
    /// On x64 the tables still to be written after the function's last
    /// instruction, each by its label and its targets' place in `cases`.
    tables: Vec<(Label, usize)>,
    cases: Vec<Label>,
    /// Counts the calls made, of compiled code and of helpers: between
    /// two instructions with the same count, nothing outside this code
    /// wrote a register.
    pub epoch: u64,
    /// On AArch64, what the accesses so far in this straight run have
    /// shown of the memory at one local.
    near: Option<Near>,
    /// The register that `address` left the address in for `memory`,
    /// and whether the access is to add its offset itself.
    via: u32,
    scaled: bool,
    pub exit: Label,
    pub done: Label,
    pub bounds: Label,
    stack: Label,
    frame_patch: usize,
    /// The slot, or with `HELD` the scratch register, whose value the
    /// result register also holds.
    pub top: Option<u32>,
    /// Where the instruction being lowered puts an integer result in
    /// place of its slot: the number of an `Arg::Reg`. `store` takes it.
    pub dest: Option<u8>,
    /// The result is already in `dest`: the next `store` has nothing to do.
    direct: bool,
    /// As `dest`, the vector register for a float result of `numeric`.
    pub fdest: Option<u8>,
    pub cached: usize,
    /// How many registers that a call keeps hold float locals, and so are
    /// saved once, unlike `vectors`: of d8..d15 on AArch64, whose low
    /// halves are kept, and of xmm6..xmm15 on Windows, kept whole.
    pub floats: usize,
    pub vectors: [u32; 14],
    /// Set by `address` when it leaves the index of a guarded access in
    /// its register (rax on x64) for the access itself to add to the base.
    index: Option<u32>,
}

impl Code {
    pub fn new(target: Target) -> Self {
        Self {
            target,
            #[cfg(test)]
            service: None,
            cpu: Cpu::default(),
            traps: [None; 8],
            function: None,
            unguarded: false,
            guard_pages: false,
            rom: false,
            sparse: false,
            functions: 0,
            sites: vec![],
            first_site: 0,
            linked: false,
            calls: vec![],
            locations: false,
            bytes: Vec::new(),
            labels: vec![],
            fixups: vec![],
            shorts: vec![],
            long: false,
            far: false,
            entries: vec![],
            tables: vec![],
            cases: vec![],
            epoch: 0,
            near: None,
            via: 10,
            scaled: false,
            exit: 0,
            done: 0,
            bounds: 0,
            stack: 0,
            frame_patch: 0,
            top: None,
            dest: None,
            direct: false,
            fdest: None,
            cached: 0,
            floats: 0,
            vectors: [u32::MAX; 14],
            index: None,
        }
    }
    /// The AArch64 register of `Arg::Reg(r)`. x21..x28 hold locals. The
    /// others are scratch: no instruction's lowering uses them (see the
    /// table at the head of this module), and a value is in one only
    /// between two calls.
    fn gpr(r: u8) -> u32 {
        if r < 8 { 21 + r as u32 } else { [3, 4, 5, 6, 7, 14, 15][r as usize - 8] }
    }
    /// ModR/M register number and REX extension bits for an Arg::Reg.
    /// Locals 0..3 are r12..r15, 4 is rdi (Windows only), and temps
    /// 5..7 are r9..r11. R8 is always available to a lowering.
    fn xr(r: u8) -> u8 {
        if r == 4 { 7 } else { (r + 4) & 7 }
    }
    fn xreg(r: u8) -> u8 {
        Self::xr(r) | (Self::rex_b(r) << 3)
    }
    fn rex_b(r: u8) -> u8 {
        u8::from(r != 4)
    }
    fn rex_r(r: u8) -> u8 {
        Self::rex_b(r) << 2
    }
    /// The scratch registers, as numbers of an `Arg::Reg`.
    pub fn temps(&self) -> std::ops::Range<u8> {
        if self.arm() { 8..15 } else { 5..8 }
    }
    /// The register to compute an integer result in: `dest`
    /// if the instruction was given one, which the `store` that follows
    /// then leaves alone.
    fn xout(&mut self) -> u8 {
        if let Some(r) = self.dest.take() {
            self.direct = true;
            Self::xreg(r)
        } else {
            0
        }
    }
    fn out(&mut self) -> u32 {
        match self.dest.take() {
            Some(r) => {
                self.direct = true;
                Self::gpr(r)
            }
            None => 9,
        }
    }
    /// Ends an instruction that was given `dest`: whether its result is there.
    pub fn placed(&mut self) -> bool {
        self.direct = false;
        self.dest.take().is_none()
    }
    #[inline]
    fn arm(&self) -> bool {
        self.target == Target::Aarch64Linux
    }
    #[inline]
    fn win(&self) -> bool {
        self.target == Target::X64Windows
    }
    #[inline]
    fn x(&mut self, s: &[u8]) {
        self.bytes.extend_from_slice(s)
    }
    #[inline]
    fn w(&mut self, v: u32) {
        self.x(&v.to_le_bytes())
    }
    fn patch(&mut self, p: usize, v: u32) {
        self.bytes[p..p + 4].copy_from_slice(&v.to_le_bytes())
    }
    pub fn label(&mut self) -> Label {
        self.labels.push(usize::MAX);
        self.labels.len() - 1
    }
    pub fn bind(&mut self, l: Label) {
        self.top = None;
        self.near = None;
        self.labels[l] = self.bytes.len()
    }
    fn rel(&mut self, l: Label) {
        self.fixups.push((self.bytes.len(), l, false));
        self.w(0)
    }
    pub fn jump(&mut self, l: Label) {
        if !self.arm() {
            self.x(&[0xe9])
        }
        self.rel(l);
        self.top = None;
    }
    // B.cond and CBZ/CBNZ have the same 19-bit displacement. A forward
    // branch out of range retries the function with long branches.
    fn arm_branch(&mut self, ins: u32, l: Label) {
        if let Some(delta) = self.bytes.len().checked_sub(self.labels[l])
            && delta <= 1 << 20
        {
            self.w(ins | ((0u32.wrapping_sub(delta as u32) >> 2 & 0x7ffff) << 5));
        } else if !self.long {
            self.shorts.push((self.bytes.len(), l));
            self.w(ins);
        } else {
            // Invert the condition to skip an unconditional branch. Only
            // B.cond pairs participate in the late relaxation in finish.
            let flags = ins & 0xff000000 == 0x54000000;
            self.w((ins ^ if flags { 1 } else { 1 << 24 }) | (2 << 5));
            self.fixups.push((self.bytes.len(), l, flags));
            self.w(0);
        }
    }
    // x86 condition code and its equivalent in the ARM flags.
    fn cond(&mut self, x: u8, a: u32, l: Label) {
        if self.arm() {
            self.arm_branch(0x54000000 | a, l)
        } else {
            self.x(&[15, 0x80 + x]);
            self.rel(l)
        }
    }
    fn zero_branch(&mut self, r: u32, wide: bool, nonzero: bool, l: Label) {
        self.arm_branch(
            0x34000000 | ((wide as u32) << 31) | ((nonzero as u32) << 24) | r,
            l,
        )
    }
    pub fn test(&mut self, nonzero: bool, l: Label) {
        if self.arm() {
            self.zero_branch(9, false, nonzero, l)
        } else {
            self.x(&[0x85, 0xc0]);
            self.cond(4 + nonzero as u8, nonzero as u32, l)
        }
    }
    fn status(&mut self, l: Label) {
        if self.arm() {
            self.zero_branch(0, false, true, l)
        } else {
            self.test(true, l)
        }
    }
    pub fn case(&mut self, n: u32, l: Label) {
        if self.arm() {
            self.ai(10, n as u64);
            self.w(0x6b0a013f)
        } else {
            self.x(&[0x3d]);
            self.w(n)
        }
        self.cond(4, 0, l)
    }
    /// A `br_table` of many targets: jumps to `labels[index]`, the index
    /// in the result register, and to the last label for any index past
    /// the others. The index is limited by a conditional move and not a
    /// branch, so no guess of the processor's reads past the table.
    pub fn switch(&mut self, labels: &[Label]) {
        let last = labels.len() as u32 - 1;
        if self.arm() {
            self.ai(10, last as u64);
            self.w(0x6b0a013f); // cmp w9,w10
            self.w(0x1a8a3129); // csel w9,w9,w10,cc
            self.w(0x1000008a); // adr x10,table
            self.w(0xb8a9594b); // ldrsw x11,[x10,w9,uxtw #2]
            self.w(0x8b0b014a); // add x10,x10,x11
            self.w(0xd61f0140); // br x10
        } else {
            self.x(&[0xb9]); // mov ecx,last
            self.w(last);
            self.x(&[0x39, 0xc8, 0x0f, 0x43, 0xc1]); // cmp eax,ecx; cmovae eax,ecx
            // The table goes after the function's code: bytes that are
            // not instructions, right behind a jump, are decoded as if
            // they were, and that costs the jump its speed.
            let table = self.label();
            self.x(&[0x48, 0x8d, 0x15]); // lea rdx,[table]
            self.rel(table);
            self.x(&[0x48, 0x63, 0x04, 0x82]); // movsxd rax,dword [rdx+rax*4]
            self.x(&[0x48, 0x01, 0xd0, 0xff, 0xe0]); // add rax,rdx; jmp rax
            self.tables.push((table, self.cases.len()));
            self.cases.extend_from_slice(labels);
            self.top = None;
            return;
        }
        let table = self.bytes.len();
        for &l in labels {
            self.entries.push((self.bytes.len(), l, table));
            self.w(0)
        }
        self.top = None;
    }
    /// A constant in the fewest moves: the first sets every other
    /// sixteen bits to zeros (MOVZ) or to ones (MOVN), whichever leaves
    /// fewer to fill in.
    fn ai(&mut self, reg: u32, v: u64) {
        let part = |v: u64, i: u32| ((v >> (i * 16)) & 65535) as u32;
        // (A value of 32 bits with ones in one half: MOVN to the low
        // word, which clears the high one.)
        if v <= u32::MAX as u64 && v > 65535 {
            let low = !v & 0xffff_ffff;
            if let Some(i) = (0..2).find(|i| part(low, 1 - *i) == 0) {
                self.w(0x12800000 | (i << 21) | (part(low, i) << 5) | reg);
                return;
            }
        }
        let zeros = (0..4).filter(|i| part(v, *i) == 0).count();
        let ones = (0..4).filter(|i| part(v, *i) == 65535).count();
        if zeros.max(ones) < 3 && reg != 31 {
            let wide = v > u32::MAX as u64;
            if let Some(imm) = Self::arm_mask(v, wide) {
                self.w(0x320003e0 | ((wide as u32) << 31) | imm | reg); // orr rd,zr,#imm
                return;
            }
        }
        let inverted = ones > zeros;
        let fill = if inverted { !v } else { v };
        let mut first = true;
        for i in 0..4 {
            let p = part(fill, i);
            if p == 0 && !(first && i == 3) {
                continue;
            }
            if first {
                let ins = if inverted { 0x92800000 } else { 0xd2800000 };
                self.w(ins | (i << 21) | (p << 5) | reg);
                first = false
            } else {
                self.w(0xf2800000 | (i << 21) | (part(v, i) << 5) | reg)
            }
        }
    }
    fn xi(&mut self, reg: u8, v: u64) {
        if v <= u32::MAX as u64 {
            if reg >= 8 {
                self.x(&[0x41])
            }
            self.x(&[0xb8 + (reg & 7)]);
            self.w(v as u32)
        } else {
            self.x(&[0x48 + (reg >> 3), 0xb8 + (reg & 7)]);
            self.x(&v.to_le_bytes())
        }
    }
    fn addr(&mut self, reg: u32, base: u32, off: u32) {
        if off < 4096 {
            self.w(0x91000000 | (off << 10) | (base << 5) | reg)
        } else {
            self.ai(16, off as u64);
            self.w(0x8b100000 | (base << 5) | reg)
        }
    }
    fn amem(&mut self, ins: u32, reg: u32, base: u32, off: u32, scale: u32) {
        if off >> scale < 4096 {
            self.w(ins | ((off >> scale) << 10) | (base << 5) | reg)
        } else {
            self.addr(16, base, off);
            self.w(ins | (16 << 5) | reg)
        }
    }
    fn xm(&mut self, reg: u8, base: u8, off: u32) {
        let m = (reg << 3) | base;
        if off == 0 && base != 5 {
            self.x(&[m])
        } else if off <= 127 {
            self.x(&[0x40 | m, off as u8])
        } else {
            self.x(&[0x80 | m]);
            self.w(off)
        }
    }
    /// An SSE instruction of x64 between vector register `reg` and `rm`,
    /// another or a frame slot: `prefix` if not zero, the REX byte that
    /// xmm8 and above need, then 0F and `op` (0F 38 for one above 0xff).
    fn xmm_op(&mut self, prefix: u8, op: u32, reg: u8, rm: Arg) {
        if prefix != 0 {
            self.x(&[prefix])
        }
        let high = matches!(rm, Arg::Fp(r) if r >= 8) as u8;
        if reg >= 8 || high != 0 {
            self.x(&[0x40 | (reg >> 3) << 2 | high])
        }
        if op > 0xff {
            self.x(&[15, 0x38, op as u8])
        } else {
            self.x(&[15, op as u8])
        }
        match rm {
            Arg::Fp(r) => self.x(&[0xc0 | (reg & 7) << 3 | (r & 7)]),
            Arg::Slot(i) => self.xm(reg & 7, 3, i * 16),
            _ => unreachable!(),
        }
    }
    /// The same in its VEX form, which writes `reg` and reads `first` and
    /// `rm`. `pp` stands for the prefix: 1 for 66, 2 for F3, 3 for F2.
    /// Opcodes starting at 0x100 and 0x200 use the 0F 38 and 0F 3A maps.
    fn vex(&mut self, pp: u8, op: u32, reg: u8, first: u8, rm: Arg) {
        let high = matches!(rm, Arg::Fp(r) if r >= 8);
        let last = ((!first & 15) << 3) | pp;
        let r = ((reg < 8) as u8) << 7;
        if high || op > 0xff {
            let map = 1 + (op >> 8) as u8;
            self.x(&[0xc4, r | 0x40 | (!high as u8) << 5 | map, last, op as u8])
        } else {
            self.x(&[0xc5, r | last, op as u8])
        }
        match rm {
            Arg::Fp(r) => self.x(&[0xc0 | (reg & 7) << 3 | (r & 7)]),
            Arg::Slot(i) => self.xm(reg & 7, 3, i * 16),
            _ => unreachable!(),
        }
    }
    /// Spare native stack slot, beyond Windows' shadow space. Each
    /// caller keeps its own call site for source-level fault traces.
    pub fn site(&mut self, pc: u32) {
        if self.arm() {
            self.ai(11, pc as u64);
            self.w(0xb9001beb); // str w11,[sp,#24]
        } else {
            self.x(&[0xc7, 0x44, 0x24, if self.win() { 32 } else { 0 }]);
            self.w(pc)
        }
    }
    fn trap_label(&mut self, status: u32) -> Label {
        let i = (status - DIV_ZERO) as usize;
        if let Some(l) = self.traps[i] {
            return l;
        }
        let l = self.label();
        self.traps[i] = Some(l);
        l
    }
    /// Relaxed aligned load from the invocation's host-owned stack limit.
    pub fn poll_cancel(&mut self) {
        if self.arm() {
            self.w(0xf9401a89); // ldr x9, [x20, #48]
            self.w(0xf9400129); // ldr x9, [x9]
            self.w(0xeb2963ff); // cmp sp, x9
        } else {
            self.x(&[0x48, 0x8b, 0x45, 48, 0x48, 0x3b, 0x20]); // mov rax,[rbp+48]; cmp rsp,[rax]
        }
        self.cond(2, 3, self.stack);
    }
    pub fn begin(&mut self) {
        self.traps = [None; 8];
        self.vectors = [u32::MAX; 14];
        self.labels.clear();
        self.fixups.clear();
        self.shorts.clear();
        self.far = false;
        self.entries.clear();
        self.tables.clear();
        self.cases.clear();
        self.near = None;
        self.via = 10;
        self.top = None;
        self.dest = None;
        self.direct = false;
        self.fdest = None;
        self.first_site = self.sites.len();
        self.exit = self.label();
        self.done = self.label();
        self.bounds = self.label();
        self.stack = self.label();
        // Preserve register pairs selected for integer locals across calls.
        let count = if self.arm() {
            self.cached
        } else {
            self.cached.min(4)
        };
        for pair in 0..count.div_ceil(2) as u32 {
            if self.arm() {
                self.w(0xa9bf5bf5 + pair * 0x802)
            } else {
                self.x(&[0x41, 0x54 + 2 * pair as u8, 0x41, 0x55 + 2 * pair as u8])
            }
        }
        if self.arm() {
            for pair in 0..self.floats.div_ceil(2) as u32 {
                self.w(0x6dbf27e8 + pair * 0x802) // stp d8,d9,[sp,#-16]!
            }
            self.w(0xa9be53f3); // stp x19,x20,[sp,#-32]!
            self.w(0xf9000bfe);
            self.w(0xaa0003f4);
            self.w(0xaa0103f3);
            self.poll_cancel();
            self.frame_patch = self.bytes.len();
            self.w(0);
            self.w(0);
            self.w(0x8b090269);
            self.w(0xf940168a);
            self.w(0xeb0a013f);
        } else {
            if self.win() {
                // push rbx, rbp, rsi and optionally rdi, then sub rsp. Each XMM
                // register to its place: `unwind.rs` describes exactly
                // these bytes.
                self.x(&[0x53, 0x55, 0x56]);
                if self.cached == 5 {
                    self.x(&[0x57])
                }
                if self.saved() == 0 {
                    self.x(&[0x48, 0x83, 0xec, self.win_frame()])
                } else {
                    self.x(&[0x48, 0x81, 0xec]);
                    self.w(self.win_frame() as u32);
                    for i in 0..self.saved() {
                        self.xmm_save(0x29, i)
                    }
                }
                self.x(&[0x48, 0x89, 0xcd, 0x48, 0x89, 0xd3])
            } else {
                self.x(&[0x53, 0x55, 0x48, 0x83, 0xec, 8, 0x48, 0x89, 0xfd, 0x48, 0x89, 0xf3])
            }
            self.poll_cancel();
            self.x(&[0x48, 0x8d, 0x83]);
            self.frame_patch = self.bytes.len();
            self.w(0);
            self.x(&[0x48, 0x3b, 0x45, 40]);
        }
        self.cond(7, 8, self.stack);
        self.base()
    }
    /// Loads the memory's address into the register that keeps it (x8,
    /// rsi): at a function's entry and, where a call does not preserve
    /// that register, after each one. The address never changes.
    fn base(&mut self) {
        if self.arm() {
            self.w(0xf9400e88) // ldr x8,[x20,#24]
        } else {
            self.x(&[0x48, 0x8b, 0x75, 24]) // mov rsi,[rbp+24]
        }
    }
    fn win_frame(&self) -> u8 {
        // Pad the extra push so rsp and the XMM saves stay aligned.
        48 + 8 * u8::from(self.cached == 5) + 16 * self.saved() as u8
    }
    /// How many of xmm6 and up this function saves. Windows keeps them
    /// across a call, so they hold its float and vector locals.
    fn saved(&self) -> usize {
        if self.win() { self.floats } else { 0 }
    }
    /// movaps (`op` 0x29 to save, 0x28 to restore) between xmm6+i and its
    /// place above the shadow space and the caller's site, in nine bytes
    /// whichever register it is.
    fn xmm_save(&mut self, op: u8, i: usize) {
        let r = 6 + i as u8;
        self.x(&[0x40 | (r >> 3) << 2, 15, op, 0x84 | (r & 7) << 3, 0x24]);
        self.w(48 + 16 * i as u32)
    }
    pub fn ret(&mut self, value: u32) {
        if self.arm() {
            self.ai(0, value as u64)
        } else if value == 0 {
            self.x(&[0x31, 0xc0])
        } else {
            self.xi(0, value as u64)
        }
        // (Success goes past the exit's look at the status.)
        self.jump(if value == 0 { self.done } else { self.exit })
    }
    pub fn finish(&mut self, slots: u32) -> Result<()> {
        ensure!(slots < 1 << 26, "function frame too large");
        // Leaf helpers can read a fixed three-slot window.
        let bytes = (slots + 3) * 16;
        if self.arm() {
            self.patch(self.frame_patch, 0xd2800009 | ((bytes & 65535) << 5));
            self.patch(self.frame_patch + 4, 0xf2a00009 | ((bytes >> 16) << 5));
        } else {
            self.patch(self.frame_patch, bytes)
        }
        if self.sites.len() != self.first_site
            || self.fixups.iter().any(|&(_, label, _)| label == self.bounds)
            || self.shorts.iter().any(|&(_, label)| label == self.bounds)
        {
            for (_, landing) in &mut self.sites[self.first_site..] {
                *landing = u32::try_from(self.bytes.len())?;
            }
            self.bind(self.bounds);
            self.ret(BOUNDS);
        }
        for (i, l) in self.traps.into_iter().enumerate() {
            if let Some(l) = l {
                self.bind(l);
                self.ret(DIV_ZERO + i as u32);
            }
        }
        self.bind(self.stack);
        if self.arm() {
            self.ai(0, STACK as u64)
        } else {
            self.xi(0, STACK as u64)
        }
        self.bind(self.exit);
        // Keep the successful return path free of host calls. On a fault
        // propagate each guest frame while the native stack unwinds.
        if let Some(index) = self.function {
            let done = self.done;
            self.catch(done);
            if self.arm() {
                self.w(0xaa0003e1); // x1 = status
                self.w(0xaa1403e0); // x0 = vm
                self.ai(2, index as u64);
                if self.locations {
                    self.w(0xb9401beb); // ldr w11,[sp,#24]
                    self.w(0xaa0b8042); // orr x2,x2,x11,lsl #32
                }
                self.w(0xf9400289);
                self.amem(0xf9400000, 9, 9, crate::helpers::TRACE * 8, 3);
                self.w(0xd63f0120)
            } else {
                if self.win() {
                    self.x(&[0x89, 0xc2, 0x48, 0x89, 0xe9]);
                } else {
                    self.x(&[0x89, 0xc6, 0x48, 0x89, 0xef]);
                }
                self.xi(if self.win() { 8 } else { 2 }, index as u64);
                if self.locations {
                    self.x(&[
                        0x8b,
                        0x44,
                        0x24,
                        if self.win() { 32 } else { 0 },
                        0x48,
                        0xc1,
                        0xe0,
                        32,
                    ]);
                    if self.win() {
                        self.x(&[0x49, 0x09, 0xc0])
                    } else {
                        self.x(&[0x48, 0x09, 0xc2])
                    }
                }
                self.x(&[0x48, 0x8b, 0x45, 0, 0xff]);
                self.xm(2, 0, crate::helpers::TRACE * 8)
            }
            self.bind(done);
        } else {
            self.bind(self.done)
        }
        if self.arm() {
            self.w(0xf9400bfe);
            self.w(0xa8c253f3);
            for pair in (0..self.floats.div_ceil(2) as u32).rev() {
                self.w(0x6cc127e8 + pair * 0x802) // ldp d8,d9,[sp],#16
            }
            for pair in (0..self.cached.div_ceil(2) as u32).rev() {
                self.w(0xa8c15bf5 + pair * 0x802)
            }
            self.w(0xd65f03c0);
        } else {
            if !self.win() {
                self.x(&[0x48, 0x83, 0xc4, 8])
            } else if self.saved() == 0 {
                self.x(&[0x48, 0x83, 0xc4, self.win_frame()])
            } else {
                for i in 0..self.saved() {
                    self.xmm_save(0x28, i)
                }
                self.x(&[0x48, 0x81, 0xc4]);
                self.w(self.win_frame() as u32);
            }
            if self.cached == 5 {
                self.x(&[0x5f])
            }
            if self.win() {
                self.x(&[0x5e])
            }
            self.x(&[0x5d, 0x5b]);
            for pair in (0..self.cached.min(4).div_ceil(2) as u8).rev() {
                self.x(&[0x41, 0x5d + 2 * pair, 0x41, 0x5c + 2 * pair])
            }
            self.x(&[0xc3])
        }
        for i in 0..self.tables.len() {
            let (label, first) = self.tables[i];
            let end = self.tables.get(i + 1).map_or(self.cases.len(), |t| t.1);
            let table = self.bytes.len();
            self.labels[label] = table;
            for case in first..end {
                self.entries.push((self.bytes.len(), self.cases[case], table));
                self.w(0)
            }
        }
        for i in 0..self.entries.len() {
            let (pos, l, table) = self.entries[i];
            let addr = self.labels[l];
            ensure!(addr != usize::MAX, "unresolved branch");
            self.patch(pos, i32::try_from(addr as i64 - table as i64)? as u32)
        }
        for i in 0..self.shorts.len() {
            let (pos, l) = self.shorts[i];
            let addr = self.labels[l];
            ensure!(addr != usize::MAX, "unresolved branch");
            let delta = addr as i64 - pos as i64;
            if !(0..1 << 20).contains(&delta) {
                self.far = true;
                anyhow::bail!("a conditional branch does not reach")
            }
            let word = u32::from_le_bytes(self.bytes[pos..pos + 4].try_into().unwrap());
            self.patch(pos, word | ((delta >> 2) as u32) << 5)
        }
        for i in 0..self.fixups.len() {
            let (pos, l, paired) = self.fixups[i];
            let addr = self.labels[l];
            ensure!(addr != usize::MAX, "unresolved branch");
            let delta = addr as i64 - pos as i64;
            if self.arm() && paired && (-(1 << 20)..(1 << 20) - 4).contains(&delta) {
                // `b.!cc .+8; b target` was written before the distance was
                // known. Within a megabyte one conditional branch reaches,
                // and the path that falls through takes none.
                let skip = u32::from_le_bytes(self.bytes[pos - 4..pos].try_into().unwrap());
                self.patch(pos - 4, 0x54000000 | ((((delta + 4) >> 2) as u32 & 0x7ffff) << 5) | ((skip & 15) ^ 1));
                self.patch(pos, 0xd503201f); // nop
            } else if self.arm() {
                ensure!(
                    (-(1 << 27)..1 << 27).contains(&delta),
                    "ARM branch out of range"
                );
                self.patch(pos, 0x14000000 | ((delta >> 2) as u32 & 0x03ffffff))
            } else {
                self.patch(pos, i32::try_from(delta - 4)? as u32)
            }
        }
        Ok(())
    }
    /// Whether `v` is the slot or the scratch register whose value the
    /// result register still holds.
    fn is_top(&self, v: Arg) -> bool {
        match v {
            Arg::Slot(i) => self.top == Some(i),
            Arg::Reg(r) => self.top == Some(HELD | r as u32),
            _ => false,
        }
    }
    pub fn load(&mut self, r: u8, v: Arg) {
        // A slot just written is still in the result register: take it
        // from there and not from memory.
        let held = self.is_top(v);
        if held || matches!(v, Arg::Top) {
            if r != 0 {
                if self.arm() {
                    self.w(0xaa0903e9 + r as u32)
                } else {
                    self.x(&[0x48, 0x89, 0xc0 + r])
                }
            } else if held {
                // (What follows may change the register, as a load would.)
                self.top = None
            }
            return;
        }
        if r == 0 {
            self.top = None
        }
        match v {
            Arg::Imm(n) => {
                if self.arm() {
                    self.ai(9 + r as u32, n)
                } else {
                    self.xi(r, n)
                }
            }
            Arg::Fp(f) => {
                if self.arm() {
                    self.w(0x9e660000 | ((f as u32) << 5) | (9 + r as u32))
                } else {
                    self.x(&[0x66, 0x48 | (f >> 3) << 2, 15, 0x7e, 0xc0 | ((f & 7) << 3) | r])
                }
            }
            Arg::Reg(reg) => {
                if self.arm() {
                    self.w(0xaa0003e0 | (Self::gpr(reg) << 16) | (9 + r as u32))
                } else {
                    self.x(&[0x48 | Self::rex_r(reg), 0x89, 0xc0 | (Self::xr(reg) << 3) | r])
                }
            }
            Arg::Slot(i) => {
                if self.arm() {
                    self.amem(0xf9400000, 9 + r as u32, 19, i * 16, 3)
                } else {
                    self.x(&[0x48, 0x8b]);
                    self.xm(r, 3, i * 16)
                }
            }
            _ => {}
        }
    }
    pub fn store(&mut self, i: u32) {
        if std::mem::take(&mut self.direct) {
            self.top = None;
            return;
        }
        if let Some(r) = self.dest.take() {
            if self.arm() {
                self.w(0xaa0903e0 | Self::gpr(r))
            } else {
                self.x(&[0x48 | Self::rex_b(r), 0x89, 0xc0 | Self::xr(r)])
            }
            // A local's register outlives the instructions that keep
            // `top` true. A scratch register's value is used up by them.
            self.top = self.temps().contains(&r).then_some(HELD | r as u32);
            return;
        }
        if self.arm() {
            self.amem(0xf9000000, 9, 19, i * 16, 3)
        } else {
            self.x(&[0x48, 0x89]);
            self.xm(0, 3, i * 16)
        }
        self.top = Some(i)
    }
    /// Writes an integer register to a slot, past the result register.
    pub fn save(&mut self, r: u8, s: u32) {
        if self.arm() {
            self.amem(0xf9000000, Self::gpr(r), 19, s * 16, 3)
        } else {
            self.x(&[0x48 | Self::rex_r(r), 0x89]);
            self.xm(Self::xr(r), 3, s * 16)
        }
        if self.top == Some(s) {
            self.top = None
        }
    }
    pub fn cache(&mut self, reg: u8, src: Arg) {
        if let Arg::Reg(r) = src
            && r == reg
        {
            return;
        }
        let dst = if self.arm() { Self::gpr(reg) as u8 } else { Self::xreg(reg) };
        self.move_to(dst, src);
        if self.top == Some(HELD | reg as u32) {
            self.top = None
        }
    }
    /// Move an integer operand to a physical register.
    fn move_to(&mut self, dst: u8, src: Arg) {
        if self.arm() {
            let rd = dst as u32;
            match src {
                Arg::Imm(v) => self.ai(rd, v),
                Arg::Slot(i) => self.amem(0xf9400000, rd, 19, i * 16, 3),
                Arg::Reg(r) => self.w(0xaa0003e0 | (Self::gpr(r) << 16) | rd),
                Arg::Top => self.w(0xaa0903e0 | rd),
                Arg::Fp(_) => unreachable!(),
            }
        } else {
            // (Straight to the register, past rax, from wherever it is.)
            let d = dst & 7;
            match src {
                // No flags are live when assigning an integer register.
                Arg::Imm(0) => {
                    if dst >= 8 {
                        self.x(&[0x45])
                    }
                    self.x(&[0x31, 0xc0 | d << 3 | d])
                }
                Arg::Imm(v) => self.xi(dst, v),
                // (One that the result register also holds comes from
                // there: a move sooner for whatever waits on it.)
                Arg::Reg(r) if !self.is_top(src) => {
                    self.x(&[0x48 | Self::rex_r(r) | (dst >> 3), 0x89, 0xc0 | Self::xr(r) << 3 | d])
                }
                Arg::Slot(i) if !self.is_top(src) => {
                    self.x(&[0x48 | (dst >> 3) << 2, 0x8b]);
                    self.xm(d, 3, i * 16)
                }
                _ => {
                    self.load(0, src);
                    self.x(&[0x48 | (dst >> 3), 0x89, 0xc0 | d])
                }
            }
        }
    }
    pub fn clear_locals(&mut self, from: u32, to: u32, locations: &[u8]) {
        // Register locals are initialized directly, including vectors.
        let frame = (from..to).filter(|&i| locations.get(i as usize).is_none_or(|&r| r == u8::MAX));
        if self.arm() {
            for i in frame {
                if i < 32 {
                    self.w(0xa9007e7f | (i << 16))
                }
                // stp xzr,xzr,[x19,#i*16]
                else {
                    self.amem(0xf9000000, 31, 19, i * 16, 3);
                    self.amem(0xf9000000, 31, 19, i * 16 + 8, 3)
                }
            }
        } else {
            let mut frame = frame.peekable();
            if frame.peek().is_some() {
                self.x(&[0x66, 15, 0xef, 0xc0]);
                for i in frame {
                    self.vstore(0, i)
                }
            }
        }
    }
    pub fn vector_constant(&mut self, d: u8, bits: u128) {
        if self.arm() {
            let byte = bits as u8 as u32;
            if bits == byte as u128 * (u128::MAX / 255) {
                self.w(0x4f00e400 | ((byte & 0xe0) << 11) | ((byte & 31) << 5) | d as u32); // movi
            } else if (bits as u32 as u128) * 0x1000000010000000100000001 == bits {
                self.ai(9, bits as u32 as u64);
                self.w(0x4e040d20 | d as u32); // dup .4s,w9
            } else {
                self.w(0x9c000040 | d as u32); // ldr qD,pc+8
                self.w(0x14000005);
                self.x(&bits.to_le_bytes());
            }
        } else if bits == 0 || bits == u128::MAX {
            self.x(&[0x66, 15, if bits == 0 { 0xef } else { 0x76 }, 0xc0])
        } else {
            self.x(&[0xf3, 15, 0x6f, 5, 2, 0, 0, 0, 0xeb, 16]);
            self.x(&bits.to_le_bytes())
        }
        self.top = None;
    }
    /// Only a v128 is moved as sixteen bytes. A scalar's slot was written
    /// by an eight-byte store, and a wider load that follows it closely
    /// cannot take its value from that store and waits until it retires.
    pub fn copy(&mut self, from: u32, to: u32, vector: bool) {
        if from == to {
            return;
        }
        if self.arm() {
            let (load, store, scale) = if vector { (0x3dc00000, 0x3d800000, 4) } else { (0xfd400000, 0xfd000000, 3) };
            self.amem(load, 0, 19, from * 16, scale);
            self.amem(store, 0, 19, to * 16, scale);
        } else {
            // movdqu, or movq to and from xmm0: neither disturbs rax.
            self.x(if vector { &[0xf3, 15, 0x6f] } else { &[0xf3, 15, 0x7e] });
            self.xm(0, 3, from * 16);
            self.x(if vector { &[0xf3, 15, 0x7f] } else { &[0x66, 15, 0xd6] });
            self.xm(0, 3, to * 16);
        }
        if self.top == Some(to) {
            self.top = None
        }
    }
    /// (As wide as `copy` moves the same type, for the same reason.)
    pub fn global(&mut self, store: bool, g: u32, s: u32, vector: bool) {
        self.top = None;
        let (from, a, to, b) = if store {
            (false, s, true, g)
        } else {
            (true, g, false, s)
        };
        if self.arm() {
            let (load, write, scale) = if vector { (0x3dc00000, 0x3d800000, 4) } else { (0xfd400000, 0xfd000000, 3) };
            self.w(0xf9400a89);
            self.amem(load, 0, if from { 9 } else { 19 }, a * 16, scale);
            self.amem(write, 0, if to { 9 } else { 19 }, b * 16, scale);
        } else {
            self.x(&[0x48, 0x8b, 0x45, 16]);
            self.x(if vector { &[0xf3, 15, 0x6f] } else { &[0xf3, 15, 0x7e] });
            self.xm(0, if from { 0 } else { 3 }, a * 16);
            self.x(if vector { &[0xf3, 15, 0x7f] } else { &[0x66, 15, 0xd6] });
            self.xm(0, if to { 0 } else { 3 }, b * 16);
        }
    }
    /// An integer global to the result register, as `store` then puts
    /// it where it goes: past the frame slot that `global` goes through.
    pub fn global_get(&mut self, g: u32, s: u32) {
        self.top = None;
        if self.arm() {
            self.w(0xf9400a8a); // ldr x10,[x20,#16]
            let rd = self.out();
            self.amem(0xf9400000, rd, 10, g * 16, 3)
        } else {
            self.x(&[0x48, 0x8b, 0x45, 16, 0x48, 0x8b]); // mov rax,[rbp+16]; mov rax,[rax+..]
            self.xm(0, 0, g * 16)
        }
        self.store(s)
    }
    /// A scalar that is not in a vector register to a global: eight
    /// bytes, as `global` writes one.
    pub fn global_set(&mut self, g: u32, v: Arg) {
        if self.arm() {
            let r = match v {
                Arg::Reg(r) => Self::gpr(r),
                _ => {
                    self.load(0, v);
                    9
                }
            };
            self.w(0xf9400a8a); // ldr x10,[x20,#16]
            self.amem(0xf9000000, r, 10, g * 16, 3)
        } else {
            self.load(0, v);
            self.x(&[0x48, 0x8b, 0x4d, 16, 0x48, 0x89]); // mov rcx,[rbp+16]; mov [rcx+..],rax
            self.xm(0, 1, g * 16)
        }
    }
    fn args(&mut self, slot: u32) {
        self.top = None;
        if self.arm() {
            self.w(0xaa1403e0);
            self.addr(1, 19, slot * 16)
        } else if self.win() {
            self.x(&[0x48, 0x89, 0xe9, 0x48, 0x8d]);
            self.xm(2, 3, slot * 16)
        } else {
            self.x(&[0x48, 0x89, 0xef, 0x48, 0x8d]);
            self.xm(6, 3, slot * 16)
        }
    }
    fn begin_helper(&mut self, id: u32, bulk: bool) {
        // Helper table entries have two signatures. Only copy and fill
        // accept three integer arguments after the VM pointer.
        debug_assert_eq!(bulk, matches!(id, crate::helpers::MEMORY_COPY | crate::helpers::MEMORY_FILL));
        #[cfg(test)]
        if !matches!(
            id,
            crate::helpers::ZERO | crate::helpers::HOST | crate::helpers::ENTER
                ..=crate::helpers::TICK
        ) {
            assert_eq!(
                self.service,
                Some(id),
                "unexpected runtime call in Wasm lowering"
            );
        }
        self.spill(true);
        self.near = None;
        self.epoch += 1;
    }
    pub fn helper(&mut self, id: u32, slot: u32, imm: u64, fail: Option<Label>) {
        self.begin_helper(id, false);
        self.args(slot);
        if self.arm() {
            self.ai(2, imm);
        } else {
            self.xi(if self.win() { 8 } else { 2 }, imm);
        }
        self.invoke_helper(id, fail)
    }
    /// memory.copy and memory.fill take three i32s and return no values.
    /// Only the last argument register (x3 or r9) can hold a live temporary.
    /// Writing it last keeps every source available until it is consumed.
    pub fn bulk(&mut self, id: u32, args: [Arg; 3]) {
        self.begin_helper(id, true);
        let regs = if self.arm() {
            [1, 2, 3] // x1, x2, x3
        } else if self.win() {
            [2, 8, 9] // rdx, r8, r9
        } else {
            [6, 2, 1] // rsi, rdx, rcx
        };
        for (dst, arg) in regs.into_iter().zip(args) {
            self.move_to(dst, arg);
        }
        self.top = None;
        if self.arm() {
            self.w(0xaa1403e0); // mov x0,x20
        } else {
            self.x(&[0x48, 0x89, if self.win() { 0xe9 } else { 0xef }]);
        }
        self.invoke_helper(id, Some(self.exit))
    }
    fn invoke_helper(&mut self, id: u32, fail: Option<Label>) {
        if self.arm() {
            self.w(0xf9400289);
            self.amem(0xf9400000, 9, 9, id * 8, 3);
            self.w(0xd63f0120)
        } else {
            self.x(&[0x48, 0x8b, 0x45, 0, 0xff]);
            self.xm(2, 0, id * 8)
        }
        self.returned();
        if let Some(l) = fail {
            self.status(l)
        }
    }
    pub fn call(&mut self, f: Option<u32>, slot: u32, fail: Label) {
        self.spill(true);
        self.near = None;
        self.epoch += 1;
        self.args(slot);
        // A function known by its number is called by a branch, whose
        // distance `Engine::compile` writes. Where that is off, the table
        // of immutable native addresses gives constant-size relocations,
        // including across the ARM BL range. Indirect calls already have
        // the checked address in x9/rax.
        if let (Some(i), true) = (f, self.linked) {
            if self.arm() {
                self.calls.push((self.bytes.len() as u32, i));
                self.w(0x94000000) // bl
            } else {
                self.x(&[0xe8]); // call rel32
                self.calls.push((self.bytes.len() as u32, i));
                self.w(0)
            }
        } else if self.arm() {
            if let Some(i) = f {
                self.w(0xf9400689);
                self.amem(0xf9400000, 9, 9, i * 8, 3)
            }
            self.w(0xd63f0120)
        } else if let Some(i) = f {
            self.x(&[0x48, 0x8b, 0x45, 8, 0xff]);
            self.xm(2, 0, i * 8)
        } else {
            self.x(&[0xff, 0xd0])
        }
        // The memory's address is still in its register: compiled code
        // returns success with it there, having loaded it again after
        // whatever it called outside. After a failure nothing reads
        // memory before a call to the runtime, which loads it.
        self.spill(false);
        self.status(fail)
    }
    /// After a call: what it did not preserve is loaded again.
    fn returned(&mut self) {
        self.spill(false);
        // (Windows keeps rsi across a call.)
        if !self.win() {
            self.base()
        }
    }
    /// Under `Config::canary`: scratch register `r` waits for no value.
    pub fn unused(&mut self, r: u8) {
        if self.arm() {
            self.ai(Self::gpr(r), UNUSED)
        } else {
            self.xi(8 + Self::xr(r), UNUSED)
        }
    }
    /// Under `Config::canary`: `r` was left `unused` and must still be.
    /// (Nothing here writes rax/x9, which may hold a value, and x10 and
    /// the flags belong to no instruction across another.)
    pub fn still_unused(&mut self, r: u8) {
        if self.arm() {
            self.ai(10, UNUSED);
            self.w(0xeb0a001f | (Self::gpr(r) << 5)) // cmp x<r>,x10
        } else {
            self.x(&[0x49, 0x81, 0xf8 | (Self::xr(r) & 7)]); // cmp r<r>,imm32
            self.w(UNUSED as u32)
        }
        let l = self.trap_label(CANARY);
        self.cond(5, 1, l)
    }
    /// Under `Config::canary`: the value waiting in integer register `r`
    /// is copied to its slot `s`, which nothing reads while it waits.
    pub fn remember(&mut self, r: u8, s: u32) {
        let top = self.top;
        self.save(r, s);
        self.top = top
    }
    /// Under `Config::canary`: `r` must still hold what `remember` wrote
    /// to `s`.
    pub fn still_holds(&mut self, r: u8, s: u32) {
        if self.arm() {
            self.amem(0xf9400000, 10, 19, s * 16, 3);
            self.w(0xeb0a001f | (Self::gpr(r) << 5))
        } else {
            self.x(&[0x4c, 0x3b]); // cmp r<r>,[rbx+s*16]
            self.xm(Self::xr(r), 3, s * 16)
        }
        let l = self.trap_label(CANARY);
        self.cond(5, 1, l)
    }
    /// As `remember`, for the float or vector waiting in register `r`.
    pub fn remember_float(&mut self, r: u8, s: u32) {
        self.vstore(r, s)
    }
    /// As `still_holds`, for the low half of vector register `r`.
    pub fn still_holds_float(&mut self, r: u8, s: u32) {
        if self.arm() {
            self.w(0x9e66000a | ((r as u32) << 5)); // fmov x10,d<r>
            self.amem(0xf9400000, 11, 19, s * 16, 3);
            self.w(0xeb0b015f) // cmp x10,x11
        } else {
            self.x(&[0x66, 0x48, 0x0f, 0x7e, 0xc1 | ((r & 7) << 3)]); // movq rcx,xmm<r>
            self.x(&[0x48, 0x3b]); // cmp rcx,[rbx+s*16]
            self.xm(1, 3, s * 16)
        }
        let l = self.trap_label(CANARY);
        self.cond(5, 1, l)
    }
    /// Under `Config::canary` on AArch64: where `near` says that x17 is
    /// the address a local points to, it must be.
    pub fn still_near(&mut self) {
        if let Some(Near { reg, held: true, .. }) = self.near {
            self.w(0x8b20410a | (reg << 16)); // add x10,x8,w<reg>,uxtw
            self.w(0xeb0a023f); // cmp x17,x10
            let l = self.trap_label(CANARY);
            self.cond(5, 1, l)
        }
    }
    /// For the test of the canary itself: what an instruction that broke
    /// each rule would do.
    pub fn spoil(&mut self, how: u8) {
        let add = |c: &mut Self, r: u8| {
            if c.arm() {
                c.w(0x91000400 | (Self::gpr(r) << 5) | Self::gpr(r)) // add x<r>,x<r>,#1
            } else {
                c.x(&[0x49, 0xff, 0xc0 | Self::xr(r)]) // inc r<r>
            }
        };
        match (how, self.arm()) {
            // The last scratch register, which waits for nothing, and
            // the first, where a value waits.
            (1, _) => add(self, self.temps().end - 1),
            (2, _) => add(self, self.temps().start),
            // The registers of waiting floats.
            (3, true) => (24..32).for_each(|r| self.w(0x6f00e400 | r)), // movi v<r>.2d,#0
            (3, false) => (2..6).for_each(|r| self.x(&[0x0f, 0x57, 0xc0 | r << 3 | r])), // xorps xmm<r>,xmm<r>
            // The address kept for a local.
            (4, true) => self.w(0x91002231), // add x17,x17,#8
            _ => {}
        }
    }
    pub fn catch(&mut self, l: Label) {
        if self.arm() {
            self.zero_branch(0, false, false, l)
        } else {
            self.test(false, l)
        }
    }
}

impl Code {
    pub fn cmp(&mut self, op: u8, a: Arg, b: Arg, branch: Option<Label>) {
        if self.arm()
            && matches!(op, 0x45..=0x47 | 0x50..=0x52)
            && matches!(b, Arg::Imm(0))
            && let Some(l) = branch
        {
            let r = self.arm_src(a, 0);
            self.top = None;
            self.zero_branch(r, op >= 0x50, matches!(op, 0x47 | 0x52), l);
            return;
        }
        let (x, arm) = self.compare(op, a, b);
        if let Some(l) = branch {
            self.cond(x, arm, l)
        } else if self.arm() {
            let rd = self.out();
            self.w(0x1a9f07e0 | rd | ((arm ^ 1) << 12))
        } else {
            self.x(&[15, 0x90 + x, 0xc0, 15, 0xb6, 0xc0])
        }
    }
    /// An integer comparison and the `select` after it: the select reads
    /// the comparison's flags, and no 0 or 1 is made. The result goes
    /// where `store` puts it.
    pub fn cmp_select(&mut self, op: u8, a: Arg, b: Arg, yes: Arg, no: Arg, s: u32) {
        let (x, arm) = self.compare(op, a, b);
        // (Neither a load nor a constant changes the flags.)
        if self.arm() {
            let rn = self.arm_src(yes, 0);
            let rm = self.arm_src(no, 1);
            let rd = self.out();
            self.w(0x9a800000 | (rm << 16) | (arm << 12) | (rn << 5) | rd) // csel
        } else {
            self.load(0, yes);
            self.load(1, no);
            self.x(&[0x48, 15, 0x40 | (x ^ 1), 0xc1]) // cmov(not) rax,rcx
        }
        self.store(s)
    }
    /// The flags of an integer comparison, and the x64 and AArch64
    /// condition codes that read them as true.
    fn compare(&mut self, op: u8, a: Arg, b: Arg) -> (u8, u32) {
        let wide = op >= 0x50;
        let k = (op - if wide { 0x50 } else { 0x45 }) as usize;
        let x = [4, 4, 5, 12, 2, 15, 7, 14, 6, 13, 3][k];
        let arm = [0, 0, 1, 11, 3, 12, 8, 13, 9, 10, 2][k];
        let early = !matches!(b, Arg::Reg(_)) && self.second_first(b);
        if self.arm() {
            let rn = self.arm_src(a, 0);
            let sf = if wide { 1 << 31 } else { 0 };
            if let Arg::Imm(v) = b
                && rn != 31
                && let Some(imm) = Self::arm_add_imm(v)
            {
                self.w(sf | 0x7100001f | imm | (rn << 5));
            } else {
                let rm = if early { 10 } else { self.arm_src(b, 1) };
                self.w(sf | 0x6b00001f | (rm << 16) | (rn << 5));
            }
        } else {
            let lhs = if let Arg::Reg(r) = a {
                Self::xreg(r)
            } else {
                self.load(0, a);
                0
            };
            let rex = |c: &mut Self, reg: u8, rm: u8| {
                let bits = (wide as u8) << 3 | (reg >> 3) << 2 | (rm >> 3);
                if bits != 0 {
                    c.x(&[0x40 | bits])
                }
            };
            let d = lhs & 7;
            match b {
                Arg::Imm(0) => {
                    rex(self, lhs, lhs);
                    self.x(&[0x85, 0xc0 | (d << 3) | d])
                }
                Arg::Imm(v) if !wide || v == v as i32 as i64 as u64 => {
                    rex(self, 0, lhs);
                    if v as i32 == v as i8 as i32 {
                        self.x(&[0x83, 0xf8 | d, v as u8])
                    } else {
                        if lhs == 0 {
                            self.x(&[0x3d])
                        } else {
                            self.x(&[0x81, 0xf8 | d])
                        }
                        self.w(v as u32)
                    }
                }
                Arg::Reg(r) => {
                    rex(self, Self::xreg(r), lhs);
                    self.x(&[0x39, 0xc0 | (Self::xr(r) << 3) | d])
                }
                Arg::Slot(i) if !early => {
                    rex(self, lhs, 0);
                    self.x(&[0x3b]);
                    self.xm(d, 3, i * 16)
                }
                _ => {
                    if !early {
                        self.load(1, b)
                    }
                    rex(self, 1, lhs);
                    self.x(&[0x39, 0xc8 | d])
                }
            }
        }
        self.top = None;
        (x, arm)
    }
    /// If the second operand is still in the result register, move it to
    /// its own (x10/rcx) before the first operand is loaded over it.
    fn second_first(&mut self, b: Arg) -> bool {
        // (An AArch64 instruction reads a register operand where it is.)
        let held = self.is_top(b) && !(self.arm() && matches!(b, Arg::Reg(_)));
        if held {
            self.load(1, b)
        }
        held
    }
    fn arm_src(&mut self, a: Arg, tmp: u8) -> u32 {
        match a {
            Arg::Reg(r) => Self::gpr(r),
            Arg::Imm(0) => 31,
            _ => {
                self.load(tmp, a);
                9 + tmp as u32
            }
        }
    }
    fn arm_add_imm(v: u64) -> Option<u32> {
        if v < 4096 {
            Some((v as u32) << 10)
        } else if v < 1 << 24 && v & 4095 == 0 {
            Some((1 << 22) | ((v as u32) >> 2))
        } else {
            None
        }
    }
    // A rotated run of ones in a power-of-two element replicated across
    // the operand. Find the smallest such element before encoding N:immr:imms.
    pub fn arm_mask(v: u64, wide: bool) -> Option<u32> {
        let mut bits = if wide { 64 } else { 32 };
        let mut mask = if wide { v } else { v as u32 as u64 };
        while bits > 2 {
            let half = bits / 2;
            let low = mask & ((1u64 << half) - 1);
            if low != mask >> half {
                break;
            }
            mask = low;
            bits = half;
        }
        let ones = mask.count_ones();
        if ones == 0 || ones == bits {
            return None;
        }
        let start = if mask & 1 == 0 {
            mask.trailing_zeros()
        } else {
            bits - (mask << (64 - bits)).leading_ones()
        } & (bits - 1);
        let rot = start.wrapping_neg() & (bits - 1);
        let run = u64::MAX >> (64 - ones);
        let check = ((run << start) | (run >> rot)) & (u64::MAX >> (64 - bits));
        let imms = ((2 * bits).wrapping_neg() & 63) | (ones - 1);
        (mask == check).then_some((((bits == 64) as u32) << 22) | (rot << 16) | (imms << 10))
    }
    /// AArch64 can consume a shifted register as the second source of a
    /// logical operation, add or subtract. A following local.set can also supply its destination.
    pub fn arm_alu(&mut self, op: u8, a: Arg, b: Arg, shift: u32, dst: Option<u8>) {
        let wide = op >= 0x7c;
        let k = if wide { op - 0x7c } else { op - 0x6a };
        let sf = if wide { 1 << 31 } else { 0 };
        let rd = dst.map_or(9, Self::gpr);
        let early = self.second_first(b);
        let rn = self.arm_src(a, 0);
        self.top = None;
        let base = sf | (rn << 5) | rd;
        if let Arg::Imm(v) = b {
            let signed = if wide { v as i64 } else { v as i32 as i64 };
            if k <= 1
                && rn != 31
                && let Some(imm) = Self::arm_add_imm(signed.unsigned_abs())
            {
                let sub = k as u32 ^ (signed < 0) as u32;
                self.w(base | 0x11000000 | (sub << 30) | imm);
                return;
            }
            let bits = if wide { 64 } else { 32 };
            if (7..=9).contains(&k)
                && let Some(imm) = Self::arm_mask(v, wide)
            {
                self.w(base | 0x12000000 | (u32::from(k - 7) << 29) | imm);
                return;
            }
            if k >= 10 {
                let n = v as u32 & (bits - 1);
                let r = if k == 10 || k == 13 {
                    n.wrapping_neg() & (bits - 1)
                } else {
                    n
                };
                let s = if k == 10 { bits - 1 - n } else { bits - 1 };
                let word = base | ((wide as u32) << 22);
                if k >= 13 {
                    self.w(word | 0x13800000 | (rn << 16) | (r << 10))
                } else {
                    self.w(word
                        | if k == 11 { 0x13000000 } else { 0x53000000 }
                        | (r << 16)
                        | (s << 10))
                }
                return;
            }
        }
        let mut rm = if early { 10 } else { self.arm_src(b, 1) };
        if k == 13 {
            self.w(sf | 0x4b0003ea | (rm << 16));
            rm = 10
        }
        let ins = match k {
            0 => 0x0b000000,
            1 => 0x4b000000,
            2 => 0x1b007c00,
            7 => 0x0a000000,
            8 => 0x2a000000,
            9 => 0x4a000000,
            10 => 0x1ac02000,
            11 => 0x1ac02800,
            12 => 0x1ac02400,
            13 | 14 => 0x1ac02c00,
            _ => unreachable!(),
        };
        self.w(base | ins | (rm << 16) | shift);
    }
    /// A wrapping integer accumulator plus or minus a wrapping product.
    pub fn arm_madd(&mut self, op: u8, acc: Arg, a: Arg, b: Arg, dst: Option<u8>) {
        let ra = self.arm_src(acc, 0);
        let rn = self.arm_src(a, 1);
        let rm = self.arm_src(b, 2);
        let rd = dst.map_or(9, Self::gpr);
        let wide = u32::from(op >= 0x7c) << 31;
        let sub = u32::from(op & 1) << 15;
        self.w(0x1b000000 | wide | (rm << 16) | sub | (ra << 10) | (rn << 5) | rd);
        self.top = None;
    }
    /// base + (index << scale) modulo 32 or 64 bits, in one instruction.
    pub fn lea(&mut self, wide: bool, base: u8, index: u8, scale: u8, dst: Option<u8>) {
        let rd = dst.map_or(0, Self::xreg);
        let rex = (wide as u8) << 3 | (rd >> 3) << 2 | Self::rex_b(index) << 1 | Self::rex_b(base);
        let base = Self::xr(base);
        // A base of r13 needs a displacement, even when zero.
        let mode = if base == 5 { 0x40 } else { 0 };
        self.x(&[
            0x40 | rex,
            0x8d,
            mode | (rd & 7) << 3 | 4,
            scale << 6 | Self::xr(index) << 3 | base,
        ]);
        if mode != 0 {
            self.x(&[0])
        }
        self.top = None;
    }
    /// On x64, the operation computed in register `to` (the number of an
    /// `Arg::Reg`) and not in rax: one move less, or two where `a` is
    /// that register already. False, with nothing emitted, where the
    /// operands do not allow it.
    pub fn alu_to(&mut self, op: u8, mut a: Arg, mut b: Arg, to: u8) -> bool {
        let wide = op >= 0x7c;
        let k = if wide { op - 0x7c } else { op - 0x6a };
        let w = 0x40 | (wide as u8) << 3;
        let d = Self::xr(to);
        let dr = w | Self::rex_r(to);
        let db = w | Self::rex_b(to);
        let is = |v: Arg| matches!(v, Arg::Reg(r) if r == to);
        if is(b) && !is(a) {
            // Moving `a` there would lose `b`: only where the order is free.
            if !matches!(k, 0 | 2 | 7 | 8 | 9) {
                return false;
            }
            std::mem::swap(&mut a, &mut b)
        }
        if let Arg::Imm(v) = b
            && k < 10
            && wide
            && v != v as i32 as i64 as u64
        {
            return false;
        }
        if matches!(a, Arg::Fp(_)) || matches!(b, Arg::Fp(_)) {
            return false;
        }
        // IMUL with an immediate reads a distinct source register.
        let mul_src = if let (2, Arg::Reg(r), Arg::Imm(_)) = (k, a, b) {
            r
        } else {
            if !is(a) {
                self.cache(to, a)
            }
            to
        };
        // The shift counts and the operations' own codes, as in `alu`.
        let shift = [4, 7, 5, 0, 1][k.saturating_sub(10) as usize];
        let code = match k {
            0 => 1,
            1 => 0x29,
            7 => 0x21,
            8 => 9,
            9 => 0x31,
            _ => 0,
        };
        let held = self.is_top(b) || matches!(b, Arg::Top);
        if k >= 10 {
            match b {
                Arg::Imm(v) => {
                    self.x(&[db, 0xc1, 0xc0 | (shift << 3) | d, v as u8]);
                    self.settle(to);
                    return true;
                }
                _ if held => self.x(&[0x89, 0xc1]), // mov ecx,eax
                Arg::Reg(r) => self.x(&[0x40 | Self::rex_r(r), 0x89, 0xc1 | Self::xr(r) << 3]),
                Arg::Slot(i) => {
                    self.x(&[0x8b]);
                    self.xm(1, 3, i * 16)
                }
                _ => unreachable!(),
            }
            self.x(&[db, 0xd3, 0xc0 | (shift << 3) | d])
        } else {
            match b {
                Arg::Imm(v) => {
                    let small = v as i32 == v as i8 as i32;
                    if k == 2 {
                        self.x(&[
                            dr | Self::rex_b(mul_src),
                            0x69 + 2 * small as u8,
                            0xc0 | d << 3 | Self::xr(mul_src),
                        ])
                    } else {
                        let group = [0, 5, 0, 0, 0, 0, 0, 4, 1, 6][k as usize];
                        self.x(&[db, 0x81 + 2 * small as u8, 0xc0 | (group << 3) | d])
                    }
                    if small {
                        self.x(&[v as u8])
                    } else {
                        self.w(v as u32)
                    }
                }
                _ if held && k == 2 => self.x(&[dr, 15, 0xaf, 0xc0 | d << 3]),
                _ if held => self.x(&[db, code, 0xc0 | d]),
                Arg::Reg(r) if k == 2 => {
                    self.x(&[dr | Self::rex_b(r), 15, 0xaf, 0xc0 | d << 3 | Self::xr(r)])
                }
                Arg::Reg(r) => self.x(&[db | Self::rex_r(r), code, 0xc0 | Self::xr(r) << 3 | d]),
                Arg::Slot(i) => {
                    self.x(&[dr]);
                    if k == 2 {
                        self.x(&[15, 0xaf])
                    } else {
                        self.x(&[code + 2])
                    }
                    self.xm(d, 3, i * 16)
                }
                _ => unreachable!(),
            }
        }
        self.settle(to);
        true
    }
    /// Register `to` has a new value: the result register no longer
    /// holds a copy of it.
    fn settle(&mut self, to: u8) {
        if self.top == Some(HELD | to as u32) {
            self.top = None
        }
    }
    pub fn alu(&mut self, op: u8, a: Arg, b: Arg) {
        if self.arm() {
            self.arm_alu(op, a, b, 0, None);
            return;
        }
        let wide = op >= 0x7c;
        let k = if wide { op - 0x7c } else { op - 0x6a };
        let imm = match b {
            Arg::Imm(v) => Some(v),
            _ => None,
        };
        let early = self.second_first(b);
        self.load(0, a);
        self.top = None;
        {
            let shift = match k {
                10 => 4,
                11 => 7,
                12 => 5,
                13 => 0,
                14 => 1,
                _ => 0,
            };
            if let Some(v) = imm
                && (k >= 10 || !wide || v == v as i32 as i64 as u64)
            {
                if wide {
                    self.x(&[0x48])
                }
                if k >= 10 {
                    self.x(&[0xc1, 0xc0 | (shift << 3), v as u8])
                } else {
                    let code = match k {
                        0 => 0,
                        1 => 5,
                        2 => 0,
                        7 => 4,
                        8 => 1,
                        9 => 6,
                        _ => unreachable!(),
                    };
                    let small = v as i32 == v as i8 as i32;
                    let inst = if k == 2 { 0x69 } else { 0x81 };
                    self.x(&[inst + 2 * small as u8, 0xc0 | (code << 3)]);
                    if small {
                        self.x(&[v as u8])
                    } else {
                        self.w(v as u32)
                    }
                }
                return;
            }
            // The instruction's own second operand, where it has one:
            // a register, or a slot that is read as the operation runs.
            let w = (wide as u8) << 3;
            // (Zero stands for the multiplication, which has two opcode bytes.)
            let code = match k {
                0 => Some(1),
                1 => Some(0x29),
                2 => Some(0),
                7 => Some(0x21),
                8 => Some(9),
                9 => Some(0x31),
                _ => None,
            };
            match (b, code) {
                (Arg::Reg(r), Some(0)) if !early => {
                    self.x(&[0x40 | Self::rex_b(r) | w, 15, 0xaf, 0xc0 | Self::xr(r)])
                }
                (Arg::Reg(r), Some(c)) if !early => {
                    self.x(&[0x40 | Self::rex_r(r) | w, c, 0xc0 | (Self::xr(r) << 3)])
                }
                (Arg::Slot(i), Some(c)) if !early => {
                    if wide {
                        self.x(&[0x48])
                    }
                    if c == 0 {
                        self.x(&[15, 0xaf])
                    } else {
                        self.x(&[c + 2])
                    }
                    self.xm(0, 3, i * 16)
                }
                _ => {
                    if !early {
                        self.load(1, b)
                    }
                    if wide {
                        self.x(&[0x48])
                    }
                    match k {
                        0 => self.x(&[1, 0xc8]),
                        1 => self.x(&[0x29, 0xc8]),
                        2 => self.x(&[15, 0xaf, 0xc1]),
                        7 => self.x(&[0x21, 0xc8]),
                        8 => self.x(&[9, 0xc8]),
                        9 => self.x(&[0x31, 0xc8]),
                        _ => self.x(&[0xd3, 0xc0 | (shift << 3)]),
                    }
                }
            }
        }
    }

    /// Enter with flags from end.cmp(ram_size). Branch around this path
    /// for RAM. ROM loads return the native end address, just as RAM does.
    /// The common guarded wasm32 instructions never enter this code.
    fn rom_read(&mut self, bytes: u64, done: Label) {
        let ram = self.label();
        self.cond(6, 9, ram); // jbe / b.ls
        if self.arm() {
            self.w(0xf9403e8a); // ldr x10,[x20,#120] (end)
            self.w(0xeb0a013f);
            self.cond(7, 8, self.bounds);
            if !self.unguarded {
                self.w(0x9a8b9129); // csel x9,x9,x11,ls
                self.w(0xd503229f);
            }
            self.w(0xf940428a); // page map
            for n in [bytes, 1].into_iter().take(if bytes == 1 { 1 } else { 2 }) {
                self.w(0x5100012b | ((n as u32) << 10)); // sub w11,w9,#n
                self.w(0x53107d6b); // lsr w11,w11,#16
                self.w(0x386b694b); // ldrb w11,[x10,x11]
                self.w(0x7100017f); // cmp w11,#0
                self.cond(4, 0, self.bounds);
            }
            self.w(0xf9400e8a);
            self.w(0x8b09014a);
        } else {
            self.x(&[0x48, 0x3b, 0x45, 120]); // cmp rax,[rbp+120]
            self.cond(7, 8, self.bounds);
            if !self.unguarded {
                self.x(&[0x48, 0x0f, 0x47, 0xc2]);
            }
            self.x(&[0x48, 0x8b, 0x8d, 128, 0, 0, 0]); // mov rcx,[rbp+128]
            for n in [bytes, 1].into_iter().take(if bytes == 1 { 1 } else { 2 }) {
                self.x(&[
                    0x8d,
                    0x50,
                    0u8.wrapping_sub(n as u8), // lea edx,[rax-n]
                    0xc1,
                    0xea,
                    16,
                    0x80,
                    0x3c,
                    0x11,
                    0,
                ]); // shr edx,16; cmp byte [rcx+rdx],0
                self.cond(4, 0, self.bounds);
            }
            self.x(&[0x48, 3, 0x45, 24]);
        }
        self.jump(done);
        self.bind(ram);
    }

    /// Address in A. Check the full end including static offset, carry and width.
    /// Speculation past the bounds branch is constrained by a data dependency.
    // Leaves the host address in x10 / rax. Checked paths address the
    // end of the access and use a negative displacement in the instruction.
    // With `fold` a guarded access may be left to add the memory's address
    // itself: `index` then names the register that holds the rest.
    /// An access through the local in register `index` (x21..x28) is
    /// about to reach `end` bytes from it: what comes after in the same
    /// straight run and reaches no further is in bounds too.
    fn reached(&mut self, index: u32, end: u64) {
        if !(21..=28).contains(&index) {
            return;
        }
        self.near = Some(match self.near {
            Some(n) if n.reg == index => Near { end: n.end.max(end), ..n },
            _ => Near { reg: index, end, held: false },
        })
    }
    /// The local in integer register `r` is set: what was known of the
    /// memory it pointed to is not known of its new value.
    pub fn forget(&mut self, r: u8) {
        if matches!(self.near, Some(n) if n.reg == Self::gpr(r)) {
            self.near = None
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn address(
        &mut self,
        initial: u64,
        offset: u64,
        bytes: u64,
        address: Arg,
        guards: bool,
        read: bool,
        fold: bool,
    ) -> Option<bool> {
        self.index = None;
        self.scaled = false;
        if offset > u32::MAX as u64 {
            self.jump(self.bounds);
            return None;
        }
        let add = offset + bytes;
        let constant = if let Arg::Imm(a) = address {
            a.checked_add(add).filter(|end| *end <= initial * 65536)
        } else {
            None
        };
        // The protected address is base + zero_extend(index) + offset.
        // Include the entire width, even for an unaligned v128 at u32::MAX.
        // A faulting unaligned AArch64 store may commit the first part before
        // touching the guard page. So a store of more than one byte first
        // reads its last byte: memory is one run from its start, and a
        // read that passes leaves nothing of the store outside it. This
        // covers vector lane stores that come through exact_address. The
        // read-only extension is the exception, readable past the end of
        // what can be written: there the whole range is checked first.
        let guarded = guards
            && self.guard_pages
            && constant.is_none()
            && add <= crate::fault::GUARD
            && (read || bytes == 1 || !self.arm() || !self.rom);
        let rom = (read && self.rom && !guarded && constant.is_none()).then(|| self.label());
        // (The guarded AArch64 form reads the index where it is, and the
        // x64 one moves its low half to eax, which clears the high one.)
        let index = if self.arm() && guarded {
            self.arm_src(address, 0)
        } else if guarded {
            match address {
                _ if self.is_top(address) || matches!(address, Arg::Top) => self.x(&[0x89, 0xc0]),
                Arg::Reg(r) => self.x(&[0x40 | Self::rex_r(r), 0x89, 0xc0 | Self::xr(r) << 3]),
                Arg::Slot(i) => {
                    self.x(&[0x8b]);
                    self.xm(0, 3, i * 16)
                }
                _ => {
                    self.load(0, address);
                    self.x(&[0x89, 0xc0])
                }
            }
            0
        } else {
            self.load(0, constant.map_or(address, Arg::Imm));
            9
        };
        self.top = None;
        if self.arm() {
            if !guarded && constant.is_none() {
                self.w(0x2a0903e9);
                if add < 4096 {
                    self.w(0xb1000129 | ((add as u32) << 10))
                } else {
                    self.ai(10, add);
                    self.w(0xab0a0129)
                }
                self.ai(11, bytes);
                self.w(0xf940128a);
                self.w(0xc8dffd4a); // ldar x10,[x10]
                self.w(0xeb0a013f);
                if let Some(done) = rom {
                    self.rom_read(bytes, done);
                }
                self.cond(7, 8, self.bounds);
                if !self.unguarded {
                    self.w(0x9a8b9129);
                    self.w(0xd503229f);
                } // csdb
            }
            // (A store of more than a byte first reads its last one, and
            // a store's value may be loaded into the scratch register
            // that an index from the frame is in.)
            if guarded
                && fold
                && offset == 0
                && index != 31
                && (read || bytes == 1 && !matches!(index, 9 | 10))
            {
                // The access adds the index itself: [x8,w<index>,uxtw].
                self.index = Some(index);
                self.reached(index, bytes)
            } else if guarded {
                // The address of a local in a register stays in x17 for
                // the accesses that follow, until the local is set, a
                // label or a call.
                let local = fold && (21..=28).contains(&index);
                let mut base = 10;
                if local {
                    base = 17;
                    if !matches!(self.near, Some(n) if n.reg == index && n.held) {
                        self.w(0x8b204111 | (index << 16)); // add x17,x8,w<index>,uxtw
                        let end = match self.near {
                            Some(n) if n.reg == index => n.end,
                            _ => 0,
                        };
                        self.near = Some(Near { reg: index, end, held: true })
                    }
                } else {
                    self.w(0x8b20410a | (index << 16)) // add x10,x8,w<index>,uxtw
                }
                // (An offset that is a multiple of the access's width
                // goes into the access itself, in its scaled form.)
                let scaled = fold
                    && offset > 255
                    && offset.is_multiple_of(bytes)
                    && offset / bytes < 4096
                    && (read || offset + bytes <= 4096);
                if offset >= 4096 && !scaled {
                    self.ai(11, offset);
                    self.w(0x8b0b000a | (base << 5)); // add x10,x<base>,x11
                    base = 10
                } else if offset > 255 && !scaled {
                    self.w(0x9100000a | ((offset as u32) << 10) | (base << 5));
                    base = 10
                }
                // (No read of the last byte if an access before this one
                // reached as far from the same local: memory is one run.)
                let reached = local && matches!(self.near, Some(n) if n.end >= offset + bytes);
                if !read && bytes > 1 && !reached {
                    let last = if offset <= 255 || scaled { offset } else { 0 } + bytes - 1;
                    self.memory_site(true);
                    self.w(0x3940000b | ((last as u32) << 10) | (base << 5)); // ldrb w11,[x<base>,#last]
                }
                if local {
                    self.reached(index, offset + bytes)
                }
                self.via = base;
                self.scaled = scaled
            } else {
                self.w(0x8b09010a); // add x10,x8,x9
            }
        } else {
            if !guarded && constant.is_none() {
                self.x(&[0x89, 0xc0]);
                if add < 128 {
                    self.x(&[0x48, 0x83, 0xc0, add as u8])
                } else if add <= i32::MAX as u64 {
                    self.x(&[0x48, 0x05]);
                    self.w(add as u32)
                } else {
                    self.xi(1, add);
                    self.x(&[0x48, 1, 0xc8])
                }
                self.xi(2, bytes);
                self.x(&[0x48, 0x8b, 0x4d, 32, 0x48, 0x3b, 1]);
                if let Some(done) = rom {
                    self.rom_read(bytes, done);
                }
                self.cond(7, 8, self.bounds);
                if !self.unguarded {
                    self.x(&[0x48, 0x0f, 0x47, 0xc2]);
                }
            }
            if guarded && fold {
                // The access adds the index itself: [rsi+rax+offset].
                self.index = Some(index)
            } else {
                self.x(&[0x48, 0x01, 0xf0]) // add rax,rsi
            }
        }
        if let Some(done) = rom {
            self.bind(done);
        }
        Some(guarded)
    }
    fn memory_site(&mut self, guarded: bool) {
        if guarded || self.sparse {
            self.sites.push((self.bytes.len() as u32, 0));
        }
    }

    // Normalize to the start for instructions that have no displacement.
    fn exact_address(
        &mut self,
        offset: u64,
        bytes: u64,
        address: Arg,
        guards: bool,
        read: bool,
    ) -> Option<bool> {
        let guarded = self.address(0, offset, bytes, address, guards, read, false)?;
        if self.arm() {
            if !guarded {
                self.w(0xd100014a | ((bytes as u32) << 10));
            } else if (1..=255).contains(&offset) {
                self.w(0x9100014a | ((offset as u32) << 10));
            }
        } else if !guarded {
            self.x(&[0x48, 0x83, 0xe8, bytes as u8])
        } else if offset != 0 {
            self.x(&[0x48, 5]);
            self.w(offset as u32)
        }
        Some(guarded)
    }
    pub fn memory(
        &mut self,
        op: u8,
        memory: crate::MemoryType,
        offset: u64,
        slot: u32,
        address: Arg,
        value: Arg,
    ) {
        let store = matches!(op, 0x36..=0x3e | 0xfd);
        // A float read with a float register to go to skips the integer
        // register and the slot between it and its first use.
        let float = match (op, value) {
            (0x2a | 0x2b, Arg::Fp(d)) => Some(d),
            _ => None,
        };
        let bytes = match op {
            0x2c | 0x2d | 0x30 | 0x31 | 0x3a | 0x3c => 1,
            0x2e | 0x2f | 0x32 | 0x33 | 0x3b | 0x3d => 2,
            0x29 | 0x2b | 0x37 | 0x39 => 8,
            0xfc | 0xfd => 16,
            _ => 4,
        };
        let Some(guarded) =
            self.address(memory.initial, offset, bytes, address, true, !store, true)
        else {
            return;
        };
        let folded = self.index.take();
        if self.arm() {
            let ins = match op {
                0x28 | 0x2a | 0x35 => 0xb8400000,
                0x29 | 0x2b => 0xf8400000,
                0x2c => 0x38c00000,
                0x2d | 0x31 => 0x38400000,
                0x2e => 0x78c00000,
                0x2f | 0x33 => 0x78400000,
                0x30 => 0x38800000,
                0x32 => 0x78800000,
                0x34 => 0xb8800000,
                0x36 | 0x38 | 0x3e => 0xb8000000,
                0x37 | 0x39 => 0xf8000000,
                0x3a | 0x3c => 0x38000000,
                0x3b | 0x3d => 0x78000000,
                0xfc => 0x3cc00000,
                0xfd => 0x3c800000,
                _ => unreachable!(),
            };
            let ins = match (float, op) {
                (Some(_), 0x2a) => 0xbc400000, // ldur s
                (Some(_), _) => 0xfc400000,    // ldur d
                _ => ins,
            };
            // A float in a register is stored from there (stur s / stur d).
            let (ins, reg) = if let Some(d) = float {
                (ins, d as u32)
            } else if bytes == 16 {
                (ins, if store {
                    self.fp_src(value, 0)
                } else if let Arg::Fp(d) = value {
                    d as u32
                } else {
                    0
                })
            } else if !store {
                (ins, self.out())
            } else if let Arg::Fp(r) = value {
                (if bytes == 4 { 0xbc000000 } else { 0xfc000000 }, r as u32)
            } else {
                (ins, self.arm_src(value, 0))
            };
            self.memory_site(guarded);
            if let Some(index) = folded {
                // The same access with a register offset: [x8,w<index>,uxtw].
                self.w(ins | 0x204800 | (index << 16) | (8 << 5) | reg)
            } else {
                let displacement = if guarded {
                    if offset <= 255 { offset } else { 0 }
                } else {
                    512 - bytes
                };
                let base = std::mem::replace(&mut self.via, 10);
                if std::mem::take(&mut self.scaled) {
                    // The unsigned offset form: [x<base>,#offset].
                    self.w(ins | 1 << 24 | (((offset / bytes) as u32) << 10) | (base << 5) | reg)
                } else {
                    self.w(ins | ((displacement as u32) << 12) | (base << 5) | reg)
                }
            }
        } else {
            // RAX holds the address. Select the other operand before
            // recording the fault site, which must include every prefix.
            let mut imm = None;
            let (prefix, wide, opcode, reg) = if bytes == 16 {
                let r = if let Arg::Fp(r) = value {
                    r
                } else {
                    self.vload(0, value);
                    0
                };
                (0xf3, false, if store { 0x0f7f } else { 0x0f6f }, r)
            } else if let Arg::Fp(r) = value {
                (
                    if bytes == 4 { 0xf3 } else { 0xf2 },
                    false,
                    if store { 0x0f11 } else { 0x0f10 },
                    r,
                )
            } else if store {
                let reg = match value {
                    Arg::Reg(r) => Self::xreg(r),
                    Arg::Imm(v) if bytes < 8 || v == v as i32 as i64 as u64 => {
                        imm = Some(v as u32);
                        0
                    }
                    _ => {
                        self.load(1, value);
                        1
                    }
                };
                let code = if imm.is_some() { 0xc6 } else { 0x88 };
                (
                    if bytes == 2 { 0x66 } else { 0 },
                    bytes == 8,
                    code + u16::from(bytes != 1),
                    reg,
                )
            } else {
                let reg = self.xout();
                let opcode = match op {
                    0x28..=0x2b | 0x35 => 0x8b,
                    0x2c | 0x30 => 0x0fbe,
                    0x2d | 0x31 => 0x0fb6,
                    0x2e | 0x32 => 0x0fbf,
                    0x2f | 0x33 => 0x0fb7,
                    0x34 => 0x63,
                    _ => unreachable!(),
                };
                (0, bytes == 8 || matches!(op, 0x30 | 0x32 | 0x34), opcode, reg)
            };
            self.memory_site(guarded);
            if prefix != 0 {
                self.x(&[prefix])
            }
            // Even an otherwise empty REX selects dil instead of bh.
            if wide || reg >= 8 || (bytes == 1 && store && reg >= 4) {
                self.x(&[0x40 | ((wide as u8) << 3) | ((reg >> 3) << 2)])
            }
            if opcode > 255 {
                self.x(&[15])
            }
            let mode = if !guarded {
                1
            } else if offset == 0 {
                0
            } else if offset < 128 {
                1
            } else {
                2
            };
            let m = (mode << 6) | ((reg & 7) << 3);
            if folded.is_some() {
                self.x(&[opcode as u8, m | 4, 0x06]) // [rsi+rax+offset]
            } else {
                self.x(&[opcode as u8, m]) // [rax+offset] or [rax-width]
            }
            if !guarded {
                self.x(&[0u8.wrapping_sub(bytes as u8)])
            } else if mode == 1 {
                self.x(&[offset as u8])
            } else if mode == 2 {
                self.w(offset as u32)
            }
            if let Some(v) = imm {
                self.x(&v.to_le_bytes()[..bytes.min(4) as usize])
            }
        }
        if !store && bytes != 16 && float.is_none() {
            self.store(slot)
        }
    }
}

impl Code {
    pub fn check_throw(&mut self) {
        if self.arm() {
            self.w(0x7100001f | (THROWN << 10))
        } else {
            self.x(&[0x83, 0xf8, THROWN as u8])
        }
        self.cond(5, 1, self.exit)
    }
}

impl Code {
    /// Byte permutations lower to a NEON table lookup or, when the mask
    /// selects whole 32-bit lanes, a pair of SSE2 shuffles.
    pub fn shuffle(&mut self, a: Arg, b: Arg, lanes: [u8; 16]) -> bool {
        if self.arm() {
            if lanes == [0, 1, 2, 3, 4, 5, 6, 7, 24, 25, 26, 27, 28, 29, 30, 31] {
                self.vload(0, a);
                let src = self.fp_src(b, 1);
                self.w(0x6e184400 | (src << 5));
                return true;
            }
            self.vload(0, a);
            self.vload(1, b);
            self.w(0x9c000046);
            self.w(0x14000005);
            self.x(&lanes);
            self.w(0x4e062000); // tbl v0.16b,{v0.16b,v1.16b},v6.16b
        } else {
            let mut pick = [0; 4];
            for (i, g) in lanes.as_chunks::<4>().0.iter().enumerate() {
                if g[0] % 4 != 0 || *g != [g[0], g[0] + 1, g[0] + 2, g[0] + 3] {
                    return false;
                }
                pick[i] = g[0] / 4;
            }
            let mut combined = [0xff; 4];
            let mut order = 0;
            for (i, &p) in pick.iter().enumerate() {
                let j = if p < 4 { 0 } else { 2 };
                let k = if combined[j] == 0xff || combined[j] == p {
                    j
                } else if combined[j + 1] == 0xff || combined[j + 1] == p {
                    j + 1
                } else {
                    return false;
                };
                combined[k] = p;
                order |= (k as u8) << (2 * i)
            }
            let mask = combined
                .iter()
                .enumerate()
                .fold(0, |v, (j, k)| v | ((k & 3) << (2 * j)));
            self.vload(0, a);
            self.xmm_op(0, 0xc6, 0, b);
            self.x(&[mask]);
            if order != 0xe4 {
                self.x(&[0x66, 15, 0x70, 0xc0, order])
            }
        }
        self.top = None;
        true
    }
    pub fn arm_vector_unary(&mut self, k: u32, a: Arg, dst: u8) {
        if k <= 0x14 {
            let size = [1, 2, 4, 8, 4, 8][k as usize - 15];
            if let Arg::Fp(r) = a
                && k >= 0x13
            {
                // A float where floats are: dup from its first lane.
                self.w(0x4e000400 | (size << 16) | ((r as u32) << 5) | dst as u32);
                return;
            }
            let src = self.arm_src(a, 0);
            self.w(0x4e000c00 | (size << 16) | (src << 5) | dst as u32)
        } else {
            let src = self.fp_src(a, 0);
            let bits = 8 << ((k - 0x87) / 32);
            let high = k.is_multiple_of(2);
            let unsigned = k & 31 >= 9;
            self.w(0x0f00a400
                | ((high as u32) << 30)
                | ((unsigned as u32) << 29)
                | (bits << 16)
                | (src << 5)
                | dst as u32)
        }
    }
    pub fn shift_i32x4(&mut self, k: u32, a: Arg, count: u32, dst: u8) {
        let n = count & 31;
        if n == 0 {
            self.vload(dst, a);
        } else if self.arm() {
            let src = self.fp_src(a, 0);
            // AdvSIMD encodes left shifts as width+n and right as 2*width-n.
            let (op, imm) = match k {
                0xab => (0x4f005400, 32 + n), // shl
                0xac => (0x4f000400, 64 - n), // sshr
                0xad => (0x6f000400, 64 - n), // ushr
                _ => unreachable!(),
            };
            self.w(op | (imm << 16) | (src << 5) | dst as u32);
        } else {
            self.vload(0, a);
            let op = match k {
                0xab => 0xf0, // pslld
                0xac => 0xe0, // psrad
                0xad => 0xd0, // psrld
                _ => unreachable!(),
            };
            self.x(&[0x66, 0x0f, 0x72, op, n as u8]);
        }
    }
    pub fn vector_op(&mut self, k: u32, a: Arg, b: Arg, dst: u8) {
        // (legacy SSE prefix, opcode, AdvSIMD instruction with V0 and V1)
        let (prefix, ins, arm) = match k {
            0x23 | 0x24 => (0x66, 0x74, 0x6e218c00),
            0x4e => (0, 0x54, 0x4e211c00),
            0x50 => (0, 0x56, 0x4ea11c00),
            0x51 => (0, 0x57, 0x6e211c00),
            0x6e => (0x66, 0xfc, 0x4e218400),
            0x8e => (0x66, 0xfd, 0x4e618400),
            0xae => (0x66, 0xfe, 0x4ea18400),
            0xce => (0x66, 0xd4, 0x4ee18400),
            0x71 => (0x66, 0xf8, 0x6e218400),
            0x91 => (0x66, 0xf9, 0x6e618400),
            0xb1 => (0x66, 0xfa, 0x6ea18400),
            0xd1 => (0x66, 0xfb, 0x6ee18400),
            0x95 => (0x66, 0xd5, 0x4e619c00),
            0x99 => (0x66, 0x3e, 0x6e616400), // pmaxuw / umax .8h
            0xb5 => (0x66, 0x40, 0x4ea19c00), // pmulld / mul .4s
            0xe4..=0xe7 | 0xf0..=0xf3 => {
                let double = k >= 0xf0;
                let i = k as usize % 4;
                (
                    if double { 0x66 } else { 0 },
                    [0x58, 0x5c, 0x59, 0x5e][i],
                    [0x4e21d400, 0x4ea1d400, 0x6e21dc00, 0x6e21fc00][i] | ((double as u32) << 22),
                )
            }
            _ => unreachable!(),
        };
        if self.arm() {
            let rn = self.fp_src(a, 0);
            let rm = self.fp_src(b, 1);
            self.w((arm & !0x1f0000) | (rn << 5) | (rm << 16) | dst as u32);
            if k == 0x24 {
                self.w(0x6e205800 | ((dst as u32) << 5) | dst as u32)
            }
        } else {
            // Non-destructive VEX forms can consume cached locals directly.
            if self.cpu.avx
                && let Arg::Fp(r) = a
            {
                let op = ins as u32 | if matches!(k, 0x99 | 0xb5) { 0x100 } else { 0 };
                self.vex(u8::from(prefix != 0), op, dst, r, b);
                if k == 0x24 {
                    self.x(&[0x66, 15, 0x74, 0xc9, 0x66, 15, 0xef, 0xc1])
                }
                return;
            }
            self.vload(0, a);
            self.xmm_op(prefix, ins as u32 | if matches!(k, 0x99 | 0xb5) { 0x100 } else { 0 }, 0, b);
            if k == 0x24 {
                self.x(&[0x66, 15, 0x74, 0xc9, 0x66, 15, 0xef, 0xc1])
            }
        }
    }
}

impl Code {
    pub fn spill(&mut self, save: bool) {
        for i in 0..self.vectors.len() {
            let s = self.vectors[i];
            if s == u32::MAX {
                continue;
            }
            let r = self.vector_register(i);
            if save {
                self.vstore(r, s)
            } else {
                self.vload(r, Arg::Slot(s))
            }
        }
    }
    // V8..V15 are callee-saved under AAPCS64. Keep V6/V7 for scratch.
    pub fn vector_register(&self, i: usize) -> u8 {
        if !self.arm() || i < 4 {
            i as u8 + 2
        } else {
            i as u8 + 12
        }
    }
    pub fn vload(&mut self, d: u8, src: Arg) {
        match src {
            Arg::Slot(s) => {
                if self.arm() {
                    self.amem(0x3dc00000, d as u32, 19, s * 16, 4)
                } else {
                    self.xmm_op(0, 0x28, d, src)
                }
            }
            Arg::Fp(r) => {
                if r == d {
                    return;
                }
                if self.arm() {
                    self.w(0x4ea01c00 | ((r as u32) << 16) | ((r as u32) << 5) | d as u32)
                } else {
                    self.xmm_op(0, 0x28, d, src)
                }
            }
            // Zero, and on AArch64 the floats that one instruction can
            // name (1.0, 0.5, -2.0 and the like), without the integer
            // register that any other constant comes through.
            Arg::Imm(0) => {
                if self.arm() {
                    self.w(0x2f00e400 | d as u32) // movi d<d>,#0
                } else {
                    self.xmm_op(0, 0x57, d, Arg::Fp(d)) // xorps
                }
            }
            Arg::Imm(v) if self.arm() && Self::float_immediate(v).is_some() => {
                self.w(Self::float_immediate(v).unwrap() | d as u32)
            }
            _ => {
                self.load(0, src);
                if self.arm() {
                    self.w(0x9e670120 | d as u32)
                } else {
                    self.x(&[0x66, 0x48 | (d >> 3) << 2, 15, 0x6e, 0xc0 | ((d & 7) << 3)])
                }
            }
        }
    }
    /// `fmov` of a constant, less its register, if the bits are those of
    /// a float that it can encode: a sign, three bits of exponent and
    /// four of fraction. (A single's bits are a double's low half, and
    /// the instruction clears the rest of the register as a load does.)
    pub fn float_immediate(v: u64) -> Option<u32> {
        let (double, sign, exponent, top, fraction) = if v >> 32 == 0 {
            (0, v >> 31, (v >> 25) & 0x3f, 0x1f, v & 0x7ffff)
        } else {
            (1 << 22, v >> 63, (v >> 54) & 0x1ff, 0xff, v & 0xffff_ffff_ffff)
        };
        // The exponent's first bit is the opposite of the ones under it,
        // which are all alike.
        let b = exponent & 1;
        let pattern = if b == 1 { top } else { top + 1 };
        if fraction != 0 || exponent != pattern {
            return None;
        }
        let low = if double == 0 { (v >> 19) & 0x3f } else { (v >> 48) & 0x3f };
        let imm8 = (sign << 7 | b << 6 | low) as u32;
        Some(0x1e201000 | double | imm8 << 13)
    }
    /// A float scalar. From its slot it is an eight-byte load, as wide as
    /// the store that put it there (see `copy`).
    pub fn fload(&mut self, d: u8, src: Arg) {
        if let Arg::Slot(s) = src {
            if self.arm() {
                self.amem(0xfd400000, d as u32, 19, s * 16, 3)
            } else {
                self.xmm_op(0xf3, 0x7e, d, src)
            }
        } else {
            self.vload(d, src)
        }
    }
    /// The float result of `numeric`, in v0/xmm0: to `fdest` or its slot.
    pub(super) fn float_result(&mut self, s: u32) {
        match self.fdest.take() {
            Some(d) => self.vload(d, Arg::Fp(0)),
            None => self.vstore(0, s),
        }
    }
    /// A float scalar to a slot, as wide as `fload` reads it.
    pub fn fstore(&mut self, r: u8, s: u32) {
        if self.arm() {
            self.amem(0xfd000000, r as u32, 19, s * 16, 3)
        } else {
            self.xmm_op(0x66, 0xd6, r, Arg::Slot(s))
        }
        if self.top == Some(s) {
            self.top = None
        }
    }
    pub fn vstore(&mut self, r: u8, s: u32) {
        if self.arm() {
            self.amem(0x3d800000, r as u32, 19, s * 16, 4)
        } else {
            self.xmm_op(0, 0x29, r, Arg::Slot(s))
        }
        if self.top == Some(s) {
            self.top = None
        }
    }
    fn fp_src(&mut self, v: Arg, scratch: u8) -> u32 {
        if let Arg::Fp(r) = v {
            r as u32
        } else {
            self.vload(scratch, v);
            scratch as u32
        }
    }
    fn scalar_src(&mut self, v: Arg, scratch: u8) -> u32 {
        if let Arg::Fp(r) = v {
            r as u32
        } else {
            self.fload(scratch, v);
            scratch as u32
        }
    }
    pub fn fp_math(&mut self, op: u8, a: Arg, b: Arg, dst: u8) {
        let double = op >= 0xa0;
        let k = if double { op - 0xa0 } else { op - 0x92 } as usize;
        if self.arm() {
            let lhs = self.scalar_src(a, 0);
            let rhs = self.scalar_src(b, 1);
            self.w([0x1e202800, 0x1e203800, 0x1e200800, 0x1e201800][k]
                | ((double as u32) << 22)
                | (rhs << 16)
                | (lhs << 5)
                | dst as u32);
        } else {
            self.fp_binary(double, [0x58, 0x5c, 0x59, 0x5e][k], a, b, dst)
        }
    }
    /// On x64, the scalar SSE operation `op` of `a` and `b` to `dst`.
    fn fp_binary(&mut self, double: bool, op: u8, a: Arg, b: Arg, dst: u8) {
        // The first operand, in a register: the three-operand form
        // reads it there and writes the result where it is wanted.
        let lhs = if self.cpu.avx { self.scalar_src(a, 0) as u8 } else {
            self.fload(0, a);
            0
        };
        let rhs = if matches!(b, Arg::Slot(_) | Arg::Fp(_)) {
            b
        } else {
            self.vload(1, b);
            Arg::Fp(1)
        };
        if self.cpu.avx {
            self.vex(if double { 3 } else { 2 }, op as u32, dst, lhs, rhs)
        } else {
            self.xmm_op(if double { 0xf2 } else { 0xf3 }, op as u32, 0, rhs);
            self.vload(dst, Arg::Fp(0))
        }
    }
    /// Whether two operands are the same value: one local, one register
    /// or one constant.
    pub fn same(x: Arg, y: Arg) -> bool {
        match (x, y) {
            (Arg::Slot(i), Arg::Slot(j)) => i == j,
            (Arg::Fp(i), Arg::Fp(j)) => i == j,
            (Arg::Imm(i), Arg::Imm(j)) => i == j,
            _ => false,
        }
    }
    /// Whether `fp_select` on x64 takes a comparison of `a` and `b` that
    /// picks `yes` or `no` when `no` is a constant other than zero: as a
    /// minimum or maximum, or with SSE4.1 if one of the two is not a
    /// constant.
    pub fn selects(&self, op: u8, a: Arg, b: Arg, yes: Arg, no: Arg) -> bool {
        let k = (op - 0x5b) % 6;
        let crossed = Self::same(yes, b) && Self::same(no, a);
        (k == 2 || k == 3) && (Self::same(yes, a) && Self::same(no, b) || crossed)
            || self.cpu.sse41 && !matches!(yes, Arg::Imm(_))
    }

    /// A float comparison and the branch on it in one: to `l` if it
    /// holds, or with `negate` if it does not, which a NaN makes differ
    /// from the opposite comparison.
    pub fn fp_branch(&mut self, op: u8, a: Arg, b: Arg, negate: bool, l: Label) {
        let double = op >= 0x61;
        let k = op - if double { 0x61 } else { 0x5b };
        // Less-than is greater-than the other way round: the flags of an
        // unordered pair then read as false with no second test.
        let (x, y) = if k == 2 || k == 4 { (b, a) } else { (a, b) };
        let lhs = self.scalar_src(x, 0);
        if self.arm() {
            let rhs = self.scalar_src(y, 1);
            self.w(0x1e202000 | ((double as u32) << 22) | (rhs << 16) | (lhs << 5));
        } else {
            let rhs = if matches!(y, Arg::Slot(_) | Arg::Fp(_)) {
                y
            } else {
                self.vload(1, y);
                Arg::Fp(1)
            };
            self.xmm_op(if double { 0x66 } else { 0 }, 0x2e, lhs as u8, rhs); // ucomiss
        }
        if k < 2 {
            let equal = (k == 0) != negate;
            if self.arm() {
                self.cond(0, !equal as u32, l)
            } else if equal {
                // Equal, and not unordered, which also sets the zero flag.
                let skip = self.label();
                self.cond(10, 0, skip);
                self.cond(4, 0, l);
                self.labels[skip] = self.bytes.len()
            } else {
                self.cond(5, 0, l);
                self.cond(10, 0, l)
            }
        } else {
            let (x, arm) = match (k < 4, negate) {
                (true, false) => (7, 12),
                (true, true) => (6, 13),
                (false, false) => (3, 10),
                (false, true) => (2, 11),
            };
            self.cond(x, arm, l)
        }
    }
    pub fn fp_compare(&mut self, slot: u32, op: u8, a: Arg, b: Arg) {
        let double = op >= 0x61;
        let k = op - if double { 0x61 } else { 0x5b };
        if k < 2 {
            return self.numeric(op, a, b, slot);
        }
        let (x, y) = if k == 2 || k == 4 { (b, a) } else { (a, b) };
        self.fload(0, x);
        self.fload(1, y);
        if self.arm() {
            self.w(0x1e212000 | ((double as u32) << 22));
            let rd = self.out();
            self.w(0x1a9f07e0 | rd | ((if k >= 4 { 11 } else { 13 }) << 12));
        } else {
            if double {
                self.x(&[0x66])
            }
            self.x(&[
                15,
                0x2e,
                0xc1,
                15,
                if k >= 4 { 0x93 } else { 0x97 },
                0xc0,
                15,
                0xb6,
                0xc0,
            ])
        }
        self.store(slot)
    }
    pub fn select_scalar(&mut self, s: u32, a: Arg, b: Arg, cond: Arg) {
        if self.arm() {
            // Each from the register it is in. (The condition first: it
            // may be in x9, which the others are loaded through.)
            let c = match cond {
                Arg::Reg(r) => Self::gpr(r),
                _ => {
                    self.load(2, cond);
                    11
                }
            };
            let rm = self.arm_src(b, 1);
            let rn = self.arm_src(a, 0);
            self.w(0x7100001f | (c << 5)); // cmp w<c>,#0
            let rd = self.out();
            self.w(0x9a801000 | (rm << 16) | (rn << 5) | rd) // csel rd,rn,rm,ne
        } else {
            self.load(2, cond);
            self.load(1, b);
            self.load(0, a);
            self.x(&[0x85, 0xd2, 0x48, 15, 0x44, 0xc1])
        }
        self.store(s)
    }
    /// A float `select` on an integer condition, to register `dst`.
    pub fn fp_pick(&mut self, yes: Arg, no: Arg, cond: Arg, dst: u8) {
        if !self.arm() {
            let (Arg::Slot(c), Arg::Slot(n)) = (cond, no) else { unreachable!() };
            self.load(0, yes);
            self.x(&[0x83]);
            self.xm(7, 3, c * 16);
            self.x(&[0, 0x48, 15, 0x44]); // cmp dword [cond],0; cmovz rax,[no]
            self.xm(0, 3, n * 16);
            return self.vload(dst, Arg::Top);
        }
        // (Not `arm_src`: its register 31 for a zero is the stack
        // pointer to a compare with a constant.)
        let c = match cond {
            Arg::Reg(r) => Self::gpr(r),
            _ => {
                self.load(0, cond);
                9
            }
        };
        self.w(0x7100001f | (c << 5)); // cmp w<c>,#0
        self.top = None;
        let rn = self.scalar_src(yes, 0);
        let rm = self.scalar_src(no, 1);
        self.w(0x1e601c00 | (rm << 16) | (rn << 5) | dst as u32) // fcsel d<dst>,d<rn>,d<rm>,ne
    }
    pub fn convert(&mut self, s: u32, op: u8, v: Arg) {
        if self.arm() {
            // sxtw or a 32-bit mov, from where the operand is to where
            // the result goes.
            let rn = self.arm_src(v, 0);
            let rd = self.out();
            self.w(if op == 0xac { 0x93407c00 | (rn << 5) } else { 0x2a0003e0 | (rn << 16) } | rd);
            self.store(s);
            return;
        }
        let src = if let Arg::Reg(r) = v {
            Self::xreg(r)
        } else {
            self.load(0, v);
            0
        };
        let dst = self.xout();
        let rex = ((dst >> 3) << 2) | (src >> 3) | (u8::from(op == 0xac) << 3);
        if rex != 0 {
            self.x(&[0x40 | rex])
        }
        self.x(&[
            if op == 0xac { 0x63 } else { 0x8b },
            0xc0 | (dst & 7) << 3 | (src & 7),
        ]);
        self.store(s)
    }
}

impl Code {
    /// Division by a validated nonzero constant. On x64 use a fixed-point
    /// reciprocal with one extra precision bit when rounding requires it.
    pub fn unsigned_div(&mut self, op: u8, a: Arg, d: u64) {
        let wide = op >= 0x80;
        let rem = op == 0x70 || op == 0x82;
        if d.is_power_of_two() {
            let ins = match (wide, rem) {
                (true, true) => 0x83,
                (true, false) => 0x88,
                (false, true) => 0x71,
                _ => 0x76,
            };
            self.alu(
                ins,
                a,
                Arg::Imm(if rem {
                    d - 1
                } else {
                    d.trailing_zeros() as u64
                }),
            );
            return;
        }
        self.load(0, a);
        self.top = None;
        if self.arm() {
            let sf = if wide { 1 << 31 } else { 0 };
            self.ai(10, d);
            self.w(sf | if rem { 0x1aca092b } else { 0x1aca0929 });
            if rem {
                self.w(sf | 0x1b0aa569)
            }
            return;
        }
        if !wide {
            // For p = 2^(32+k), k = floor(log2 d), round p/d up if the
            // error in d*m is at most 2^k. Then n*m overshoots n*p/d
            // by less than p/d, too little to cross a quotient boundary.
            // Otherwise round down and use (n+1)*m. Its error is
            // (p - (n+1)*(p % d))/d, also in [0,p/d). The full product
            // fits in 64 bits even when n+1 is 2^32.
            let k = d.ilog2();
            let power = 1u64 << (32 + k);
            let down = d - power % d > 1 << k;
            let m = power / d + u64::from(!down);
            self.xi(1, m);
            // Zero-extend into edx for a remainder, keeping eax intact.
            let q = if rem { 2 } else { 0 };
            self.x(&[0x89, 0xc0 | q, 0x48, 15, 0xaf, 0xc1 | (q << 3)]);
            if down {
                self.x(&[0x48, 0x01, 0xc8 | q]) // add q,rcx
            }
            self.x(&[0x48, 0xc1, 0xe8 | q, 32 + k as u8]);
            if rem {
                self.x(&[0x69, 0xd2]); // imul edx,edx,d
                self.w(d as u32);
                self.x(&[0x29, 0xd0]) // sub eax,edx
            }
            return;
        }
        // The 64-bit reciprocal may need one extra bit.
        let shift = d.ilog2();
        let power = 1u128 << (64 + shift);
        let m = power / d as u128;
        let r = power % d as u128;
        let extra = d as u128 - r > 1u128 << shift;
        let multiplier = if extra {
            2 * m + (2 * r >= d as u128) as u128 + 1
        } else {
            m + 1
        };
        if extra || rem {
            self.x(&[0x49, 0x89, 0xc0])
        }
        self.xi(1, multiplier as u64);
        self.x(&[0x48, 0xf7, 0xe1]);
        if extra {
            self.x(&[0x4c, 0x01, 0xc2, 0x48, 0xd1, 0xda])
        }
        self.x(&[0x48, 0xc1, 0xea, shift as u8]);
        if rem {
            self.xi(1, d);
            self.x(&[0x48, 15, 0xaf, 0xd1, 0x4c, 0x89, 0xc0, 0x48, 0x29, 0xd0])
        } else {
            self.x(&[0x48, 0x89, 0xd0])
        }
    }
}

impl Code {
    // VBLENDVPS/PD selects the second source where xmm0 has a sign bit.
    fn blend(&mut self, double: bool, dst: u8, first: u8, second: Arg) {
        self.vex(1, if double { 0x24b } else { 0x24a }, dst, first, second);
        self.x(&[0]);
    }

    // An unordered comparison selects the true arm only for ne.
    pub fn fp_select(&mut self, op: u8, a: Arg, b: Arg, yes: Arg, no: Arg, dst: u8) {
        let double = op >= 0x61;
        let k = op - if double { 0x61 } else { 0x5b };
        let (x, y) = if k == 2 || k == 4 { (a, b) } else { (b, a) };
        if self.arm() {
            let rn = self.scalar_src(x, 0);
            let rm = self.scalar_src(y, 1);
            self.w(0x1e202000 | (rn << 5) | (rm << 16) | ((double as u32) << 22));
            let rn = self.scalar_src(yes, 0);
            let rm = self.scalar_src(no, 1);
            let cc = [0, 1, 4, 4, 9, 9][k as usize];
            self.w(0x1e200c00
                | (rn << 5)
                | (rm << 16)
                | (cc << 12)
                | ((double as u32) << 22)
                | dst as u32)
        } else {
            // `a < b ? a : b` is what MINSS computes of a and b, NaNs
            // and zeros of either sign included (the second operand,
            // unless the first is less), and `a > b ? a : b` is MAXSS.
            // The other way round they are each other, of b and a.
            let straight = Self::same(yes, a) && Self::same(no, b);
            if (k == 2 || k == 3) && (straight || Self::same(yes, b) && Self::same(no, a)) {
                let (first, second) = if straight { (a, b) } else { (b, a) };
                let min = (k == 2) == straight;
                return self.fp_binary(double, if min { 0x5d } else { 0x5f }, first, second, dst);
            }
            // With SSE4.1 one blend picks by the mask in xmm0: the value
            // that is in a register or a slot over the other one, which
            // may be a constant. (For `no` over `yes` the comparison is
            // the negated one, which a NaN makes differ from its
            // opposite.)
            let blend = self.cpu.sse41 && !matches!(no, Arg::Imm(0));
            let over = blend && matches!(yes, Arg::Imm(_));
            let predicate = [0, 4, 1, 1, 2, 2][k as usize];
            self.fp_binary(double, 0xc2, x, y, 0);
            self.x(&[predicate ^ if over { 4 } else { 0 }]);
            if blend {
                let (under, top) = if over { (yes, no) } else { (no, yes) };
                if self.cpu.avx {
                    let first = self.scalar_src(under, 1);
                    return self.blend(double, dst, first as u8, top);
                }
                self.fload(1, under);
                self.xmm_op(0x66, if double { 0x115 } else { 0x114 }, 1, top); // blendvps xmm1,top
                return self.vload(dst, Arg::Fp(1));
            }
            if matches!(no, Arg::Imm(0)) {
                // (Zero where the mask is clear is the mask's own doing.)
                let yes = self.scalar_src(yes, 1);
                self.xmm_op(0, 0x54, 0, Arg::Fp(yes as u8));
            } else {
                self.fload(1, yes);
                self.x(&[15, 0x54, 0xc8]);
                self.xmm_op(0, 0x55, 0, no);
                self.x(&[15, 0x56, 0xc1]);
            }
            self.vload(dst, Arg::Fp(0))
        }
    }
}

#[test]
fn arm_logical_immediates() {
    // Construct all legal encodings independently, by walking the bits.
    for width in [32u32, 64] {
        let wide = width == 64;
        for size in [2, 4, 8, 16, 32, 64].into_iter().filter(|&s| s <= width) {
            for ones in 1..size {
                for rotate in 0..size {
                    let mut mask = 0u64;
                    for bit in 0..width {
                        if (bit + rotate) % size < ones {
                            mask |= 1 << bit;
                        }
                    }
                    let encoded = Code::arm_mask(mask, wide).unwrap();
                    let scale = (encoded >> 22) << 6 | (!(encoded >> 10) & 63);
                    assert_eq!(1 << scale.ilog2(), size);
                    assert_eq!(((encoded >> 10) & (size - 1)) + 1, ones);
                    assert_eq!((encoded >> 16) & 63, rotate);
                }
            }
        }
        for invalid in [0, u64::MAX, 0x55, 0x8101, 0x33331333] {
            assert!(Code::arm_mask(invalid, wide).is_none());
        }
    }
    let mut c = Code::new(Target::Aarch64Linux);
    c.ai(10, 0x8080_8080_8080_8080);
    assert_eq!(c.bytes.len(), 4);
}
