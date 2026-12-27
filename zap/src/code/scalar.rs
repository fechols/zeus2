//! Scalar numeric instructions. x9/rax is the integer result, v0/xmm0 the float result.
//! Other values wait in registers while these run: the head of `code.rs`
//! lists the few a lowering may write.
use super::*;

impl Code {
    pub fn numeric(&mut self, k: u8, a: Arg, b: Arg, s: u32) {
        self.top = None;
        match k {
            0x5b | 0x5c | 0x61 | 0x62 => {
                self.fload(0, a);
                self.fload(1, b);
                let ne = k == 0x5c || k == 0x62;
                if self.arm() {
                    self.w(if k >= 0x61 {
                        0x1e612000 /* fcmp d0,d1 */
                    } else {
                        0x1e212000 /* fcmp s0,s1 */
                    });
                    self.w(if ne {
                        0x1a9f07e9 /* cset w9,ne */
                    } else {
                        0x1a9f17e9 /* cset w9,eq */
                    })
                } else {
                    self.x(&[
                        if k >= 0x61 { 0xf2 } else { 0xf3 },
                        15,
                        0xc2,
                        0xc1,
                        if ne { 4 } else { 0 },
                    ]);
                    self.x(&[0x66, 0x0f, 0x7e, 0xc0, 0x83, 0xe0, 0x01]); // movd eax,xmm0;and eax,1
                }
            }
            0x67..=0x69 | 0x79..=0x7b => {
                self.load(0, a);
                self.count(k >= 0x79, (k - 0x67) % 18);
            }
            0x6d..=0x70 | 0x7f..=0x82 => {
                self.load(0, a);
                self.load(1, b);
                self.divide(
                    k >= 0x7f,
                    k & 1 == 1,
                    matches!(k, 0x6f | 0x70 | 0x81 | 0x82),
                )
            }
            0x8b..=0xa6 => {
                let double = k >= 0x99;
                let op = if double { k - 0x99 } else { k - 0x8b };
                self.fload(0, a);
                if op >= 11 {
                    self.fload(1, b)
                }
                match op {
                    0 | 1 | 13 => {
                        if self.arm() && op != 13 {
                            let w = if op == 0 {
                                0x1e20c000 /* fabs s0,s0 */
                            } else {
                                0x1e214000 /* fneg s0,s0 */
                            };
                            self.w(w | ((double as u32) << 22))
                        } else if self.arm() {
                            self.load(0, Arg::Fp(0));
                            self.load(1, Arg::Fp(1));
                            self.w(if double {
                                0xb340f92a /* bfxil x10,x9,#0,#63 */
                            } else {
                                0x3300792a /* bfxil w10,w9,#0,#31 */
                            });
                            self.w(0xaa0a03e9); // mov x9,x10
                            self.store(s);
                            return;
                        } else {
                            // Where the value is, with a mask made in xmm1
                            // by shifts: 0x72 shifts its 32-bit lanes and
                            // 0x73 its 64-bit ones.
                            let shift = if double { 0x73 } else { 0x72 };
                            let bits = if double { 63 } else { 31 };
                            match op {
                                0 => self.x(&[
                                    0x66, 15, 0x76, 0xc9, // pcmpeqd xmm1,xmm1
                                    0x66, 15, shift, 0xd1, 1, // psrl xmm1,1
                                    15, 0x54, 0xc1, // andps xmm0,xmm1
                                ]),
                                1 => self.x(&[
                                    0x66, 15, 0x76, 0xc9, // pcmpeqd xmm1,xmm1
                                    0x66, 15, shift, 0xf1, bits, // psll xmm1,31 or 63
                                    15, 0x57, 0xc1, // xorps xmm0,xmm1
                                ]),
                                // The sign in which the two differ, alone,
                                // flips the first one's where they do.
                                _ => self.x(&[
                                    15, 0x57, 0xc8, // xorps xmm1,xmm0
                                    0x66, 15, shift, 0xd1, bits, // psrl xmm1,31 or 63
                                    0x66, 15, shift, 0xf1, bits, // psll xmm1,31 or 63
                                    15, 0x57, 0xc1, // xorps xmm0,xmm1
                                ]),
                            }
                        }
                    }
                    2..=5 => self.round(double, op - 2, false),
                    6 => {
                        if self.arm() {
                            self.w(0x1e21c000 /* fsqrt s0,s0 */|((double as u32)<<22))
                        } else {
                            self.x(&[if double { 0xf2 } else { 0xf3 }, 15, 0x51, 0xc0])
                        }
                    }
                    11 | 12 => self.minmax(double, op == 12, false),
                    _ => unreachable!(),
                }
                self.float_result(s);
                return;
            }
            0xa8..=0xab | 0xae..=0xb1 | 0xc5..=0xcc => {
                let sat = k >= 0xc5;
                let t = if sat {
                    k - 0xc5
                } else if k >= 0xae {
                    k - 0xae + 4
                } else {
                    k - 0xa8
                };
                self.fload(0, a);
                self.truncate(t & 2 != 0, t >= 4, t & 1 != 0, sat);
            }
            0xb6 | 0xbb => {
                self.fload(0, a);
                if self.arm() {
                    self.w(if k == 0xbb {
                        0x1e22c000 /* fcvt d0,s0 */
                    } else {
                        0x1e624000 /* fcvt s0,d0 */
                    })
                } else {
                    self.x(&[if k == 0xbb { 0xf3 } else { 0xf2 }, 15, 0x5a, 0xc0]);
                }
                self.float_result(s);
                return;
            }
            0xb2..=0xba => {
                self.load(0, a);
                let double = k >= 0xb7;
                let t = if double { k - 0xb7 } else { k - 0xb2 };
                let wide = t & 2 != 0;
                let unsigned = t & 1 != 0;
                if self.arm() {
                    self.w(0x1e220120 /* scvtf s0,w9 */|((wide as u32)<<31)|((double as u32)<<22)|((unsigned as u32)<<16))
                } else {
                    let p = if double { 0xf2 } else { 0xf3 };
                    if unsigned && !wide {
                        self.x(&[0x89, 0xc0]); // mov eax,eax
                    }
                    self.x(&[0x0f, 0x57, 0xc0]); // xorps xmm0,xmm0
                    if unsigned && wide && self.cpu.avx512dq {
                        if double {
                            self.x(&[0x62, 0xf1, 0xff, 0x08, 0x7b, 0xc0]); // vcvtusi2sd xmm0,xmm0,rax
                        } else {
                            self.x(&[0x62, 0xf1, 0xfe, 0x08, 0x7b, 0xc0]); // vcvtusi2ss xmm0,xmm0,rax
                        }
                    } else if unsigned && wide {
                        // Round to odd before halving a u64 with the high bit set.
                        let small = self.label();
                        let done = self.label();
                        self.x(&[0x48, 0x85, 0xc0]); // test rax,rax
                        self.cond(9, 0, small);
                        self.x(&[
                            0x48, 0x89, 0xc1, 0x48, 0xd1, 0xe8, 0x83, 0xe1, 0x01, 0x48, 0x09, 0xc8,
                        ]); // mov rcx,rax; shr rax,1; and ecx,1; or rax,rcx
                        self.x(&[p, 0x48, 15, 0x2a, 0xc0, p, 15, 0x58, 0xc0]);
                        self.jump(done);
                        self.bind(small);
                        self.x(&[p, 0x48, 15, 0x2a, 0xc0]);
                        self.bind(done)
                    } else {
                        self.x(&[p]);
                        if unsigned || wide {
                            self.x(&[0x48])
                        }
                        self.x(&[15, 0x2a, 0xc0])
                    }
                }
                self.float_result(s);
                return;
            }
            0xbd | 0xbf => self.load(0, a),
            0xc0..=0xc4 => {
                self.load(0, a);
                if self.arm() {
                    self.w([
                        0x13001d29, /* sxtb w9,w9 */
                        0x13003d29, /* sxth w9,w9 */
                        0x93401d29, /* sxtb x9,w9 */
                        0x93403d29, /* sxth x9,w9 */
                        0x93407d29, /* sxtw x9,w9 */
                    ][(k - 0xc0) as usize]);
                } else if k == 0xc4 {
                    self.x(&[0x48, 0x98]); // cdqe
                } else {
                    if k >= 0xc2 {
                        self.x(&[0x48])
                    }
                    self.x(&[15, 0xbe + (k & 1), 0xc0])
                }
            }
            _ => unreachable!(),
        }
        self.store(s)
    }

    fn count(&mut self, wide: bool, op: u8) {
        if self.arm() {
            let w = (wide as u32) << 31;
            if op == 2 {
                if !wide {
                    self.w(0x2a0903e9); // mov w9,w9
                }
                self.w(0x9e670120); // fmov d0,x9
                self.w(0x0e205800); // cnt v0.8b,v0.8b
                self.w(0x0e31b800); // addv b0,v0.8b
                self.w(0x0e013c09); // umov w9,v0.b[0]
            } else {
                if op == 1 {
                    self.w(0x5ac00129 /* rbit w9,w9 */|w)
                }
                self.w(0x5ac01129 /* clz w9,w9 */|w)
            }
        } else if [self.cpu.lzcnt, self.cpu.bmi1, self.cpu.popcnt][op as usize] {
            self.x(&[0xf3]);
            if wide {
                self.x(&[0x48])
            }
            self.x(&[15, [0xbd, 0xbc, 0xb8][op as usize], 0xc0]);
        } else if op < 2 {
            let bits = if wide { 64 } else { 32 };
            self.xi(1, if op == 1 { bits } else { bits * 2 - 1 });
            if wide {
                self.x(&[0x48])
            }
            self.x(&[15, 0xbd - op, 0xc0, 15, 0x44, 0xc1]);
            if op == 0 {
                self.x(&[0x83, 0xf0, bits as u8 - 1])
            }
        } else {
            if !wide {
                self.x(&[0x89, 0xc0]); // mov eax,eax
            }
            self.xi(2, 0x5555555555555555);
            self.x(&[
                0x48, 0x89, 0xc1, 0x48, 0xd1, 0xe9, 0x48, 0x21, 0xd1, 0x48, 0x29, 0xc8,
            ]); // mov rcx,rax;shr rcx,1;and rcx,rdx;sub rax,rcx
            self.xi(2, 0x3333333333333333);
            self.x(&[
                0x48, 0x89, 0xc1, 0x48, 0xc1, 0xe8, 0x02, 0x48, 0x21, 0xd1, 0x48, 0x21, 0xd0, 0x48,
                0x01, 0xc8,
            ]); // mov rcx,rax;shr rax,2;and rcx,rdx;and rax,rdx;add rax,rcx
            self.xi(2, 0x0f0f0f0f0f0f0f0f);
            self.x(&[
                0x48, 0x89, 0xc1, 0x48, 0xc1, 0xe9, 0x04, 0x48, 0x01, 0xc8, 0x48, 0x21, 0xd0,
            ]); // mov rcx,rax;shr rcx,4;add rax,rcx;and rax,rdx
            self.xi(2, 0x0101010101010101);
            self.x(&[0x48, 0x0f, 0xaf, 0xc2, 0x48, 0xc1, 0xe8, 0x38]); // imul rax,rdx;shr rax,56
        }
    }

    fn divide(&mut self, wide: bool, signed: bool, rem: bool) {
        let zero = self.trap_label(DIV_ZERO);
        if self.arm() {
            let w = (wide as u32) << 31;
            self.w(0x7100015f /* cmp w10,#0 */|w);
            self.cond(4, 0, zero);
            if signed && !rem {
                let overflow = self.trap_label(OVERFLOW);
                // Negation only overflows at MIN. Test divisor -1 if it did.
                self.w(0x6b0903ff /* negs wzr,w9 */|w);
                self.w(0x3a416940 /* ccmn w10,#1,#0,vs */|w);
                self.cond(4, 0, overflow)
            }
            let div = if signed {
                0x1aca0d2b /* sdiv w11,w9,w10 */
            } else {
                0x1aca092b /* udiv w11,w9,w10 */
            };
            if rem {
                self.w(div | w);
                self.w(0x1b0aa569 /* msub w9,w11,w10,w9 */|w)
            } else {
                self.w((div - 2) | w)
            }
        } else {
            if wide {
                self.x(&[0x48])
            }
            self.x(&[0x85, 0xc9]); // test ecx,ecx
            self.cond(4, 0, zero);
            let done = self.label();
            if signed {
                let normal = self.label();
                if wide {
                    self.x(&[0x48])
                }
                self.x(&[0x83, 0xf9, 0xff]); // cmp ecx,-1
                self.cond(5, 0, normal);
                if rem {
                    self.x(&[0x31, 0xc0]); // xor eax,eax
                } else {
                    if wide {
                        self.x(&[0x48])
                    }
                    self.x(&[0xf7, 0xd8]); // neg eax
                    let l = self.trap_label(OVERFLOW);
                    self.cond(0, 6, l)
                }
                self.jump(done);
                self.bind(normal);
                if wide {
                    self.x(&[0x48, 0x99, 0x48, 0xf7, 0xf9]); // cqo;idiv rcx
                } else {
                    self.x(&[0x99, 0xf7, 0xf9]); // cdq;idiv ecx
                }
            } else {
                self.x(&[0x31, 0xd2]); // xor edx,edx
                if wide {
                    self.x(&[0x48])
                }
                self.x(&[0xf7, 0xf1]); // div ecx
            }
            if rem {
                self.x(&[0x48, 0x89, 0xd0]); // mov rax,rdx
            }
            self.bind(done);
        }
    }
    // All comparisons are in double precision, including the two open
    // lower bounds (-1 and -2147483649) which matter before truncation.
    fn truncate(&mut self, double: bool, wide: bool, unsigned: bool, sat: bool) {
        let arm = self.arm();
        if !double && !(arm && sat) {
            if arm {
                self.w(0x1e22c000); // fcvt d0,s0
            } else {
                self.x(&[0xf3, 0x0f, 0x5a, 0xc0]); // cvtss2sd xmm0,xmm0
            }
        }
        let lo = if unsigned {
            -1.0
        } else if wide {
            -9223372036854775808.0
        } else {
            -2147483649.0
        };
        let hi = if unsigned {
            if wide {
                18446744073709551616.0
            } else {
                4294967296.0
            }
        } else if wide {
            9223372036854775808.0
        } else {
            2147483648.0
        };
        let trap = if sat {
            self.label()
        } else {
            self.trap_label(BAD_CONVERSION)
        };
        let high = if sat { self.label() } else { trap };
        let done = self.label();
        if !sat || !arm {
            if sat {
                self.x(&[0x66, 0x0f, 0x2e, 0xc0, 0xb8, 0x00, 0x00, 0x00, 0x00]); // ucomisd xmm0,xmm0;mov eax,0
                self.cond(10, 6, done)
            }
            self.vload(1, Arg::Imm(f64::to_bits(lo)));
            if arm {
                self.w(0x1e612000); // fcmp d0,d1
            } else {
                self.x(&[0x66, 0x0f, 0x2e, 0xc1]); // ucomisd xmm0,xmm1
            }
            if wide && !unsigned {
                self.cond(2, 11, trap)
            } else {
                self.cond(6, 13, trap)
            }
            self.vload(1, Arg::Imm(f64::to_bits(hi)));
            if arm {
                self.w(0x1e612000); // fcmp d0,d1
            } else {
                self.x(&[0x66, 0x0f, 0x2e, 0xc1]); // ucomisd xmm0,xmm1
            }
            self.cond(3, 10, high);
        }
        if arm {
            self.w(0x1e380009 /* fcvtzs w9,s0 */|((wide as u32)<<31)|(((double||!sat)as u32)<<22)|((unsigned as u32)<<16));
        } else {
            if unsigned && wide {
                if self.cpu.avx512dq {
                    self.x(&[0x62, 0xf1, 0xff, 0x08, 0x78, 0xc0]); // vcvttsd2usi rax,xmm0
                } else {
                    let small = self.label();
                    self.vload(1, Arg::Imm(9223372036854775808f64.to_bits()));
                    self.x(&[0x66, 0x0f, 0x2e, 0xc1]); // ucomisd xmm0,xmm1
                    self.cond(2, 0, small);
                    self.x(&[
                        0xf2, 0x0f, 0x5c, 0xc1, 0xf2, 0x48, 0x0f, 0x2c, 0xc0, 0x48, 0x0f, 0xba,
                        0xe8, 0x3f,
                    ]); // subsd xmm0,xmm1;cvttsd2si rax,xmm0;bts rax,63
                    self.jump(done);
                    self.bind(small);
                    self.x(&[0xf2, 0x48, 0x0f, 0x2c, 0xc0]); // cvttsd2si rax,xmm0
                }
            } else if unsigned || wide {
                self.x(&[0xf2, 0x48, 0x0f, 0x2c, 0xc0]); // cvttsd2si rax,xmm0
            } else {
                self.x(&[0xf2, 0x0f, 0x2c, 0xc0]); // cvttsd2si eax,xmm0
            }
            if sat {
                self.jump(done);
                self.bind(trap);
                let mask = if wide { u64::MAX } else { u32::MAX as u64 };
                self.xi(0, if unsigned { 0 } else { (mask >> 1) + 1 });
                self.jump(done);
                self.bind(high);
                self.xi(0, mask >> (!unsigned as u32));
            }
        }
        self.bind(done)
    }

    pub(super) fn scratch(&mut self, last: u8, save: bool) {
        for r in 2..=last {
            let i = self.vectors[(r - 2) as usize];
            if i == u32::MAX {
                continue;
            }
            if save {
                self.vstore(r, i)
            } else {
                self.vload(r, Arg::Slot(i))
            }
        }
    }
    // Unordered lanes get a quiet NaN. For equal zeros min takes the OR
    // of the two sign bits and max takes the AND.
    pub(super) fn minmax(&mut self, double: bool, max: bool, packed: bool) {
        if self.arm() {
            let op = if packed {
                0x4ea1f400 /* fmin v0.4s,v0.4s,v1.4s */
            } else {
                0x1e215800 /* fmin s0,s0,s1 */
            };
            self.w(op
                ^ ((double as u32) << 22)
                ^ if max {
                    if packed { 1 << 23 } else { 1 << 12 }
                } else {
                    0
                })
        } else {
            self.scratch(3, true);
            self.x(&[0x0f, 0x28, 0xd0, 0x0f, 0x28, 0xd8]); // movaps xmm2,xmm0;movaps xmm3,xmm0
            if double {
                self.x(&[0x66])
            }
            self.x(&[15, 0xc2, 0xd9, 3]);
            let op = if max { 0x5f } else { 0x5d };
            if double {
                self.x(&[0x66])
            }
            self.x(&[15, op, 0xc1]);
            if double {
                self.x(&[0x66])
            }
            self.x(&[15, op, 0xca]);
            self.x(&[15, if max { 0x54 } else { 0x56 }, 0xc1]);
            self.x(&[0x0f, 0x56, 0xc3]); // orps xmm0,xmm3
            // Clear the low payload bits in unordered lanes. All-ones
            // NaNs are not canonical when both operands were canonical.
            let (shift, bits) = if double { (0x73, 13) } else { (0x72, 10) };
            self.x(&[0x66, 15, shift, 0xd3, bits, 15, 0x57, 0xc3]); // psrl; xorps
            self.scratch(3, false)
        }
    }
    pub(super) fn round(&mut self, double: bool, mode: u8, packed: bool) {
        if self.arm() {
            let v = [
                0x4ea18800, /* frintp v0.4s,v0.4s */
                0x4e219800, /* frintm v0.4s,v0.4s */
                0x4ea19800, /* frintz v0.4s,v0.4s */
                0x4e218800, /* frintn v0.4s,v0.4s */
            ];
            let f = [
                0x1e24c000, /* frintp s0,s0 */
                0x1e254000, /* frintm s0,s0 */
                0x1e25c000, /* frintz s0,s0 */
                0x1e244000, /* frintn s0,s0 */
            ];
            self.w(if packed { v } else { f }[mode as usize] | ((double as u32) << 22));
        } else if self.cpu.sse41 {
            self.x(&[
                0x66,
                15,
                0x3a,
                8 + double as u8 + 2 * (!packed as u8),
                0xc0,
                [2, 1, 3, 0][mode as usize] | 8,
            ])
        } else {
            // SSE2: round the magnitude with the spacing at 2^mantissa,
            // bypass large magnitudes and restore sign bits including -0.
            self.scratch(4, true);
            let fp = |c: &mut Self, op, rr| {
                if double {
                    c.x(&[0x66])
                }
                c.x(&[15, op, rr])
            };
            self.x(&[0x66, 0x0f, 0x76, 0xe4]); // pcmpeqd xmm4,xmm4
            if double {
                self.x(&[0x66, 0x0f, 0x73, 0xf4, 0x3f]); // psllq xmm4,63
            } else {
                self.x(&[0x66, 0x0f, 0x72, 0xf4, 0x1f]); // pslld xmm4,31
            }
            self.x(&[0x0f, 0x28, 0xdc, 0x0f, 0x55, 0xd8, 0x0f, 0x54, 0xe0]); // movaps xmm3,xmm4;andnps xmm3,xmm0;andps xmm4,xmm0
            self.vload(
                1,
                Arg::Imm(if double {
                    4503599627370496f64.to_bits()
                } else {
                    0x4b0000004b000000
                }),
            );
            self.x(&[0x66, 0x0f, 0x6c, 0xc9, 0x0f, 0x28, 0xd3]); // punpcklqdq xmm1,xmm1;movaps xmm2,xmm3
            fp(self, 0x58, 0xd1);
            fp(self, 0x5c, 0xd1);
            fp(self, 0xc2, 0xcb);
            self.x(&[2]); // big <= abs
            self.x(&[
                0x0f, 0x28, 0xc1, 0x0f, 0x54, 0xc3, 0x0f, 0x55, 0xca, 0x0f, 0x56, 0xc1,
            ]); // movaps xmm0,xmm1;andps xmm0,xmm3;andnps xmm1,xmm2;orps xmm0,xmm1
            if mode != 3 {
                if mode != 2 {
                    self.x(&[0x0f, 0x56, 0xdc, 0x0f, 0x56, 0xc4]); // orps xmm3,xmm4;orps xmm0,xmm4
                }
                if mode == 0 {
                    self.x(&[0x0f, 0x28, 0xc8]); // movaps xmm1,xmm0
                } else {
                    self.x(&[0x0f, 0x28, 0xcb]); // movaps xmm1,xmm3
                }
                fp(self, 0xc2, if mode == 0 { 0xcb } else { 0xc8 });
                self.x(&[1]);
                self.vload(
                    2,
                    Arg::Imm(if double {
                        1f64.to_bits()
                    } else {
                        0x3f8000003f800000
                    }),
                );
                self.x(&[0x66, 0x0f, 0x6c, 0xd2, 0x0f, 0x54, 0xca]); // punpcklqdq xmm2,xmm2;andps xmm1,xmm2
                fp(self, if mode == 0 { 0x58 } else { 0x5c }, 0xc1)
            }
            self.x(&[0x0f, 0x56, 0xc4]); // orps xmm0,xmm4
            self.scratch(4, false)
        }
    }
}
