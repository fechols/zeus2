//! AdvSIMD. A sequence may write v0, v1, v6, v7 and the register given
//! for its result, and of the integer registers x9 to x13 and x16 (see
//! the head of `code.rs`). Every other vector register can hold a local
//! or a result waiting for its use.
use super::*;

impl Code {
    // V6 and V7 are volatile temporaries, never assigned to live Wasm values.
    pub(super) fn neon(&mut self, k: u32, a: Arg, b: Arg, c: Arg, dst: u8) -> bool {
        let size = (k.saturating_sub(0x60) / 32) << 22;
        let unary = match k {
            0x4d => 0x6e205800,                             // mvn v0.16b,v0.16b
            0x5e => 0x0e616800,                             // fcvtn v0.2s,v0.2d
            0x5f => 0x0e617800,                             // fcvtl v0.2d,v0.2s
            0x60 | 0x80 | 0xa0 | 0xc0 => 0x4e20b800 | size, // abs v0.16b,v0.16b
            0x61 | 0x81 | 0xa1 | 0xc1 => 0x6e20b800 | size, // neg v0.16b,v0.16b
            0x62 => 0x4e205800,                             // cnt v0.16b,v0.16b
            0x7c => 0x4e202800,                             // saddlp v0.8h,v0.16b
            0x7d => 0x6e202800,                             // uaddlp v0.8h,v0.16b
            0x7e => 0x4e602800,                             // saddlp v0.4s,v0.8h
            0x7f => 0x6e602800,                             // uaddlp v0.4s,v0.8h
            0xe0 => 0x4ea0f800,                             // fabs v0.4s,v0.4s
            0xe1 => 0x6ea0f800,                             // fneg v0.4s,v0.4s
            0xe3 => 0x6ea1f800,                             // fsqrt v0.4s,v0.4s
            0xec => 0x4ee0f800,                             // fabs v0.2d,v0.2d
            0xed => 0x6ee0f800,                             // fneg v0.2d,v0.2d
            0xef => 0x6ee1f800,                             // fsqrt v0.2d,v0.2d
            0xf8 => 0x4ea1b800,                             // fcvtzs v0.4s,v0.4s
            0xf9 => 0x6ea1b800,                             // fcvtzu v0.4s,v0.4s
            0xfa => 0x4e21d800,                             // scvtf v0.4s,v0.4s
            0xfb => 0x6e21d800,                             // ucvtf v0.4s,v0.4s
            _ => 0,
        };
        if unary != 0 {
            let rn = self.fp_src(a, 0);
            self.w(unary | (rn << 5) | dst as u32);
            return true;
        }
        if matches!(k,0x6b..=0x6d|0x8b..=0x8d|0xab..=0xad|0xcb..=0xcd) {
            let rn = self.fp_src(a, 0);
            let bits = 8 << (size >> 22);
            let op = k & 31;
            let ins = if let Arg::Imm(n) = b {
                let n = n as u32 & (bits - 1);
                if n == 0 {
                    self.vload(dst, Arg::Fp(rn as u8));
                    return true;
                }
                if op == 11 {
                    0x4f005400 | ((bits + n) << 16)
                } else {
                    0x4f000400 | ((2 * bits - n) << 16) | (((op == 13) as u32) << 29)
                }
            } else {
                self.load(0, b);
                self.w(0x12000929 /* and w9,w9,#7 */+((size>>22)<<10));
                if op != 11 {
                    self.w(0x4b0903e9); // neg w9,w9
                }
                self.w(0x4e000d21 | ((bits / 8) << 16)); // dup v1,w9
                (if op == 12 {
                    0x4e214400 /* sshl v0.16b,v0.16b,v1.16b */
                } else {
                    0x6e214400 /* ushl v0.16b,v0.16b,v1.16b */
                }) | size
            };
            self.w(ins | (rn << 5) | dst as u32);
            return true;
        }
        let mut flip = false;
        let mut invert = false;
        let op = match k {
            14 => 0x4e010000, // tbl v0.16b,{v0.16b},v1.16b
            0x25..=0x40 | 0xd6..=0xdb => {
                let (sz, i) = if k >= 0xd6 {
                    (3, [0, 1, 2, 4, 6, 8][(k - 0xd6) as usize])
                } else {
                    ((k - 35) / 10, (k - 35) % 10)
                };
                invert = i == 1;
                flip = matches!(i, 2 | 3 | 6 | 7);
                (sz << 22)
                    | match i {
                        0 | 1 => 0x6e218c00, // cmeq v0.16b,v0.16b,v1.16b
                        2 | 4 => 0x4e213400, // cmgt v0.16b,v0.16b,v1.16b
                        3 | 5 => 0x6e213400, // cmhi v0.16b,v0.16b,v1.16b
                        6 | 8 => 0x4e213c00, // cmge v0.16b,v0.16b,v1.16b
                        _ => 0x6e213c00,     /* cmhs v0.16b,v0.16b,v1.16b */
                    }
            }
            0x41..=0x4c => {
                let i = (k - 65) % 6;
                invert = i == 1;
                flip = i == 2 || i == 4;
                (((k >= 0x47) as u32) << 22)
                    | match i {
                        0 | 1 => 0x4e21e400, // fcmeq v0.4s,v0.4s,v1.4s
                        2 | 3 => 0x6ea1e400, // fcmgt v0.4s,v0.4s,v1.4s
                        _ => 0x6e21e400,     /* fcmge v0.4s,v0.4s,v1.4s */
                    }
            }
            0x4f => 0x4e611c00,                      // bic v0.16b,v0.16b,v1.16b
            0x6f | 0x8f => 0x4e210c00 | size,        // sqadd v0.16b,v0.16b,v1.16b
            0x70 | 0x90 => 0x6e210c00 | size,        // uqadd v0.16b,v0.16b,v1.16b
            0x72 | 0x92 => 0x4e212c00 | size,        // sqsub v0.16b,v0.16b,v1.16b
            0x73 | 0x93 => 0x6e212c00 | size,        // uqsub v0.16b,v0.16b,v1.16b
            0x76 | 0x96 | 0xb6 => 0x4e216c00 | size, // smin v0.16b,v0.16b,v1.16b
            0x77 | 0x97 | 0xb7 => 0x6e216c00 | size, // umin v0.16b,v0.16b,v1.16b
            0x78 | 0x98 | 0xb8 => 0x4e216400 | size, // smax v0.16b,v0.16b,v1.16b
            0x79 | 0xb9 => 0x6e216400 | size,        // umax v0.16b,v0.16b,v1.16b
            0x7b | 0x9b => 0x6e211400 | size,        // urhadd v0.16b,v0.16b,v1.16b
            0x82 => 0x6e61b400,                      // sqrdmulh v0.8h,v0.8h,v1.8h
            0x9c..=0x9f | 0xbc..=0xbf | 0xdc..=0xdf => {
                0x0e21c000 /* smull v0.8h,v0.8b,v1.8b */|(size-(1<<22))|((k&1)<<30)|((k&2)<<28)
            }
            _ => 0,
        };
        if op != 0 {
            let mut rn = self.fp_src(a, 0);
            let mut rm = self.fp_src(b, 1);
            if flip {
                std::mem::swap(&mut rn, &mut rm)
            }
            self.w((op & !0x1f0000) | (rn << 5) | (rm << 16) | dst as u32);
            if invert {
                self.w(0x6e205800 | ((dst as u32) << 5) | dst as u32)
            }
            return true;
        }
        self.vload(0, a);
        match k {
            0x53 => {
                self.w(0x6eb0a800); // umaxv s0,v0.4s
                self.w(0x1e260009); // fmov w9,s0
                self.w(0x7100013f); // cmp w9,#0
                self.w(0x1a9f07e9); // cset w9,ne
            }
            0x63 | 0x83 | 0xa3 => {
                self.w([
                    0x6e31a800, /* uminv b0,v0.16b */
                    0x6e71a800, /* uminv h0,v0.8h */
                    0x6eb1a800, /* uminv s0,v0.4s */
                ][(size >> 22) as usize]);
                self.w(0x1e260009); // fmov w9,s0
                self.w(0x7100013f); // cmp w9,#0
                self.w(0x1a9f07e9); // cset w9,ne
            }
            0xc3 => {
                self.w(0x4ee09800); // cmeq v0.2d,v0.2d,#0
                self.w(0x6eb0a800); // umaxv s0,v0.4s
                self.w(0x1e260009); // fmov w9,s0
                self.w(0x7100013f); // cmp w9,#0
                self.w(0x1a9f17e9); // cset w9,eq
            }
            0x64 | 0x84 | 0xa4 | 0xc4 => {
                match k {
                    0x64 => {
                        self.w(0x6f090400); // ushr v0.16b,v0.16b,#7
                        self.w(0x6f191400); // usra v0.8h,v0.8h,#7
                        self.w(0x6f321400); // usra v0.4s,v0.4s,#14
                        self.w(0x6f641400); // usra v0.2d,v0.2d,#28
                        self.w(0x6e034400); // ins v0.b[1],v0.b[8]
                        self.w(0x0e023c09); // umov w9,v0.h[0]
                    }
                    0x84 => {
                        self.w(0x6f110400); // ushr v0.8h,v0.8h,#15
                        self.w(0x6f311400); // usra v0.4s,v0.4s,#15
                        self.w(0x6f621400); // usra v0.2d,v0.2d,#30
                        self.w(0x0e013c09); // umov w9,v0.b[0]
                        self.w(0x0e113c0a); // umov w10,v0.b[8]
                        self.w(0x2a0a1129); // orr w9,w9,w10,lsl #4
                    }
                    0xa4 => {
                        self.w(0x6f210400); // ushr v0.4s,v0.4s,#31
                        self.w(0x6f611400); // usra v0.2d,v0.2d,#31
                        self.w(0x0e013c09); // umov w9,v0.b[0]
                        self.w(0x0e113c0a); // umov w10,v0.b[8]
                        self.w(0x2a0a0929); // orr w9,w9,w10,lsl #2
                    }
                    _ => {
                        self.w(0x6f410400); // ushr v0.2d,v0.2d,#63
                        self.w(0x0e013c09); // umov w9,v0.b[0]
                        self.w(0x0e113c0a); // umov w10,v0.b[8]
                        self.w(0x2a0a0529); // orr w9,w9,w10,lsl #1
                    }
                }
            }
            0xfc => {
                self.w(0x4ee1b800); // fcvtzs v0.2d,v0.2d
                self.w(0x0ea14800); // sqxtn v0.2s,v0.2d
            }
            0xfd => {
                self.w(0x6ee1b800); // fcvtzu v0.2d,v0.2d
                self.w(0x2ea14800); // uqxtn v0.2s,v0.2d
            }
            0xfe => {
                self.w(0x0f20a400); // sxtl v0.2d,v0.2s
                self.w(0x4e61d800); // scvtf v0.2d,v0.2d
            }
            0xff => {
                self.w(0x2f20a400); // uxtl v0.2d,v0.2s
                self.w(0x6e61d800); // ucvtf v0.2d,v0.2d
            }
            _ => {
                self.vload(1, b);
                match k {
                    0x52 => {
                        self.vload(6, c);
                        self.w(0x6ee61c20); // bif v0.16b,v1.16b,v6.16b
                    }
                    0x65 => {
                        self.w(0x0e214800); // sqxtn v0.8b,v0.8h
                        self.w(0x4e214820); // sqxtn2 v0.16b,v1.8h
                    }
                    0x66 => {
                        self.w(0x2e212800); // sqxtun v0.8b,v0.8h
                        self.w(0x6e212820); // sqxtun2 v0.16b,v1.8h
                    }
                    0x85 => {
                        self.w(0x0e614800); // sqxtn v0.4h,v0.4s
                        self.w(0x4e614820); // sqxtn2 v0.8h,v1.4s
                    }
                    0x86 => {
                        self.w(0x2e612800); // sqxtun v0.4h,v0.4s
                        self.w(0x6e612820); // sqxtun2 v0.8h,v1.4s
                    }
                    0xba => {
                        self.w(0x0e61c006); // smull v6.4s,v0.4h,v1.4h
                        self.w(0x4e61c000); // smull2 v0.4s,v0.8h,v1.8h
                        self.w(0x4ea0bcc0); // addp v0.4s,v6.4s,v0.4s
                    }
                    0xd5 => {
                        self.w(0x4ea00826); // rev64 v6.4s,v1.4s
                        self.w(0x4ea09cc6); // mul v6.4s,v6.4s,v0.4s
                        self.w(0x4e801800); // uzp1 v0.4s,v0.4s,v0.4s
                        self.w(0x4e811821); // uzp1 v1.4s,v1.4s,v1.4s
                        self.w(0x4ea6bcc6); // addp v6.4s,v6.4s,v6.4s
                        self.w(0x2ea138c6); // shll v6.2d,v6.2s,#32
                        self.w(0x2ea18006); // umlal v6.2d,v0.2s,v1.2s
                        self.w(0x4ea61cc0); // mov v0.16b,v6.16b
                    }
                    0xea | 0xeb | 0xf6 | 0xf7 => {
                        let ins = if k & 1 == 0 {
                            0x6ea1e406 /* fcmgt v6.4s,v0.4s,v1.4s */
                        } else {
                            0x6ea0e426 /* fcmgt v6.4s,v1.4s,v0.4s */
                        };
                        self.w(ins | (((k >= 0xf6) as u32) << 22));
                        self.w(0x6ea61c20); // bit v0.16b,v1.16b,v6.16b
                    }
                    0x105..=0x108 => {
                        self.vload(6, c);
                        let sz = ((k >= 0x107) as u32) << 22;
                        self.w(0x6e21dc00 /* fmul v0.4s,v0.4s,v1.4s */|sz);
                        self.w(if k & 1 == 1 {
                            0x4e26d400 /* fadd v0.4s,v0.4s,v6.4s */
                        } else {
                            0x4ea0d4c0 /* fsub v0.4s,v6.4s,v0.4s */
                        } | sz);
                    }
                    0x113 if self.cpu.dotprod => {
                        self.vload(6, c);
                        self.w(0x4e819406); // sdot v6.4s,v0.16b,v1.16b
                        self.w(0x4ea61cc0); // mov v0.16b,v6.16b
                    }
                    0x112 | 0x113 => {
                        self.w(0x0e21c006); // smull v6.8h,v0.8b,v1.8b
                        self.w(0x4e21c000); // smull2 v0.8h,v0.16b,v1.16b
                        if k == 0x112 {
                            self.w(0x4e60bcc0); // addp v0.8h,v6.8h,v0.8h
                        } else {
                            self.vload(7, c);
                            self.w(0x4e6028c6); // saddlp v6.4s,v6.8h
                            self.w(0x4e602800); // saddlp v0.4s,v0.8h
                            self.w(0x4ea0bcc0); // addp v0.4s,v6.4s,v0.4s
                            self.w(0x4ea78400); // add v0.4s,v0.4s,v7.4s
                        }
                    }
                    _ => unreachable!("SIMD {k:x}"),
                }
            }
        }
        false
    }
}
