//! SSE2 baseline. Feature checks are compile-time choices in the emitter.
//! XMM2..5 can hold cached locals and results waiting for their use. Put
//! `scratch` around the ones a sequence needs, after its operands are in
//! XMM0 and XMM1. XMM6..15 hold locals on Windows and are the caller's on
//! Linux: no sequence writes them but as the register given for a result.
//! Of the integer registers a sequence may write rax, rcx, rdx and r8
//! (see the head of `code.rs`).
use super::*;

impl Code {
    pub(super) fn sse_splat(&mut self, size: u32) {
        if self.cpu.avx2 {
            self.x(&[
                0xc4,
                0xe2,
                0x79,
                [0x78, 0x79, 0x58, 0x59][size as usize],
                0xc0,
            ]);
        } else {
            if size == 0 {
                self.x(&[0x66, 0x0f, 0x60, 0xc0]); // punpcklbw xmm0,xmm0
            }
            if size <= 1 {
                self.x(&[0xf2, 0x0f, 0x70, 0xc0, 0x00]); // pshuflw xmm0,xmm0,0
            }
            if size == 3 {
                self.x(&[0x66, 0x0f, 0x6c, 0xc0]); // punpcklqdq xmm0,xmm0
            } else {
                self.x(&[0x66, 0x0f, 0x70, 0xc0, 0x00]); // pshufd xmm0,xmm0,0
            }
        }
    }
    pub(super) fn sse_widen(&mut self, k: u32) {
        let width = (k - 0x87) / 32;
        let upper = k & 1 == 0;
        let unsigned = k & 31 >= 9;
        if self.cpu.sse41 {
            if upper {
                self.x(&[0x66, 0x0f, 0x73, 0xd8, 0x08]); // psrldq xmm0,8
            }
            let op = [0x20, 0x23, 0x25][width as usize] + 16 * unsigned as u8;
            self.x(&[0x66, 15, 0x38, op, 0xc0])
        } else {
            self.x(&[0x66, 0x0f, 0xef, 0xc9]); // pxor xmm1,xmm1
            if !unsigned {
                self.x(&[0x66, 15, 0x64 + width as u8, 0xc8])
            }
            self.x(&[
                0x66,
                15,
                (if upper { 0x68 } else { 0x60 }) + width as u8,
                0xc1,
            ])
        }
    }

    pub(super) fn sse(&mut self, k: u32, a: Arg, b: Arg, c: Arg, s: u32) {
        self.vload(0, a);
        match k {
            15..=20 => self.sse_splat([0, 1, 2, 3, 2, 3][(k - 15) as usize]),
            0x4d => {
                self.x(&[0x66, 0x0f, 0x76, 0xc9, 0x66, 0x0f, 0xef, 0xc1]); // pcmpeqd xmm1,xmm1;pxor xmm0,xmm1
            }
            0x53 if self.cpu.sse41 => {
                self.x(&[0x31, 0xc0, 0x66, 0x0f, 0x38, 0x17, 0xc0, 0x0f, 0x95, 0xc0]); // xor eax,eax;ptest xmm0,xmm0;setne al
            }
            0x53 | 0x63 | 0x83 | 0xa3 | 0xc3 => {
                self.x(&[0x66, 0x0f, 0xef, 0xc9]); // pxor xmm1,xmm1
                if k == 0xc3 {
                    if self.cpu.sse41 {
                        self.x(&[0x66, 0x0f, 0x38, 0x29, 0xc1]); // pcmpeqq xmm0,xmm1
                    } else {
                        self.x(&[
                            0x66, 0x0f, 0x76, 0xc1, 0x66, 0x0f, 0x70, 0xc8, 0xb1, 0x66, 0x0f, 0xdb,
                            0xc1,
                        ]); // pcmpeqd xmm0,xmm1;pshufd xmm1,xmm0,0xb1;pand xmm0,xmm1
                    }
                } else {
                    self.x(&[
                        0x66,
                        15,
                        if k == 0x53 {
                            0x74
                        } else {
                            0x74 + ((k - 0x63) / 32) as u8
                        },
                        0xc1,
                    ]);
                }
                self.x(&[0x66, 0x0f, 0xd7, 0xc0]); // pmovmskb eax,xmm0
                if k == 0x53 {
                    self.x(&[
                        0x3d, 0xff, 0xff, 0x00, 0x00, 0x0f, 0x95, 0xc0, 0x0f, 0xb6, 0xc0,
                    ]); // cmp eax,65535;setne al;movzx eax,al
                } else {
                    self.x(&[0x85, 0xc0, 0x0f, 0x94, 0xc0, 0x0f, 0xb6, 0xc0]); // test eax,eax;sete al;movzx eax,al
                }
            }
            0x64 => {
                self.x(&[0x66, 0x0f, 0xd7, 0xc0]); // pmovmskb eax,xmm0
            }
            0x84 => {
                self.x(&[
                    0x66, 0x0f, 0x63, 0xc0, 0x66, 0x0f, 0xd7, 0xc0, 0x0f, 0xb6, 0xc0,
                ]); // packsswb xmm0,xmm0;pmovmskb eax,xmm0;movzx eax,al
            }
            0xa4 => {
                self.x(&[0x0f, 0x50, 0xc0]); // movmskps eax,xmm0
            }
            0xc4 => {
                self.x(&[0x66, 0x0f, 0x50, 0xc0]); // movmskpd eax,xmm0
            }
            0x5e => {
                self.x(&[0x66, 0x0f, 0x5a, 0xc0]); // cvtpd2ps xmm0,xmm0
            }
            0x5f => {
                self.x(&[0x0f, 0x5a, 0xc0]); // cvtps2pd xmm0,xmm0
            }
            0x60 | 0x80 | 0xa0 if self.cpu.ssse3 => {
                self.x(&[0x66, 15, 0x38, 0x1c + ((k - 0x60) >> 5) as u8, 0xc0])
            }
            0xc0 if self.cpu.avx512vl => {
                self.x(&[0x62, 0xf2, 0xfd, 0x08, 0x1f, 0xc0]); // vpabsq xmm0,xmm0
            }
            0x60 | 0x80 | 0xa0 | 0xc0 => {
                let i = ((k - 0x60) / 32) as u8;
                if i == 3 {
                    self.x(&[0x66, 0x0f, 0x70, 0xc8, 0xf5, 0x66, 0x0f, 0x72, 0xe1, 0x1f]); // pshufd xmm1,xmm0,0xf5;psrad xmm1,31
                } else {
                    self.x(&[0x66, 0x0f, 0xef, 0xc9]); // pxor xmm1,xmm1
                    self.x(&[0x66, 15, 0x64 + i, 0xc8]);
                }
                self.x(&[0x66, 0x0f, 0xef, 0xc1]); // pxor xmm0,xmm1
                self.x(&[0x66, 15, 0xf8 + i, 0xc1]);
            }
            0x61 | 0x81 | 0xa1 | 0xc1 => {
                self.x(&[0x66, 0x0f, 0xef, 0xc9]); // pxor xmm1,xmm1
                self.x(&[0x66, 15, 0xf8 + ((k - 0x61) / 32) as u8, 0xc8]);
                self.x(&[0x0f, 0x28, 0xc1]); // movaps xmm0,xmm1
            }
            0x62 if self.cpu.bitalg => {
                self.x(&[0x62, 0xf2, 0x7d, 0x08, 0x54, 0xc0]); // vpopcntb xmm0,xmm0
            }
            0x62 => {
                self.scratch(3, true);
                if self.cpu.ssse3 {
                    self.vload(1, Arg::Imm(0x0f0f0f0f0f0f0f0f));
                    self.x(&[
                        0x66, 0x0f, 0x6c, 0xc9, 0x0f, 0x28, 0xd0, 0x66, 0x0f, 0x71, 0xd2, 0x04,
                        0x66, 0x0f, 0xdb, 0xc1, 0x66, 0x0f, 0xdb, 0xd1,
                    ]); // punpcklqdq xmm1,xmm1;movaps xmm2,xmm0;psrlw xmm2,4;pand xmm0,xmm1;pand xmm2,xmm1
                    self.x(&[0xf3, 15, 0x6f, 0x0d, 2, 0, 0, 0, 0xeb, 16]);
                    self.x(&[0, 1, 1, 2, 1, 2, 2, 3, 1, 2, 2, 3, 2, 3, 3, 4]);

                    self.x(&[
                        0x0f, 0x28, 0xd9, 0x66, 0x0f, 0x38, 0x00, 0xc8, 0x66, 0x0f, 0x38, 0x00,
                        0xda, 0x66, 0x0f, 0xfc, 0xcb, 0x0f, 0x28, 0xc1,
                    ]); // movaps xmm3,xmm1;pshufb xmm1,xmm0;pshufb xmm3,xmm2;paddb xmm1,xmm3;movaps xmm0,xmm1
                } else {
                    for (i, mask) in [0x55, 0x33, 0x0f].into_iter().enumerate() {
                        self.vload(1, Arg::Imm(mask * 0x0101010101010101));
                        self.x(&[0x66, 0x0f, 0x6c, 0xc9, 0x0f, 0x28, 0xd0]); // punpcklqdq xmm1,xmm1;movaps xmm2,xmm0
                        self.x(&[0x66, 15, 0x71, 0xd2, 1 << i]);
                        self.x(&[0x66, 0x0f, 0xdb, 0xd1]); // pand xmm2,xmm1
                        if i == 0 {
                            self.x(&[0x66, 0x0f, 0xf8, 0xc2]); // psubb xmm0,xmm2
                        } else {
                            self.x(&[0x66, 0x0f, 0xdb, 0xc1, 0x66, 0x0f, 0xfc, 0xc2]); // pand xmm0,xmm1;paddb xmm0,xmm2
                        }
                    }
                }
                self.scratch(3, false)
            }
            0x7c => {
                self.x(&[0x66, 0x0f, 0xef, 0xc9, 0x66, 0x0f, 0x64, 0xc8]); // pxor xmm1,xmm1;pcmpgtb xmm1,xmm0
                self.scratch(2, true);
                self.x(&[
                    0x0f, 0x28, 0xd0, 0x66, 0x0f, 0x60, 0xc1, 0x66, 0x0f, 0x68, 0xd1,
                ]); // movaps xmm2,xmm0;punpcklbw xmm0,xmm1;punpckhbw xmm2,xmm1
                if self.cpu.ssse3 {
                    self.x(&[0x66, 0x0f, 0x38, 0x01, 0xc2]); // phaddw xmm0,xmm2
                } else {
                    self.x(&[
                        0x66, 0x0f, 0x75, 0xc9, 0x66, 0x0f, 0x71, 0xd1, 0x0f, 0x66, 0x0f, 0xf5,
                        0xc1, 0x66, 0x0f, 0xf5, 0xd1, 0x66, 0x0f, 0x6b, 0xc2,
                    ]); // pcmpeqw xmm1,xmm1;psrlw xmm1,15;pmaddwd xmm0,xmm1;pmaddwd xmm2,xmm1;packssdw xmm0,xmm2
                }
                self.scratch(2, false)
            }
            0x7d => {
                self.x(&[
                    0x0f, 0x28, 0xc8, 0x66, 0x0f, 0x71, 0xd0, 0x08, 0x66, 0x0f, 0x71, 0xf1, 0x08,
                    0x66, 0x0f, 0x71, 0xd1, 0x08, 0x66, 0x0f, 0xfd, 0xc1,
                ]); // movaps xmm1,xmm0;psrlw xmm0,8;psllw xmm1,8;psrlw xmm1,8;paddw xmm0,xmm1
            }
            0x7e => {
                self.x(&[
                    0x66, 0x0f, 0x75, 0xc9, 0x66, 0x0f, 0x71, 0xd1, 0x0f, 0x66, 0x0f, 0xf5, 0xc1,
                ]); // pcmpeqw xmm1,xmm1;psrlw xmm1,15;pmaddwd xmm0,xmm1
            }
            0x7f => {
                self.x(&[
                    0x0f, 0x28, 0xc8, 0x66, 0x0f, 0x72, 0xd0, 0x10, 0x66, 0x0f, 0x72, 0xf1, 0x10,
                    0x66, 0x0f, 0x72, 0xd1, 0x10, 0x66, 0x0f, 0xfe, 0xc1,
                ]); // movaps xmm1,xmm0;psrld xmm0,16;pslld xmm1,16;psrld xmm1,16;paddd xmm0,xmm1
            }
            0x87..=0x8a | 0xa7..=0xaa | 0xc7..=0xca => self.sse_widen(k),
            0x6b..=0x6d | 0x8b..=0x8d | 0xab..=0xad | 0xcb..=0xcd => self.sse_shift(k, b),
            0xe0 | 0xe1 | 0xec | 0xed => {
                self.x(&[0x66, 0x0f, 0x76, 0xc9]); // pcmpeqd xmm1,xmm1
                if k >= 0xec {
                    self.x(&[0x66, 0x0f, 0x73, 0xf1, 0x3f]); // psllq xmm1,63
                } else {
                    self.x(&[0x66, 0x0f, 0x72, 0xf1, 0x1f]); // pslld xmm1,31
                }
                if k & 1 == 1 {
                    self.x(&[0x66, 0x0f, 0xef, 0xc1]); // pxor xmm0,xmm1
                } else {
                    self.x(&[0x66, 0x0f, 0xdf, 0xc8, 0x0f, 0x28, 0xc1]); // pandn xmm1,xmm0;movaps xmm0,xmm1
                }
            }
            0xe3 => {
                self.x(&[0x0f, 0x51, 0xc0]); // sqrtps xmm0,xmm0
            }
            0xef => {
                self.x(&[0x66, 0x0f, 0x51, 0xc0]); // sqrtpd xmm0,xmm0
            }
            0xf8..=0xff => self.sse_convert(k),
            _ => {
                self.vload(1, b);
                self.sse_binary(k, c, s)
            }
        }
    }

    fn sse_shift(&mut self, k: u32, b: Arg) {
        let size = ((k - 0x6b) / 32) as u8;
        let op = k & 31;
        let mask = (8 << size) - 1;
        if size > 0 && !(size == 3 && op == 12 && !self.cpu.avx512vl) {
            if let Arg::Imm(n) = b {
                let n = n as u8 & mask;
                if n == 0 {
                    return;
                }
                if size == 3 && op == 12 {
                    self.x(&[0x62, 0xf1, 0xfd, 0x08, 0x72, 0xe0, n]);
                } else {
                    self.x(&[
                        0x66,
                        15,
                        0x70 + size,
                        match op {
                            11 => 0xf0,
                            12 => 0xe0,
                            _ => 0xd0,
                        },
                        n,
                    ])
                }
            } else {
                self.load(1, b);
                self.x(&[0x83, 0xe1, mask]);
                self.x(&[0x66, 0x0f, 0x6e, 0xc9]); // movd xmm1,ecx
                if size == 3 && op == 12 {
                    self.x(&[0x62, 0xf1, 0xfd, 0x08, 0xe2, 0xc1]); // vpsraq xmm0,xmm0,xmm1
                } else {
                    self.x(&[
                        0x66,
                        15,
                        match op {
                            11 => 0xf0,
                            12 => 0xe0,
                            _ => 0xd0,
                        } + size,
                        0xc1,
                    ]);
                }
            }
            return;
        }
        self.load(1, b);
        if size == 3 {
            self.x(&[
                0x66, 0x48, 0x0f, 0x7e, 0xc0, 0x66, 0x0f, 0x73, 0xd8, 0x08, 0x66, 0x48, 0x0f, 0x7e,
                0xc2, 0x48, 0xd3, 0xf8, 0x48, 0xd3, 0xfa, 0x66, 0x48, 0x0f, 0x6e, 0xc0, 0x66, 0x48,
                0x0f, 0x6e, 0xca, 0x66, 0x0f, 0x6c, 0xc1,
            ]); // movq rax,xmm0;psrldq xmm0,8;movq rdx,xmm0;sar rax,cl;sar rdx,cl;movq xmm0,rax;movq xmm1,rdx;punpcklqdq xmm0,xmm1
        } else {
            self.scratch(2, true);
            self.x(&[
                0x83, 0xe1, 0x07, 0x66, 0x0f, 0x6e, 0xd1, 0x0f, 0x28, 0xc8, 0x66, 0x0f, 0x60, 0xc0,
                0x66, 0x0f, 0x68, 0xc9,
            ]); // and ecx,7;movd xmm2,ecx;movaps xmm1,xmm0;punpcklbw xmm0,xmm0;punpckhbw xmm1,xmm1
            match op {
                11 => {
                    self.x(&[
                        0x66, 0x0f, 0x71, 0xf0, 0x08, 0x66, 0x0f, 0x71, 0xf1, 0x08, 0x66, 0x0f,
                        0xf1, 0xc2, 0x66, 0x0f, 0xf1, 0xca, 0x66, 0x0f, 0x71, 0xd0, 0x08, 0x66,
                        0x0f, 0x71, 0xd1, 0x08, 0x66, 0x0f, 0x67, 0xc1,
                    ]); // psllw xmm0,8;psllw xmm1,8;psllw xmm0,xmm2;psllw xmm1,xmm2;psrlw xmm0,8;psrlw xmm1,8;packuswb xmm0,xmm1
                }
                12 => {
                    self.x(&[
                        0x66, 0x0f, 0x71, 0xe0, 0x08, 0x66, 0x0f, 0x71, 0xe1, 0x08, 0x66, 0x0f,
                        0xe1, 0xc2, 0x66, 0x0f, 0xe1, 0xca, 0x66, 0x0f, 0x63, 0xc1,
                    ]); // psraw xmm0,8;psraw xmm1,8;psraw xmm0,xmm2;psraw xmm1,xmm2;packsswb xmm0,xmm1
                }
                _ => {
                    self.x(&[
                        0x66, 0x0f, 0x71, 0xd0, 0x08, 0x66, 0x0f, 0x71, 0xd1, 0x08, 0x66, 0x0f,
                        0xd1, 0xc2, 0x66, 0x0f, 0xd1, 0xca, 0x66, 0x0f, 0x67, 0xc1,
                    ]); // psrlw xmm0,8;psrlw xmm1,8;psrlw xmm0,xmm2;psrlw xmm1,xmm2;packuswb xmm0,xmm1
                }
            }
            self.scratch(2, false)
        }
    }

    fn sse_convert(&mut self, k: u32) {
        match k {
            0xfa => {
                self.x(&[0x0f, 0x5b, 0xc0]); // cvtdq2ps xmm0,xmm0
            }
            0xfe => {
                self.x(&[0xf3, 0x0f, 0xe6, 0xc0]); // cvtdq2pd xmm0,xmm0
            }
            0xfb if self.cpu.avx512vl => {
                self.x(&[0x62, 0xf1, 0x7f, 0x08, 0x7a, 0xc0]); // vcvtudq2ps xmm0,xmm0
            }
            0xff if self.cpu.avx512vl => {
                self.x(&[0x62, 0xf1, 0x7e, 0x08, 0x7a, 0xc0]); // vcvtudq2pd xmm0,xmm0
            }
            0xfb | 0xff => {
                self.x(&[
                    0x0f, 0x28, 0xc8, 0x66, 0x0f, 0x72, 0xd1, 0x10, 0x66, 0x0f, 0x72, 0xf0, 0x10,
                    0x66, 0x0f, 0x72, 0xd0, 0x10,
                ]); // movaps xmm1,xmm0;psrld xmm1,16;pslld xmm0,16;psrld xmm0,16
                self.scratch(2, true);
                if k == 0xfb {
                    self.vload(2, Arg::Imm(65536f32.to_bits() as u64));
                    self.x(&[
                        0x66, 0x0f, 0x70, 0xd2, 0x00, 0x0f, 0x5b, 0xc0, 0x0f, 0x5b, 0xc9, 0x0f,
                        0x59, 0xca, 0x0f, 0x58, 0xc1,
                    ]); // pshufd xmm2,xmm2,0;cvtdq2ps xmm0,xmm0;cvtdq2ps xmm1,xmm1;mulps xmm1,xmm2;addps xmm0,xmm1
                } else {
                    self.vload(2, Arg::Imm(65536f64.to_bits()));
                    self.x(&[
                        0x66, 0x0f, 0x6c, 0xd2, 0xf3, 0x0f, 0xe6, 0xc0, 0xf3, 0x0f, 0xe6, 0xc9,
                        0x66, 0x0f, 0x59, 0xca, 0x66, 0x0f, 0x58, 0xc1,
                    ]); // punpcklqdq xmm2,xmm2;cvtdq2pd xmm0,xmm0;cvtdq2pd xmm1,xmm1;mulpd xmm1,xmm2;addpd xmm0,xmm1
                }
                self.scratch(2, false)
            }
            0xf8 => {
                self.x(&[0x0f, 0x28, 0xc8, 0x0f, 0xc2, 0xc8, 0x07, 0x0f, 0x54, 0xc1]); // movaps xmm1,xmm0;cmpordps xmm1,xmm0;andps xmm0,xmm1
                self.vload(1, Arg::Imm(2147483648f32.to_bits() as u64));
                self.x(&[
                    0x66, 0x0f, 0x70, 0xc9, 0x00, 0x0f, 0xc2, 0xc8, 0x02, 0xf3, 0x0f, 0x5b, 0xc0,
                    0x66, 0x0f, 0xef, 0xc1,
                ]); // pshufd xmm1,xmm1,0;cmpleps xmm1,xmm0;cvttps2dq xmm0,xmm0;pxor xmm0,xmm1
            }
            0xf9 => {
                self.scratch(3, true);
                self.x(&[0x0f, 0x57, 0xc9, 0x0f, 0x5f, 0xc1]); // xorps xmm1,xmm1;maxps xmm0,xmm1
                self.vload(1, Arg::Imm(2147483648f32.to_bits() as u64));
                self.x(&[
                    0x66, 0x0f, 0x70, 0xc9, 0x00, 0x0f, 0x28, 0xd1, 0x0f, 0xc2, 0xd0, 0x02, 0x0f,
                    0x28, 0xd9, 0x0f, 0x58, 0xdb, 0x0f, 0xc2, 0xd8, 0x02, 0x0f, 0x54, 0xca, 0x0f,
                    0x5c, 0xc1, 0xf3, 0x0f, 0x5b, 0xc0, 0x66, 0x0f, 0x72, 0xf2, 0x1f, 0x66, 0x0f,
                    0xeb, 0xc2, 0x66, 0x0f, 0xeb, 0xc3,
                ]); // pshufd xmm1,xmm1,0;movaps xmm2,xmm1;cmpleps xmm2,xmm0;movaps xmm3,xmm1;addps xmm3,xmm3;cmpleps xmm3,xmm0;andps xmm1,xmm2;subps xmm0,xmm1;cvttps2dq xmm0,xmm0;pslld xmm2,31;por xmm0,xmm2;por xmm0,xmm3
                self.scratch(3, false)
            }
            0xfc => {
                self.x(&[
                    0x0f, 0x28, 0xc8, 0x66, 0x0f, 0xc2, 0xc8, 0x07, 0x66, 0x0f, 0x54, 0xc1,
                ]); // movaps xmm1,xmm0;cmpordpd xmm1,xmm0;andpd xmm0,xmm1
                self.vload(1, Arg::Imm(2147483647f64.to_bits()));
                self.x(&[
                    0x66, 0x0f, 0x6c, 0xc9, 0x66, 0x0f, 0x5d, 0xc1, 0x66, 0x0f, 0xe6, 0xc0,
                ]); // punpcklqdq xmm1,xmm1;minpd xmm0,xmm1;cvttpd2dq xmm0,xmm0
            }
            0xfd => {
                self.x(&[0x66, 0x0f, 0x57, 0xc9, 0x66, 0x0f, 0x5f, 0xc1]); // xorpd xmm1,xmm1;maxpd xmm0,xmm1
                self.vload(1, Arg::Imm(4294967295f64.to_bits()));
                self.x(&[0x66, 0x0f, 0x6c, 0xc9, 0x66, 0x0f, 0x5d, 0xc1]); // punpcklqdq xmm1,xmm1;minpd xmm0,xmm1
                if self.cpu.avx512vl {
                    self.x(&[0x62, 0xf1, 0xfc, 0x08, 0x78, 0xc0]); // vcvttpd2udq xmm0,xmm0
                } else {
                    self.x(&[
                        0xf2, 0x48, 0x0f, 0x2c, 0xc0, 0x66, 0x0f, 0x6d, 0xc0, 0xf2, 0x48, 0x0f,
                        0x2c, 0xc8, 0x48, 0xc1, 0xe1, 0x20, 0x48, 0x09, 0xc8, 0x66, 0x48, 0x0f,
                        0x6e, 0xc0,
                    ]); // cvttsd2si rax,xmm0;punpckhqdq xmm0,xmm0;cvttsd2si rcx,xmm0;shl rcx,32;or rax,rcx;movq xmm0,rax
                }
            }
            _ => unreachable!(),
        }
    }

    fn sse_binary(&mut self, k: u32, c: Arg, s: u32) {
        match k {
            14 if self.cpu.ssse3 => {
                self.scratch(2, true);
                self.vload(2, Arg::Imm(0x7070707070707070));
                self.x(&[
                    0x66, 0x0f, 0x6c, 0xd2, 0x66, 0x0f, 0xdc, 0xca, 0x66, 0x0f, 0x38, 0x00, 0xc1,
                ]); // punpcklqdq xmm2,xmm2;paddusb xmm1,xmm2;pshufb xmm0,xmm1
                self.scratch(2, false)
            }
            14 => {
                // Zero-extended 32-byte table, masked indices even for high bytes.
                self.vstore(0, s + 1);
                self.x(&[0x66, 0x0f, 0xef, 0xc0]); // pxor xmm0,xmm0
                self.vstore(0, s + 2);
                self.vstore(1, s);
                self.x(&[0x48, 0x8d]);
                self.xm(2, 3, s * 16);
                self.x(&[0x31, 0xc9]); // xor ecx,ecx
                let l = self.label();
                self.bind(l);
                self.x(&[
                    0x0f, 0xb6, 0x04, 0x0a, 0x83, 0xf8, 0x10, 0x45, 0x19, 0xc0, 0x41, 0xf7, 0xd0,
                    0x44, 0x09, 0xc0, 0x83, 0xe0, 0x1f, 0x8a, 0x44, 0x02, 0x10, 0x88, 0x04, 0x0a,
                    0xff, 0xc1, 0x83, 0xf9, 0x10,
                ]); // movzx eax,byte ptr [rdx+rcx];cmp eax,16;sbb r8d,r8d;not r8d;or eax,r8d;and eax,31;mov al,[rdx+rax+16];mov [rdx+rcx],al;inc ecx;cmp ecx,16
                self.cond(5, 1, l);
                self.vload(0, Arg::Slot(s))
            }
            0x25..=0x40 | 0xd6..=0xdb => self.sse_cmp(k),
            0x41..=0x4c => {
                let i = (k - 0x41) % 6;
                let flip = i == 3 || i == 5;
                if k >= 0x47 {
                    self.x(&[0x66])
                }
                self.x(&[
                    15,
                    0xc2,
                    if flip { 0xc8 } else { 0xc1 },
                    [0, 4, 1, 1, 2, 2][i as usize],
                ]);
                if flip {
                    self.x(&[0x0f, 0x28, 0xc1]); // movaps xmm0,xmm1
                }
            }
            0x4f => {
                self.x(&[0x66, 0x0f, 0xdf, 0xc8, 0x0f, 0x28, 0xc1]); // pandn xmm1,xmm0;movaps xmm0,xmm1
            }
            0x52 if self.cpu.avx512vl => {
                // Ternary truth table (a & c) | (b & !c). Use an unscaled
                // disp32 for EVEX memory operands, even for small frames.
                // (The second byte's bit 5, cleared, reaches xmm8 and above.)
                let high = matches!(c, Arg::Fp(r) if r >= 8);
                self.x(&[0x62, if high { 0xd3 } else { 0xf3 }, 0x75, 0x08, 0x25]);
                match c {
                    Arg::Fp(r) => self.x(&[0xc0 | (r & 7)]),
                    Arg::Slot(i) => {
                        self.x(&[0x83]);
                        self.w(i * 16)
                    }
                    _ => unreachable!(),
                }
                self.x(&[0xe4]);
            }
            0x52 | 0x105..=0x108 => {
                self.scratch(2, true);
                self.vload(2, c);
                match k {
                    0x52 => {
                        self.x(&[
                            0x66, 0x0f, 0xdb, 0xc2, 0x66, 0x0f, 0xdf, 0xd1, 0x66, 0x0f, 0xeb, 0xc2,
                        ]); // pand xmm0,xmm2;pandn xmm2,xmm1;por xmm0,xmm2
                    }
                    0x105 => {
                        self.x(&[0x0f, 0x59, 0xc1, 0x0f, 0x58, 0xc2]); // mulps xmm0,xmm1;addps xmm0,xmm2
                    }
                    0x106 => {
                        self.x(&[0x0f, 0x59, 0xc1, 0x0f, 0x5c, 0xd0, 0x0f, 0x28, 0xc2]); // mulps xmm0,xmm1;subps xmm2,xmm0;movaps xmm0,xmm2
                    }
                    0x107 => {
                        self.x(&[0x66, 0x0f, 0x59, 0xc1, 0x66, 0x0f, 0x58, 0xc2]); // mulpd xmm0,xmm1;addpd xmm0,xmm2
                    }
                    _ => {
                        self.x(&[
                            0x66, 0x0f, 0x59, 0xc1, 0x66, 0x0f, 0x5c, 0xd0, 0x0f, 0x28, 0xc2,
                        ]); // mulpd xmm0,xmm1;subpd xmm2,xmm0;movaps xmm0,xmm2
                    }
                }
                self.scratch(2, false)
            }
            0x65 => {
                self.x(&[0x66, 0x0f, 0x63, 0xc1]); // packsswb xmm0,xmm1
            }
            0x66 => {
                self.x(&[0x66, 0x0f, 0x67, 0xc1]); // packuswb xmm0,xmm1
            }
            0x85 => {
                self.x(&[0x66, 0x0f, 0x6b, 0xc1]); // packssdw xmm0,xmm1
            }
            0x86 if self.cpu.sse41 => {
                self.x(&[0x66, 0x0f, 0x38, 0x2b, 0xc1]); // packusdw xmm0,xmm1
            }
            0x86 => {
                self.scratch(2, true);
                self.x(&[
                    0x0f, 0x28, 0xd0, 0x66, 0x0f, 0x72, 0xe2, 0x1f, 0x66, 0x0f, 0xdf, 0xd0, 0x0f,
                    0x28, 0xc1, 0x66, 0x0f, 0x72, 0xe0, 0x1f, 0x66, 0x0f, 0xdf, 0xc1, 0x66, 0x0f,
                    0x76, 0xc9, 0x66, 0x0f, 0x72, 0xd1, 0x1f, 0x66, 0x0f, 0x72, 0xf1, 0x0f, 0x66,
                    0x0f, 0xfa, 0xd1, 0x66, 0x0f, 0xfa, 0xc1, 0x66, 0x0f, 0x6b, 0xd0, 0xf2, 0x0f,
                    0x70, 0xc9, 0x00, 0x66, 0x0f, 0x6c, 0xc9, 0x66, 0x0f, 0xef, 0xd1, 0x0f, 0x28,
                    0xc2,
                ]); // movaps xmm2,xmm0;psrad xmm2,31;pandn xmm2,xmm0;movaps xmm0,xmm1;psrad xmm0,31;pandn xmm0,xmm1;pcmpeqd xmm1,xmm1;psrld xmm1,31;pslld xmm1,15;psubd xmm2,xmm1;psubd xmm0,xmm1;packssdw xmm2,xmm0;pshuflw xmm1,xmm1,0;punpcklqdq xmm1,xmm1;pxor xmm2,xmm1;movaps xmm0,xmm2
                self.scratch(2, false)
            }
            0x6f => {
                self.x(&[0x66, 0x0f, 0xec, 0xc1]); // paddsb xmm0,xmm1
            }
            0x70 => {
                self.x(&[0x66, 0x0f, 0xdc, 0xc1]); // paddusb xmm0,xmm1
            }
            0x72 => {
                self.x(&[0x66, 0x0f, 0xe8, 0xc1]); // psubsb xmm0,xmm1
            }
            0x73 => {
                self.x(&[0x66, 0x0f, 0xd8, 0xc1]); // psubusb xmm0,xmm1
            }
            0x8f => {
                self.x(&[0x66, 0x0f, 0xed, 0xc1]); // paddsw xmm0,xmm1
            }
            0x90 => {
                self.x(&[0x66, 0x0f, 0xdd, 0xc1]); // paddusw xmm0,xmm1
            }
            0x92 => {
                self.x(&[0x66, 0x0f, 0xe9, 0xc1]); // psubsw xmm0,xmm1
            }
            0x93 => {
                self.x(&[0x66, 0x0f, 0xd9, 0xc1]); // psubusw xmm0,xmm1
            }
            0x77 => {
                self.x(&[0x66, 0x0f, 0xda, 0xc1]); // pminub xmm0,xmm1
            }
            0x79 => {
                self.x(&[0x66, 0x0f, 0xde, 0xc1]); // pmaxub xmm0,xmm1
            }
            0x96 => {
                self.x(&[0x66, 0x0f, 0xea, 0xc1]); // pminsw xmm0,xmm1
            }
            0x98 => {
                self.x(&[0x66, 0x0f, 0xee, 0xc1]); // pmaxsw xmm0,xmm1
            }
            0x7b => {
                self.x(&[0x66, 0x0f, 0xe0, 0xc1]); // pavgb xmm0,xmm1
            }
            0x9b => {
                self.x(&[0x66, 0x0f, 0xe3, 0xc1]); // pavgw xmm0,xmm1
            }
            0x76 | 0x78 | 0x97 | 0x99 | 0xb6..=0xb9 => {
                if self.cpu.sse41 {
                    let op = match k {
                        0x76 => 0x38,
                        0x78 => 0x3c,
                        0x97 => 0x3a,
                        0x99 => 0x3e,
                        _ => [0x39, 0x3b, 0x3d, 0x3f][(k - 0xb6) as usize],
                    };
                    self.x(&[0x66, 15, 0x38, op, 0xc1])
                } else {
                    self.scratch(3, true);
                    let max = k & 31 >= 24;
                    if k >= 0xb6 && k & 1 == 1 {
                        self.x(&[
                            0x66, 0x0f, 0x76, 0xdb, 0x66, 0x0f, 0x72, 0xf3, 0x1f, 0x66, 0x0f, 0xef,
                            0xc3, 0x66, 0x0f, 0xef, 0xcb,
                        ]); // pcmpeqd xmm3,xmm3;pslld xmm3,31;pxor xmm0,xmm3;pxor xmm1,xmm3
                    }
                    if k < 0x90 {
                        self.x(&[
                            0x66, 0x0f, 0x74, 0xdb, 0x66, 0x0f, 0x71, 0xf3, 0x0f, 0x66, 0x0f, 0x63,
                            0xdb, 0x66, 0x0f, 0xef, 0xc3, 0x66, 0x0f, 0xef, 0xcb,
                        ]); // pcmpeqb xmm3,xmm3;psllw xmm3,15;packsswb xmm3,xmm3;pxor xmm0,xmm3;pxor xmm1,xmm3
                        if max {
                            self.x(&[0x66, 0x0f, 0xde, 0xc1]); // pmaxub xmm0,xmm1
                        } else {
                            self.x(&[0x66, 0x0f, 0xda, 0xc1]); // pminub xmm0,xmm1
                        }
                        self.x(&[0x66, 0x0f, 0xef, 0xc3]); // pxor xmm0,xmm3
                    } else if k < 0xa0 {
                        self.x(&[
                            0x66, 0x0f, 0x75, 0xdb, 0x66, 0x0f, 0x71, 0xf3, 0x0f, 0x66, 0x0f, 0xef,
                            0xc3, 0x66, 0x0f, 0xef, 0xcb,
                        ]); // pcmpeqw xmm3,xmm3;psllw xmm3,15;pxor xmm0,xmm3;pxor xmm1,xmm3
                        if max {
                            self.x(&[0x66, 0x0f, 0xee, 0xc1]); // pmaxsw xmm0,xmm1
                        } else {
                            self.x(&[0x66, 0x0f, 0xea, 0xc1]); // pminsw xmm0,xmm1
                        }
                        self.x(&[0x66, 0x0f, 0xef, 0xc3]); // pxor xmm0,xmm3
                    } else {
                        self.x(&[0x0f, 0x28, 0xd0, 0x66, 0x0f, 0x66, 0xd1]); // movaps xmm2,xmm0;pcmpgtd xmm2,xmm1
                        if max {
                            self.x(&[
                                0x66, 0x0f, 0xdb, 0xc2, 0x66, 0x0f, 0xdf, 0xd1, 0x66, 0x0f, 0xeb,
                                0xc2,
                            ]); // pand xmm0,xmm2;pandn xmm2,xmm1;por xmm0,xmm2
                        } else {
                            self.x(&[
                                0x66, 0x0f, 0xdb, 0xca, 0x66, 0x0f, 0xdf, 0xd0, 0x66, 0x0f, 0xeb,
                                0xca, 0x0f, 0x28, 0xc1,
                            ]); // pand xmm1,xmm2;pandn xmm2,xmm0;por xmm1,xmm2;movaps xmm0,xmm1
                        }
                        if k & 1 == 1 {
                            self.x(&[0x66, 0x0f, 0xef, 0xc3]); // pxor xmm0,xmm3
                        }
                    }
                    self.scratch(3, false)
                }
            }
            0x82 if self.cpu.ssse3 => {
                self.x(&[
                    0x66, 0x0f, 0x38, 0x0b, 0xc1, 0x66, 0x0f, 0x75, 0xc9, 0x66, 0x0f, 0x71, 0xf1,
                    0x0f, 0x66, 0x0f, 0x75, 0xc8, 0x66, 0x0f, 0xef, 0xc1,
                ]); // pmulhrsw xmm0,xmm1;pcmpeqw xmm1,xmm1;psllw xmm1,15;pcmpeqw xmm1,xmm0;pxor xmm0,xmm1
            }
            0x82 | 0xb5 | 0xd5 | 0x9c..=0x9f | 0xbc..=0xbf | 0xdc..=0xdf | 0x112 | 0x113 => {
                self.sse_mul(k, c)
            }
            0xba => {
                self.x(&[0x66, 0x0f, 0xf5, 0xc1]); // pmaddwd xmm0,xmm1
            }
            0xea | 0xeb | 0xf6 | 0xf7 => {
                if k >= 0xf6 {
                    self.x(&[0x66])
                }
                self.x(&[15, if k & 1 == 0 { 0x5d } else { 0x5f }, 0xc8]);
                self.x(&[0x0f, 0x28, 0xc1]); // movaps xmm0,xmm1
            }
            _ => unreachable!("SIMD {k:x}"),
        }
    }

    fn sse_mul(&mut self, k: u32, c: Arg) {
        if k == 0xd5 && self.cpu.avx512dq {
            self.x(&[0x62, 0xf2, 0xfd, 0x08, 0x40, 0xc1]); // vpmullq xmm0,xmm0,xmm1
            return;
        }
        let n = match k {
            0x113 => 5,
            0x112 | 0xd5 => 4,
            0xdc | 0xdd if !self.cpu.sse41 => 3,
            _ => 2,
        };
        self.scratch(n, true);
        match k {
            0x82 => {
                self.x(&[
                    0x0f, 0x28, 0xd0, 0x66, 0x0f, 0xd5, 0xc1, 0x66, 0x0f, 0xe5, 0xd1, 0x0f, 0x28,
                    0xc8, 0x66, 0x0f, 0x61, 0xc2, 0x66, 0x0f, 0x69, 0xca, 0x66, 0x0f, 0x76, 0xd2,
                    0x66, 0x0f, 0x72, 0xd2, 0x1f, 0x66, 0x0f, 0x72, 0xf2, 0x0e, 0x66, 0x0f, 0xfe,
                    0xc2, 0x66, 0x0f, 0xfe, 0xca, 0x66, 0x0f, 0x72, 0xe0, 0x0f, 0x66, 0x0f, 0x72,
                    0xe1, 0x0f, 0x66, 0x0f, 0x6b, 0xc1,
                ]); // movaps xmm2,xmm0;pmullw xmm0,xmm1;pmulhw xmm2,xmm1;movaps xmm1,xmm0;punpcklwd xmm0,xmm2;punpckhwd xmm1,xmm2;pcmpeqd xmm2,xmm2;psrld xmm2,31;pslld xmm2,14;paddd xmm0,xmm2;paddd xmm1,xmm2;psrad xmm0,15;psrad xmm1,15;packssdw xmm0,xmm1
            }
            0xb5 => {
                self.x(&[
                    0x0f, 0x28, 0xd0, 0x66, 0x0f, 0xf4, 0xc1, 0x66, 0x0f, 0x73, 0xd2, 0x20, 0x66,
                    0x0f, 0x73, 0xd1, 0x20, 0x66, 0x0f, 0xf4, 0xd1, 0x66, 0x0f, 0x70, 0xc0, 0x88,
                    0x66, 0x0f, 0x70, 0xd2, 0x88, 0x66, 0x0f, 0x62, 0xc2,
                ]); // movaps xmm2,xmm0;pmuludq xmm0,xmm1;psrlq xmm2,32;psrlq xmm1,32;pmuludq xmm2,xmm1;pshufd xmm0,xmm0,0x88;pshufd xmm2,xmm2,0x88;punpckldq xmm0,xmm2
            }
            0xd5 => {
                self.x(&[
                    0x66, 0x0f, 0x70, 0xd1, 0xb1, 0x0f, 0x28, 0xd8, 0x66, 0x0f, 0xf4, 0xc1, 0x0f,
                    0x28, 0xe3, 0x66, 0x0f, 0xf4, 0xda, 0x66, 0x0f, 0x73, 0xd4, 0x20, 0x66, 0x0f,
                    0xf4, 0xe1, 0x66, 0x0f, 0xd4, 0xdc, 0x66, 0x0f, 0x73, 0xf3, 0x20, 0x66, 0x0f,
                    0xd4, 0xc3,
                ]); // pshufd xmm2,xmm1,0xb1;movaps xmm3,xmm0;pmuludq xmm0,xmm1;movaps xmm4,xmm3;pmuludq xmm3,xmm2;psrlq xmm4,32;pmuludq xmm4,xmm1;paddq xmm3,xmm4;psllq xmm3,32;paddq xmm0,xmm3
            }
            0x9c..=0x9f => {
                let unpack = if k & 1 == 0 { 0x60 } else { 0x68 };
                self.x(&[0x66, 0x0f, 0xef, 0xd2]); // pxor xmm2,xmm2
                if k < 0x9e {
                    self.x(&[0x66, 0x0f, 0x64, 0xd0]); // pcmpgtb xmm2,xmm0
                }
                self.x(&[0x66, 15, unpack, 0xc2]);
                if k < 0x9e {
                    self.x(&[0x66, 0x0f, 0xef, 0xd2, 0x66, 0x0f, 0x64, 0xd1]); // pxor xmm2,xmm2;pcmpgtb xmm2,xmm1
                }
                self.x(&[0x66, 15, unpack, 0xca]);
                self.x(&[0x66, 0x0f, 0xd5, 0xc1]); // pmullw xmm0,xmm1
            }
            0xbc..=0xbf => {
                self.x(&[0x0f, 0x28, 0xd0, 0x66, 0x0f, 0xd5, 0xc1]); // movaps xmm2,xmm0;pmullw xmm0,xmm1
                if k < 0xbe {
                    self.x(&[0x66, 0x0f, 0xe5, 0xd1]); // pmulhw xmm2,xmm1
                } else {
                    self.x(&[0x66, 0x0f, 0xe4, 0xd1]); // pmulhuw xmm2,xmm1
                }
                if k & 1 == 0 {
                    self.x(&[0x66, 0x0f, 0x61, 0xc2]); // punpcklwd xmm0,xmm2
                } else {
                    self.x(&[0x66, 0x0f, 0x69, 0xc2]); // punpckhwd xmm0,xmm2
                }
            }
            0xdc..=0xdf => {
                let p = if k & 1 == 0 { 0x50 } else { 0xfa };
                self.x(&[0x66, 15, 0x70, 0xc0, p, 0x66, 15, 0x70, 0xc9, p]);
                if k >= 0xde {
                    self.x(&[0x66, 0x0f, 0xf4, 0xc1]); // pmuludq xmm0,xmm1
                } else if self.cpu.sse41 {
                    self.x(&[0x66, 0x0f, 0x38, 0x28, 0xc1]); // pmuldq xmm0,xmm1
                } else {
                    self.x(&[
                        0x0f, 0x28, 0xd0, 0x0f, 0x28, 0xd9, 0x66, 0x0f, 0x72, 0xe2, 0x1f, 0x66,
                        0x0f, 0x72, 0xe3, 0x1f, 0x66, 0x0f, 0xdb, 0xd1, 0x66, 0x0f, 0xdb, 0xd8,
                        0x66, 0x0f, 0xfe, 0xd3, 0x66, 0x0f, 0x73, 0xf2, 0x20, 0x66, 0x0f, 0xf4,
                        0xc1, 0x66, 0x0f, 0xfb, 0xc2,
                    ]); // movaps xmm2,xmm0;movaps xmm3,xmm1;psrad xmm2,31;psrad xmm3,31;pand xmm2,xmm1;pand xmm3,xmm0;paddd xmm2,xmm3;psllq xmm2,32;pmuludq xmm0,xmm1;psubq xmm0,xmm2
                }
            }
            0x112 | 0x113 => {
                if k == 0x113 {
                    self.vload(5, c)
                }
                // Sign extend the two halves before pairwise dot products.
                self.x(&[
                    0x66, 0x0f, 0xef, 0xd2, 0x66, 0x0f, 0x64, 0xd0, 0x0f, 0x28, 0xd8, 0x66, 0x0f,
                    0x60, 0xc2, 0x66, 0x0f, 0x68, 0xda, 0x66, 0x0f, 0xef, 0xd2, 0x66, 0x0f, 0x64,
                    0xd1, 0x0f, 0x28, 0xe1, 0x66, 0x0f, 0x60, 0xca, 0x66, 0x0f, 0x68, 0xe2, 0x66,
                    0x0f, 0xf5, 0xc1, 0x66, 0x0f, 0xf5, 0xdc,
                ]); // pxor xmm2,xmm2;pcmpgtb xmm2,xmm0;movaps xmm3,xmm0;punpcklbw xmm0,xmm2;punpckhbw xmm3,xmm2;pxor xmm2,xmm2;pcmpgtb xmm2,xmm1;movaps xmm4,xmm1;punpcklbw xmm1,xmm2;punpckhbw xmm4,xmm2;pmaddwd xmm0,xmm1;pmaddwd xmm3,xmm4
                if k == 0x112 {
                    self.x(&[
                        0x66, 0x0f, 0x72, 0xf0, 0x10, 0x66, 0x0f, 0x72, 0xf3, 0x10, 0x66, 0x0f,
                        0x72, 0xe0, 0x10, 0x66, 0x0f, 0x72, 0xe3, 0x10, 0x66, 0x0f, 0x6b, 0xc3,
                    ]); // pslld xmm0,16;pslld xmm3,16;psrad xmm0,16;psrad xmm3,16;packssdw xmm0,xmm3
                } else {
                    if self.cpu.ssse3 {
                        self.x(&[0x66, 0x0f, 0x38, 0x02, 0xc3]); // phaddd xmm0,xmm3
                    } else {
                        self.x(&[
                            0x0f, 0x28, 0xc8, 0x0f, 0xc6, 0xc3, 0x88, 0x0f, 0xc6, 0xcb, 0xdd, 0x66,
                            0x0f, 0xfe, 0xc1,
                        ]); // movaps xmm1,xmm0;shufps xmm0,xmm3,0x88;shufps xmm1,xmm3,0xdd;paddd xmm0,xmm1
                    }
                    self.x(&[0x66, 0x0f, 0xfe, 0xc5]); // paddd xmm0,xmm5
                }
            }
            _ => unreachable!(),
        }
        self.scratch(n, false)
    }

    fn sse_cmp(&mut self, k: u32) {
        let (size, i) = if k >= 0xd6 {
            (3, [0, 1, 2, 4, 6, 8][(k - 0xd6) as usize])
        } else {
            ((k - 35) / 10, (k - 35) % 10)
        };
        let flip = matches!(i, 2 | 3 | 8 | 9);
        if i <= 1 {
            if size != 3 {
                self.x(&[0x66, 15, 0x74 + size as u8, 0xc1])
            } else if self.cpu.sse41 {
                self.x(&[0x66, 0x0f, 0x38, 0x29, 0xc1]); // pcmpeqq xmm0,xmm1
            } else {
                self.x(&[
                    0x66, 0x0f, 0x76, 0xc1, 0x66, 0x0f, 0x70, 0xc8, 0xb1, 0x66, 0x0f, 0xdb, 0xc1,
                ]); // pcmpeqd xmm0,xmm1;pshufd xmm1,xmm0,0xb1;pand xmm0,xmm1
            }
        } else if size == 3 && !self.cpu.sse42 {
            self.scratch(3, true);
            if flip {
                self.x(&[0x0f, 0x28, 0xd0, 0x0f, 0x28, 0xc1, 0x0f, 0x28, 0xca]); // movaps xmm2,xmm0;movaps xmm0,xmm1;movaps xmm1,xmm2
            }
            // Signed high dword comparison. If equal, subtraction of
            // unsigned low halves determines the borrow in the high half.
            self.x(&[
                0x0f, 0x28, 0xd0, 0x66, 0x0f, 0x66, 0xd1, 0x0f, 0x28, 0xd8, 0x66, 0x0f, 0x76, 0xd9,
                0x66, 0x0f, 0xfb, 0xc8, 0x66, 0x0f, 0x72, 0xe1, 0x1f, 0x66, 0x0f, 0xdb, 0xcb, 0x66,
                0x0f, 0xeb, 0xca, 0x66, 0x0f, 0x70, 0xc1, 0xf5,
            ]); // movaps xmm2,xmm0;pcmpgtd xmm2,xmm1;movaps xmm3,xmm0;pcmpeqd xmm3,xmm1;psubq xmm1,xmm0;psrad xmm1,31;pand xmm1,xmm3;por xmm1,xmm2;pshufd xmm0,xmm1,0xf5
            self.scratch(3, false)
        } else {
            if i & 1 == 1 {
                self.scratch(2, true);
                self.x(&[0x66, 0x0f, 0x76, 0xd2]); // pcmpeqd xmm2,xmm2
                match size {
                    0 => {
                        self.x(&[0x66, 0x0f, 0x71, 0xf2, 0x0f, 0x66, 0x0f, 0x63, 0xd2]); // psllw xmm2,15;packsswb xmm2,xmm2
                    }
                    1 => {
                        self.x(&[0x66, 0x0f, 0x71, 0xf2, 0x0f]); // psllw xmm2,15
                    }
                    _ => {
                        self.x(&[0x66, 0x0f, 0x72, 0xf2, 0x1f]); // pslld xmm2,31
                    }
                }
                self.x(&[0x66, 0x0f, 0xef, 0xc2, 0x66, 0x0f, 0xef, 0xca]); // pxor xmm0,xmm2;pxor xmm1,xmm2
                self.scratch(2, false)
            }
            if size == 3 {
                self.x(&[0x66, 15, 0x38, 0x37])
            } else {
                self.x(&[0x66, 15, 0x64 + size as u8])
            }
            self.x(&[if flip { 0xc8 } else { 0xc1 }]);
            if flip {
                self.x(&[0x0f, 0x28, 0xc1]); // movaps xmm0,xmm1
            }
        }
        if i == 1 || i >= 6 {
            self.x(&[0x66, 0x0f, 0x76, 0xc9, 0x66, 0x0f, 0xef, 0xc1]); // pcmpeqd xmm1,xmm1;pxor xmm0,xmm1
        }
    }
}
