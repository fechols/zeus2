//! Wasm SIMD. Keep the original lane widths at the memory boundary and
//! normalize relaxed opcodes to Zeus's deterministic choices before lowering.
//! Other values wait in registers while these run: the head of `code.rs`
//! lists the few a lowering may write.
use super::*;
mod neon;
mod sse;
impl Code {
    pub fn general_shuffle(&mut self, a: Arg, b: Arg, lanes: [u8; 16], s: u32) {
        // SSE2 extracts through EAX and SSSE3/AVX2 load masks through
        // RAX. A pending scalar (often the store address) must be reloaded.
        self.top = None;
        self.vload(0, a);
        self.vload(1, b);
        if self.cpu.vbmi {
            self.scratch(2, true);
            self.x(&[0xf3, 15, 0x6f, 0x15, 2, 0, 0, 0, 0xeb, 16]);
            self.x(&lanes);
            self.x(&[0x62, 0xf2, 0x6d, 0x08, 0x7d, 0xc1]); // vpermt2b xmm0,xmm2,xmm1
            self.scratch(2, false);
        } else if self.cpu.ssse3 {
            // Two shuffles with disjoint masks. Literal data follows the branch.
            self.x(&[0x48, 0x8d, 0x05, 0x02, 0x00, 0x00, 0x00]); // lea rax,[rip+2]
            self.x(&[0xeb, 32]);
            self.x(&lanes.map(|i| if i < 16 { i } else { 128 }));
            self.x(&lanes.map(|i| if i >= 16 { i - 16 } else { 128 }));
            if self.cpu.avx2 {
                self.x(&[
                    0xc4, 0xe2, 0x79, 0x00, 0x00, 0xc4, 0xe2, 0x71, 0x00, 0x48, 0x10, 0x66, 0x0f,
                    0xeb, 0xc1,
                ]); // vpshufb xmm0,xmm0,[rax];vpshufb xmm1,xmm1,[rax+16];por xmm0,xmm1
            } else {
                self.scratch(2, true);
                self.x(&[
                    0xf3, 0x0f, 0x6f, 0x10, 0x66, 0x0f, 0x38, 0x00, 0xc2, 0xf3, 0x0f, 0x6f, 0x50,
                    0x10, 0x66, 0x0f, 0x38, 0x00, 0xca, 0x66, 0x0f, 0xeb, 0xc1,
                ]); // movdqu xmm2,[rax];pshufb xmm0,xmm2;movdqu xmm2,[rax+16];pshufb xmm1,xmm2;por xmm0,xmm1
                self.scratch(2, false)
            }
        } else {
            self.vstore(0, s + 1);
            self.vstore(1, s + 2);
            for (i, j) in lanes.into_iter().enumerate() {
                self.x(&[15, 0xb6]);
                self.xm(0, 3, (s + 1) * 16 + j as u32);
                self.x(&[0x88]);
                self.xm(0, 3, s * 16 + i as u32);
            }
            self.vload(0, Arg::Slot(s));
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn simd(
        &mut self,
        id: u32,
        [a, b, c]: [Arg; 3],
        s: u32,
        lane: u8,
        offset: u64,
        dst: u8,
    ) -> bool {
        let id = match id {
            0x100 => 14,
            0x101..=0x104 => [0xf8, 0xf9, 0xfc, 0xfd][(id - 0x101) as usize],
            0x109..=0x10c => 0x52,
            0x10d..=0x110 => [0xe8, 0xe9, 0xf4, 0xf5][(id - 0x10d) as usize],
            0x111 => 0x82,
            x => x,
        };
        self.top = None;
        if matches!(id, 31 | 33) {
            // A float lane taken out stays a float, in a vector register.
            let wide = id == 33;
            let lane = lane & if wide { 1 } else { 3 };
            if self.arm() {
                let src = self.fp_src(a, 0);
                let imm = if wide { (lane as u32) << 4 | 8 } else { (lane as u32) << 3 | 4 };
                self.w(0x5e000400 | (imm << 16) | (src << 5) | dst as u32) // mov s<dst>,v<src>.s[lane]
            } else if lane == 0 {
                self.vload(dst, a)
            } else {
                let a = if matches!(a, Arg::Slot(_) | Arg::Fp(_)) {
                    a
                } else {
                    self.vload(0, a);
                    Arg::Fp(0)
                };
                self.xmm_op(0x66, 0x70, dst, a); // pshufd
                self.x(&[if wide { 0xee } else { lane }])
            }
            return true;
        }
        let scalar = matches!(
            id,
            21 | 22
                | 24
                | 25
                | 27
                | 29
                | 31
                | 33
                | 0x53
                | 0x63
                | 0x64
                | 0x83
                | 0x84
                | 0xa3
                | 0xa4
                | 0xc3
                | 0xc4
        );
        if matches!(id,1..=10|84..=93) {
            if self.vector_memory(id, a, b, s, lane, offset, dst) {
                return true;
            }
            if matches!(id, 88..=91) {
                return false;
            }
        } else if matches!(id, 21..=34) {
            let size = match id {
                21..=23 => 0,
                24..=26 => 1,
                27 | 28 | 31 | 32 => 2,
                _ => 3,
            };
            self.vload(0, a);
            if scalar {
                self.extract(size, lane, id == 21 || id == 24);
                if !self.arm() {
                    self.x(&[0x48, 0x89, 0xc8]); // mov rax,rcx
                }
            } else if id == 32 && (self.arm() || self.cpu.sse41) || id == 34 {
                // A float put in comes from where floats are.
                let wide = id == 34;
                let lane = lane & if wide { 1 } else { 3 };
                let from = self.scalar_src(b, 1);
                if self.arm() {
                    let imm = if wide { (lane as u32) << 4 | 8 } else { (lane as u32) << 3 | 4 };
                    self.w(0x6e000400 | (imm << 16) | (from << 5)) // ins v0.s[lane],v<from>.s[0]
                } else {
                    self.vload(1, Arg::Fp(from as u8));
                    if !wide {
                        self.x(&[0x66, 15, 0x3a, 0x21, 0xc1, lane << 4]) // insertps xmm0,xmm1
                    } else if lane == 0 {
                        self.x(&[0xf2, 15, 0x10, 0xc1]) // movsd xmm0,xmm1
                    } else {
                        self.x(&[15, 0x16, 0xc1]) // movlhps xmm0,xmm1
                    }
                }
            } else {
                self.load(if self.arm() { 0 } else { 1 }, b);
                self.insert(size, lane, s)
            }
        } else if matches!(id, 0x67..=0x6a | 0x74 | 0x75 | 0x7a | 0x94) {
            self.vload(0, a);
            let mode = match id {
                0x67 | 0x74 => 0,
                0x68 | 0x75 => 1,
                0x69 | 0x7a => 2,
                _ => 3,
            };
            self.round(id > 0x6a, mode, true);
        } else if matches!(id, 0xe8 | 0xe9 | 0xf4 | 0xf5) {
            self.vload(0, a);
            self.vload(1, b);
            self.minmax(id >= 0xf4, id & 1 == 1, true)
        } else if self.arm() {
            if self.neon(id, a, b, c, dst) {
                return true;
            }
        } else {
            self.sse(id, a, b, c, s)
        }
        if scalar {
            self.store(s);
            false
        } else {
            self.vload(dst, Arg::Fp(0));
            true
        }
    }

    /// True if the result is already in `dst`, and not in v0/xmm0.
    #[allow(clippy::too_many_arguments)]
    fn vector_memory(
        &mut self,
        id: u32,
        a: Arg,
        b: Arg,
        s: u32,
        lane: u8,
        offset: u64,
        dst: u8,
    ) -> bool {
        let size = match id {
            1..=6 | 93 => 3,
            7..=10 => id - 7,
            92 => 2,
            _ => id & 3,
        };
        let store = matches!(id, 88..=91);
        // The checked address stays in a register until the access, and
        // loading a vector from its slot or register uses no other: one
        // that came any other way would be loaded over the address.
        assert!(!matches!(id, 84..=91) || matches!(b, Arg::Slot(_) | Arg::Fp(_)), "a vector operand is in a slot or a vector register");
        let Some(guard) = self.exact_address(offset, 1 << size, a, true, !store) else {
            return false;
        };
        if matches!(id, 84..=91) {
            self.vload(0, b)
        }
        if store {
            self.extract(size, lane, false)
        }
        self.memory_site(guard);
        if matches!(id, 92 | 93) {
            // Straight into the vector register, which the load clears
            // above what it reads.
            if self.arm() {
                // ldr s<dst>/d<dst>,[x10]
                self.w(if id == 92 { 0xbd400140 } else { 0xfd400140 } | dst as u32);
                return true;
            } else if id == 92 {
                self.x(&[0x66, 15, 0x6e, 0x00]) // movd xmm0,[rax]
            } else {
                self.x(&[0xf3, 15, 0x7e, 0x00]) // movq xmm0,[rax]
            }
            return false;
        }
        if self.arm() {
            if matches!(id, 7..=10) {
                self.w(0x4d40c140 /* ld1r {v0.16b},[x10] */|(size<<10));
                return false;
            }
            let op = if store {
                0x39000149 /* strb w9,[x10] */
            } else {
                0x39400149 /* ldrb w9,[x10] */
            };
            self.w(op | (size << 30));
        } else {
            self.x(match (store, size) {
                (true, 0) => &[0x88, 8],
                (true, 1) => &[0x66, 0x89, 8],
                (true, 2) => &[0x89, 8],
                (true, _) => &[0x48, 0x89, 8],
                (false, 0) => &[15, 0xb6, 8],
                (false, 1) => &[15, 0xb7, 8],
                (false, 2) => &[0x8b, 8],
                _ => &[0x48, 0x8b, 8],
            })
        }
        match id {
            1..=6 => {
                let widen = 0x87 + ((id - 1) / 2) * 32 + ((id - 1) % 2) * 2;
                if self.arm() {
                    self.w(0x9e670120); // fmov d0,x9
                    self.arm_vector_unary(widen, Arg::Fp(0), 0)
                } else {
                    self.x(&[0x66, 0x48, 0x0f, 0x6e, 0xc1]); // movq xmm0,rcx
                    self.sse_widen(widen)
                }
            }
            7..=10 => {
                self.x(&[0x66, 0x48, 0x0f, 0x6e, 0xc1]); // movq xmm0,rcx
                self.sse_splat(size)
            }
            84..=87 => self.insert(size, lane, s),
            92 | 93 => {
                if self.arm() {
                    self.w(0x9e670120); // fmov d0,x9
                } else {
                    self.x(&[0x66, 0x48, 0x0f, 0x6e, 0xc1]); // movq xmm0,rcx
                }
            }
            _ => {}
        }
        false
    }
    // Input/output is x9 or rcx, leaving the host pointer intact.
    fn extract(&mut self, size: u32, lane: u8, signed: bool) {
        // A lane is within its vector whatever the bytes said: it goes
        // into an instruction's bits and a frame's offset.
        let lane = lane & ((16 >> size) - 1) as u8;
        if self.arm() {
            let imm = ((2 * lane as u32 + 1) << size) << 16;
            self.w((if signed {
                0x0e002c09
            } else if size == 3 {
                0x4e003c09
            } else {
                0x0e003c09
            }) | imm)
        } else {
            if self.cpu.sse41 {
                self.x(&[0x66]);
                if size == 3 {
                    self.x(&[0x48])
                }
                self.x(&[
                    15,
                    0x3a,
                    [0x14, 0x15, 0x16, 0x16][size as usize],
                    0xc1,
                    lane,
                ])
            } else {
                if lane != 0 {
                    self.x(&[0x66, 15, 0x73, 0xd8, lane << size])
                }
                if size == 3 {
                    self.x(&[0x66, 0x48, 0x0f, 0x7e, 0xc1]); // movq rcx,xmm0
                } else {
                    self.x(&[0x66, 0x0f, 0x7e, 0xc1]); // movd ecx,xmm0
                }
                if size <= 1 && !signed {
                    self.x(&[15, 0xb6 + size as u8, 0xc9])
                }
            }
            if signed {
                self.x(&[15, 0xbe + size as u8, 0xc9])
            }
        }
    }
    fn insert(&mut self, size: u32, lane: u8, s: u32) {
        let lane = lane & ((16 >> size) - 1) as u8;
        if self.arm() {
            let imm = ((2 * lane as u32 + 1) << size) << 16;
            self.w(0x4e001d20 | imm);
        } else if size == 1 {
            self.x(&[0x66, 15, 0xc4, 0xc1, lane])
        } else if self.cpu.sse41 {
            self.x(&[0x66]);
            if size == 3 {
                self.x(&[0x48])
            }
            self.x(&[15, 0x3a, if size == 0 { 0x20 } else { 0x22 }, 0xc1, lane])
        } else {
            self.vstore(0, s);
            if size == 3 {
                self.x(&[0x48])
            }
            self.x(&[if size == 0 { 0x88 } else { 0x89 }]);
            self.xm(1, 3, s * 16 + ((lane as u32) << size));
            self.vload(0, Arg::Slot(s))
        }
    }
}
