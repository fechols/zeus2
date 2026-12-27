//! Encoders for the common register machine. RBX/X19 holds the value frame,
//! RBP/X20 the instance. Native return addresses never enter guest memory.
use crate::Target;
use anyhow::{Result, ensure};

#[derive(Clone, Copy)]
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
pub(crate) type Label = usize;
pub(crate) struct Code {
    #[cfg(test)]
    pub service: Option<u32>,
    pub cpu: Cpu,
    traps: [Option<Label>; 7],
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
    pub locations: bool,
    labels: Vec<usize>,
    fixups: Vec<(usize, Label)>,
    pub exit: Label,
    pub bounds: Label,
    stack: Label,
    frame_patch: usize,
    pub top: Option<u32>,
    pub cached: usize,
    pub vectors: [u32; 12],
}

impl Code {
    pub fn new(target: Target) -> Self {
        Self {
            target,
            #[cfg(test)]
            service: None,
            cpu: Cpu::default(),
            traps: [None; 7],
            function: None,
            unguarded: false,
            guard_pages: false,
            rom: false,
            sparse: false,
            functions: 0,
            sites: vec![],
            first_site: 0,
            locations: false,
            bytes: Vec::new(),
            labels: vec![],
            fixups: vec![],
            exit: 0,
            bounds: 0,
            stack: 0,
            frame_patch: 0,
            top: None,
            cached: 0,
            vectors: [u32::MAX; 12],
        }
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
        self.labels[l] = self.bytes.len()
    }
    fn rel(&mut self, l: Label) {
        self.fixups.push((self.bytes.len(), l));
        self.w(0)
    }
    pub fn jump(&mut self, l: Label) {
        if !self.arm() {
            self.x(&[0xe9])
        }
        self.rel(l);
        self.top = None;
    }
    // x86 condition code and its equivalent in the ARM flags.
    fn cond(&mut self, x: u8, a: u32, l: Label) {
        if self.arm() {
            // Back edges normally fit in one conditional instruction.
            if let Some(delta) = self.bytes.len().checked_sub(self.labels[l])
                && delta <= 1 << 20
            {
                self.w(0x54000000 | ((0u32.wrapping_sub(delta as u32) >> 2 & 0x7ffff) << 5) | a);
                return;
            }
            self.w(0x54000040 | (a ^ 1))
        } else {
            self.x(&[15, 0x80 + x])
        }
        self.rel(l)
    }
    pub fn test(&mut self, nonzero: bool, l: Label) {
        if self.arm() {
            self.w(0x7100013f)
        } else {
            self.x(&[0x85, 0xc0])
        }
        self.cond(4 + nonzero as u8, nonzero as u32, l)
    }
    fn status(&mut self, l: Label) {
        if self.arm() {
            self.w(0x7100001f)
        } else {
            self.x(&[0x85, 0xc0])
        }
        self.cond(5, 1, l)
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
    fn ai(&mut self, reg: u32, v: u64) {
        if !v <= 65535 {
            self.w(0x92800000 | ((!v as u32) << 5) | reg);
            return;
        }
        self.w(0xd2800000 | (((v as u32) & 65535) << 5) | reg);
        for i in 1..4 {
            let part = ((v >> (i * 16)) & 65535) as u32;
            if part != 0 {
                self.w(0xf2800000 | (i << 21) | (part << 5) | reg)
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
        self.traps = [None; 7];
        self.vectors = [u32::MAX; 12];
        self.labels.clear();
        self.fixups.clear();
        self.top = None;
        self.first_site = self.sites.len();
        self.exit = self.label();
        self.bounds = self.label();
        self.stack = self.label();
        // Preserve register pairs selected for integer locals across calls.
        for pair in 0..self.cached.div_ceil(2) as u32 {
            if self.arm() {
                self.w(0xa9bf5bf5 + pair * 0x802)
            } else {
                self.x(&[0x41, 0x54 + 2 * pair as u8, 0x41, 0x55 + 2 * pair as u8])
            }
        }
        if self.arm() {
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
            self.x(&[
                0x53,
                0x55,
                0x48,
                0x83,
                0xec,
                if self.win() { 40 } else { 8 },
            ]);
            if self.win() {
                self.x(&[0x48, 0x89, 0xcd, 0x48, 0x89, 0xd3])
            } else {
                self.x(&[0x48, 0x89, 0xfd, 0x48, 0x89, 0xf3])
            }
            self.poll_cancel();
            self.x(&[0x48, 0x8d, 0x83]);
            self.frame_patch = self.bytes.len();
            self.w(0);
            self.x(&[0x48, 0x3b, 0x45, 40]);
        }
        self.cond(7, 8, self.stack);
    }
    pub fn ret(&mut self, value: u32) {
        if self.arm() {
            self.ai(0, value as u64)
        } else if value == 0 {
            self.x(&[0x31, 0xc0])
        } else {
            self.xi(0, value as u64)
        }
        self.jump(self.exit)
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
            || self.fixups.iter().any(|&(_, label)| label == self.bounds)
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
            let done = self.label();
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
        }
        if self.arm() {
            self.w(0xf9400bfe);
            self.w(0xa8c253f3);
            for pair in (0..self.cached.div_ceil(2) as u32).rev() {
                self.w(0xa8c15bf5 + pair * 0x802)
            }
            self.w(0xd65f03c0);
        } else {
            self.x(&[
                0x48,
                0x83,
                0xc4,
                if self.win() { 40 } else { 8 },
                0x5d,
                0x5b,
            ]);
            for pair in (0..self.cached.div_ceil(2) as u8).rev() {
                self.x(&[0x41, 0x5d + 2 * pair, 0x41, 0x5c + 2 * pair])
            }
            self.x(&[0xc3])
        }
        for i in 0..self.fixups.len() {
            let (pos, l) = self.fixups[i];
            let addr = self.labels[l];
            ensure!(addr != usize::MAX, "unresolved branch");
            let delta = addr as i64 - pos as i64;
            if self.arm() {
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
    pub fn load(&mut self, r: u8, v: Arg) {
        if matches!(v, Arg::Top) {
            if r != 0 {
                if self.arm() {
                    self.w(0xaa0903e9 + r as u32)
                } else {
                    self.x(&[0x48, 0x89, 0xc0 + r])
                }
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
                    self.x(&[0x66, 0x48, 15, 0x7e, 0xc0 | (f << 3) | r])
                }
            }
            Arg::Reg(reg) => {
                if self.arm() {
                    self.w(0xaa0003e0 | ((21 + reg as u32) << 16) | (9 + r as u32))
                } else {
                    self.x(&[0x4c, 0x89, 0xe0 | (reg << 3) | r])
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
        if self.arm() {
            self.amem(0xf9000000, 9, 19, i * 16, 3)
        } else {
            self.x(&[0x48, 0x89]);
            self.xm(0, 3, i * 16)
        }
        self.top = Some(i)
    }
    pub fn cache(&mut self, reg: u8, src: Arg) {
        if let Arg::Reg(r) = src
            && r == reg
        {
            return;
        }
        if self.arm() {
            let rd = 21 + reg as u32;
            match src {
                Arg::Imm(v) => self.ai(rd, v),
                Arg::Slot(i) => self.amem(0xf9400000, rd, 19, i * 16, 3),
                Arg::Reg(r) => self.w(0xaa0003e0 | ((21 + r as u32) << 16) | rd),
                Arg::Top => self.w(0xaa0903e0 | rd),
                Arg::Fp(_) => unreachable!(),
            }
            return;
        }
        self.load(0, src);
        self.x(&[0x49, 0x89, 0xc4 + reg])
    }
    pub fn clear_locals(&mut self, from: u32, to: u32) {
        if self.arm() {
            for i in from..to {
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
            self.x(&[0x66, 15, 0xef, 0xc0]);
            for i in from..to {
                self.vstore(0, i)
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
    pub fn copy(&mut self, from: u32, to: u32) {
        if from == to {
            return;
        }
        if self.arm() {
            self.amem(0x3dc00000, 0, 19, from * 16, 4);
            self.amem(0x3d800000, 0, 19, to * 16, 4);
        } else {
            self.x(&[0xf3, 15, 0x6f]);
            self.xm(0, 3, from * 16);
            self.x(&[0xf3, 15, 0x7f]);
            self.xm(0, 3, to * 16);
        }
        if self.top == Some(to) {
            self.top = None
        }
    }
    pub fn global(&mut self, store: bool, g: u32, s: u32) {
        self.top = None;
        let (from, a, to, b) = if store {
            (false, s, true, g)
        } else {
            (true, g, false, s)
        };
        if self.arm() {
            self.w(0xf9400a89);
            self.amem(0x3dc00000, 0, if from { 9 } else { 19 }, a * 16, 4);
            self.amem(0x3d800000, 0, if to { 9 } else { 19 }, b * 16, 4);
        } else {
            self.x(&[0x48, 0x8b, 0x45, 16, 0xf3, 15, 0x6f]);
            self.xm(0, if from { 0 } else { 3 }, a * 16);
            self.x(&[0xf3, 15, 0x7f]);
            self.xm(0, if to { 0 } else { 3 }, b * 16);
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
    pub fn helper(&mut self, id: u32, slot: u32, imm: u64, fail: Option<Label>) {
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
        self.args(slot);
        if self.arm() {
            self.ai(2, imm);
            self.w(0xf9400289);
            self.amem(0xf9400000, 9, 9, id * 8, 3);
            self.w(0xd63f0120)
        } else {
            self.xi(if self.win() { 8 } else { 2 }, imm);
            self.x(&[0x48, 0x8b, 0x45, 0, 0xff]);
            self.xm(2, 0, id * 8)
        }
        self.spill(false);
        if let Some(l) = fail {
            self.status(l)
        }
    }
    pub fn call(&mut self, f: Option<u32>, slot: u32, fail: Label) {
        self.spill(true);
        self.args(slot);
        // A table of immutable native addresses gives constant-size relocations,
        // including across the ARM BL range. Indirect calls already have the checked address in x9/rax.
        if self.arm() {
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
        self.spill(false);
        self.status(fail)
    }
    pub fn catch(&mut self, l: Label) {
        if self.arm() {
            self.w(0x7100001f)
        } else {
            self.x(&[0x85, 0xc0])
        }
        self.cond(4, 0, l)
    }
}

impl Code {
    pub fn cmp(&mut self, op: u8, a: Arg, b: Arg, branch: Option<Label>) {
        let wide = op >= 0x50;
        let k = (op - if wide { 0x50 } else { 0x45 }) as usize;
        let x = [4, 4, 5, 12, 2, 15, 7, 14, 6, 13, 3][k];
        let arm = [0, 0, 1, 11, 3, 12, 8, 13, 9, 10, 2][k];
        if self.arm() {
            let rn = self.arm_src(a, 0);
            let sf = if wide { 1 << 31 } else { 0 };
            if let Arg::Imm(v) = b
                && v < 4096
                && rn != 31
            {
                self.w(sf | 0x7100001f | ((v as u32) << 10) | (rn << 5));
            } else {
                let rm = self.arm_src(b, 1);
                self.w(sf | 0x6b00001f | (rm << 16) | (rn << 5));
            }
        } else {
            self.load(0, a);
            if let Arg::Imm(v) = b
                && v == 0
            {
                if wide {
                    self.x(&[0x48])
                }
                self.x(&[0x85, 0xc0])
            } else {
                self.load(1, b);
                if wide {
                    self.x(&[0x48])
                }
                self.x(&[0x39, 0xc8])
            }
        }
        self.top = None;
        if let Some(l) = branch {
            self.cond(x, arm, l)
        } else if self.arm() {
            self.w(0x1a9f07e9 | ((arm ^ 1) << 12))
        } else {
            self.x(&[15, 0x90 + x, 0xc0, 15, 0xb6, 0xc0])
        }
    }
    fn arm_src(&mut self, a: Arg, tmp: u8) -> u32 {
        match a {
            Arg::Reg(r) => 21 + r as u32,
            Arg::Imm(0) => 31,
            _ => {
                self.load(tmp, a);
                9 + tmp as u32
            }
        }
    }
    /// AArch64 can consume a shifted register as the second source of a
    /// logical operation. A following local.set can also supply its destination.
    pub fn arm_alu(&mut self, op: u8, a: Arg, b: Arg, shift: u32, dst: Option<u8>) {
        let wide = op >= 0x7c;
        let k = if wide { op - 0x7c } else { op - 0x6a };
        let sf = if wide { 1 << 31 } else { 0 };
        let rd = dst.map_or(9, |r| 21 + r as u32);
        let rn = self.arm_src(a, 0);
        self.top = None;
        let base = sf | (rn << 5) | rd;
        if let Arg::Imm(v) = b {
            let signed = if wide { v as i64 } else { v as i32 as i64 };
            if k <= 1 && signed.unsigned_abs() < 4096 && rn != 31 {
                let sub = k as u32 ^ (signed < 0) as u32;
                self.w(base | 0x11000000 | (sub << 30) | ((signed.unsigned_abs() as u32) << 10));
                return;
            }
            let bits = if wide { 64 } else { 32 };
            if k == 7 && v != 0 && v.wrapping_add(1).is_power_of_two() && v.trailing_ones() < bits {
                self.w(base | 0x12000000 | ((wide as u32) << 22) | ((v.trailing_ones() - 1) << 10));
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
        let mut rm = self.arm_src(b, 1);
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
            self.load(1, b);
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
    fn address(
        &mut self,
        initial: u64,
        offset: u64,
        bytes: u64,
        address: Arg,
        guards: bool,
        read: bool,
    ) -> Option<bool> {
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
        // touching the guard page. Check its entire range before any write,
        // including vector lane stores that come through exact_address.
        let guarded = guards
            && self.guard_pages
            && constant.is_none()
            && add <= crate::fault::GUARD
            && (read || bytes == 1 || !self.arm());
        let rom = (read && self.rom && !guarded && constant.is_none()).then(|| self.label());
        self.load(0, constant.map_or(address, Arg::Imm));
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
            self.w(0xf9400e8a);
            if guarded {
                self.w(0x8b29414a); // add x10,x10,w9,uxtw
                if offset >= 4096 {
                    self.ai(11, offset);
                    self.w(0x8b0b014a); // add x10,x10,x11
                } else if offset > 255 {
                    self.w(0x9100014a | ((offset as u32) << 10));
                }
            } else {
                self.w(0x8b09014a);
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
            if guarded {
                self.x(&[0x89, 0xc0]); // mov eax,eax (clear high bits)
            }
            self.x(&[0x48, 3, 0x45, 24]);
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
        let guarded = self.address(0, offset, bytes, address, guards, read)?;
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
        let bytes = match op {
            0x2c | 0x2d | 0x30 | 0x31 | 0x3a | 0x3c => 1,
            0x2e | 0x2f | 0x32 | 0x33 | 0x3b | 0x3d => 2,
            0x29 | 0x2b | 0x37 | 0x39 => 8,
            0xfc | 0xfd => 16,
            _ => 4,
        };
        let Some(guarded) =
            self.address(memory.initial, offset, bytes, address, true, !store)
        else {
            return;
        };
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
            let reg = if bytes == 16 {
                if store {
                    self.fp_src(value, 0)
                } else if let Arg::Fp(d) = value {
                    d as u32
                } else {
                    0
                }
            } else {
                if store {
                    self.load(0, value)
                }
                9
            };
            self.memory_site(guarded);
            let displacement = if guarded {
                if offset <= 255 { offset } else { 0 }
            } else {
                512 - bytes
            };
            self.w(ins | ((displacement as u32) << 12) | (10 << 5) | reg);
        } else {
            if store {
                if bytes == 16 {
                    self.vload(0, value)
                } else {
                    self.load(1, value)
                }
            }
            let ins: &[u8] = match op {
                0x28 | 0x2a | 0x35 => &[0x8b, 0x40],
                0x29 | 0x2b => &[0x48, 0x8b, 0x40],
                0x2c => &[15, 0xbe, 0x40],
                0x2d | 0x31 => &[15, 0xb6, 0x40],
                0x2e => &[15, 0xbf, 0x40],
                0x2f | 0x33 => &[15, 0xb7, 0x40],
                0x30 => &[0x48, 15, 0xbe, 0x40],
                0x32 => &[0x48, 15, 0xbf, 0x40],
                0x34 => &[0x48, 0x63, 0x40],
                0x36 | 0x38 | 0x3e => &[0x89, 0x48],
                0x37 | 0x39 => &[0x48, 0x89, 0x48],
                0x3a | 0x3c => &[0x88, 0x48],
                0x3b | 0x3d => &[0x66, 0x89, 0x48],
                0xfc => &[0xf3, 15, 0x6f, 0x40],
                0xfd => &[0xf3, 15, 0x7f, 0x40],
                _ => unreachable!(),
            };
            self.memory_site(guarded);
            if guarded {
                // The final byte is ModR/M with RAX + disp8. Switch to
                // no displacement or disp32 as required by the immediate.
                let (modrm, prefix) = ins.split_last().unwrap();
                self.x(prefix);
                if offset == 0 {
                    self.x(&[*modrm - 0x40]);
                } else if offset < 128 {
                    self.x(&[*modrm, offset as u8]);
                } else {
                    self.x(&[*modrm + 0x40]);
                    self.w(offset as u32);
                }
            } else {
                self.x(ins);
                self.x(&[0u8.wrapping_sub(bytes as u8)]);
            }
        }
        if !store && bytes != 16 {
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
            self.x(&[15, 0xc6]);
            self.vector_rhs(b);
            self.x(&[mask]);
            if order != 0xe4 {
                self.x(&[0x66, 15, 0x70, 0xc0, order])
            }
        }
        self.top = None;
        true
    }
    fn vector_rhs(&mut self, src: Arg) {
        match src {
            Arg::Slot(i) => self.xm(0, 3, i * 16),
            Arg::Fp(r) => self.x(&[0xc0 | r]),
            _ => unreachable!(),
        }
    }
    pub fn arm_vector_unary(&mut self, k: u32, a: Arg, dst: u8) {
        if k <= 0x14 {
            let size = [1, 2, 4, 8, 4, 8][k as usize - 15];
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
                let v = 0x80 | ((!r & 15) << 3) | u8::from(prefix != 0);
                if matches!(k, 0x99 | 0xb5) {
                    self.x(&[0xc4, 0xe2, v, ins])
                } else {
                    self.x(&[0xc5, v, ins])
                }
                self.vector_rhs(b);
                if k == 0x24 {
                    self.x(&[0x66, 15, 0x74, 0xc9, 0x66, 15, 0xef, 0xc1])
                }
                return;
            }
            self.vload(0, a);
            if prefix != 0 {
                self.x(&[prefix])
            }
            if matches!(k, 0x99 | 0xb5) {
                self.x(&[15, 0x38, ins]);
            } else {
                self.x(&[15, ins]);
            }
            self.vector_rhs(b);
            if k == 0x24 {
                self.x(&[0x66, 15, 0x74, 0xc9, 0x66, 15, 0xef, 0xc1])
            }
        }
    }
}

impl Code {
    pub fn spill(&mut self, save: bool) {
        for (i, s) in self.vectors.into_iter().enumerate() {
            if s == u32::MAX {
                break;
            }
            let r = Self::vector_register(i);
            if save {
                self.vstore(r, s)
            } else {
                self.vload(r, Arg::Slot(s))
            }
        }
    }
    // V8..V15 are callee-saved under AAPCS64. Keep V6/V7 for scratch.
    pub fn vector_register(i: usize) -> u8 {
        if i < 4 { i as u8 + 2 } else { i as u8 + 12 }
    }
    pub fn vload(&mut self, d: u8, src: Arg) {
        match src {
            Arg::Slot(s) => {
                if self.arm() {
                    self.amem(0x3dc00000, d as u32, 19, s * 16, 4)
                } else {
                    self.x(&[15, 0x28]);
                    self.xm(d, 3, s * 16)
                }
            }
            Arg::Fp(r) => {
                if r == d {
                    return;
                }
                if self.arm() {
                    self.w(0x4ea01c00 | ((r as u32) << 16) | ((r as u32) << 5) | d as u32)
                } else {
                    self.x(&[15, 0x28, 0xc0 | (d << 3) | r])
                }
            }
            _ => {
                self.load(0, src);
                if self.arm() {
                    self.w(0x9e670120 | d as u32)
                } else {
                    self.x(&[0x66, 0x48, 15, 0x6e, 0xc0 | (d << 3)])
                }
            }
        }
    }
    pub fn vstore(&mut self, r: u8, s: u32) {
        if self.arm() {
            self.amem(0x3d800000, r as u32, 19, s * 16, 4)
        } else {
            self.x(&[15, 0x29]);
            self.xm(r, 3, s * 16)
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
    pub fn fp_math(&mut self, op: u8, a: Arg, b: Arg, dst: u8) {
        let double = op >= 0xa0;
        let k = if double { op - 0xa0 } else { op - 0x92 } as usize;
        if self.arm() {
            let lhs = self.fp_src(a, 0);
            let rhs = self.fp_src(b, 1);
            self.w([0x1e202800, 0x1e203800, 0x1e200800, 0x1e201800][k]
                | ((double as u32) << 22)
                | (rhs << 16)
                | (lhs << 5)
                | dst as u32);
        } else {
            if self.cpu.avx
                && let Arg::Fp(r) = a
                && matches!(b, Arg::Fp(_) | Arg::Slot(_))
            {
                self.x(&[
                    0xc5,
                    0x80 | ((!r & 15) << 3) | if double { 3 } else { 2 },
                    [0x58, 0x5c, 0x59, 0x5e][k],
                ]);
                self.vector_rhs(b);
                return;
            }
            self.vload(0, a);
            let rhs = if matches!(b, Arg::Slot(_) | Arg::Fp(_)) {
                b
            } else {
                self.vload(1, b);
                Arg::Fp(1)
            };
            self.x(&[
                if double { 0xf2 } else { 0xf3 },
                15,
                [0x58, 0x5c, 0x59, 0x5e][k],
            ]);
            self.vector_rhs(rhs)
        }
    }

    pub fn fp_compare(&mut self, slot: u32, op: u8, a: Arg, b: Arg) {
        let double = op >= 0x61;
        let k = op - if double { 0x61 } else { 0x5b };
        let (x, y) = if k == 2 || k == 4 { (b, a) } else { (a, b) };
        self.vload(0, x);
        self.vload(1, y);
        if self.arm() {
            self.w(0x1e212000 | ((double as u32) << 22));
            self.w(0x1a9f07e9 | ((if k >= 4 { 11 } else { 13 }) << 12));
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
        self.load(2, cond);
        self.load(1, b);
        self.load(0, a);
        if self.arm() {
            self.w(0x7100017f);
            self.w(0x9a8a1129)
        } else {
            self.x(&[0x85, 0xd2, 0x48, 15, 0x44, 0xc1])
        }
        self.store(s)
    }
    pub fn convert(&mut self, s: u32, op: u8, v: Arg) {
        self.load(0, v);
        if self.arm() {
            self.w(if op == 0xac { 0x93407d29 } else { 0x2a0903e9 })
        } else if op == 0xac {
            self.x(&[0x48, 0x63, 0xc0])
        } else {
            self.x(&[0x89, 0xc0])
        }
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
            self.x(&[0x89, 0xc0])
        }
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
    // Use a mask (SSE2) or FCSEL (AArch64) for comparison immediately
    // consumed by select. Ordered comparisons leave NaNs on the false arm.
    pub fn fp_select(&mut self, op: u8, a: Arg, b: Arg, yes: Arg, no: Arg) {
        let double = op >= 0x61;
        let k = op - if double { 0x61 } else { 0x5b };
        let (x, y) = if k == 2 || k == 4 { (a, b) } else { (b, a) };
        if self.arm() {
            let rn = self.fp_src(x, 0);
            let rm = self.fp_src(y, 1);
            self.w(0x1e202000 | (rn << 5) | (rm << 16) | ((double as u32) << 22));
            let rn = self.fp_src(yes, 0);
            let rm = self.fp_src(no, 1);
            let cc = if k >= 4 { 9 } else { 4 };
            self.w(0x1e200c00 | (rn << 5) | (rm << 16) | (cc << 12) | ((double as u32) << 22))
        } else {
            self.vload(0, x);
            self.vload(1, y);
            self.x(&[
                if double { 0xf2 } else { 0xf3 },
                15,
                0xc2,
                0xc1,
                if k >= 4 { 2 } else { 1 },
            ]);
            self.vload(1, yes);
            self.x(&[15, 0x54, 0xc8, 15, 0x55]);
            match no {
                Arg::Fp(r) => self.x(&[0xc0 | r]),
                Arg::Slot(s) => self.xm(0, 3, s * 16),
                _ => unreachable!(),
            }
            self.x(&[15, 0x56, 0xc1]);
        }
    }
}
