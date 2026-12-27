//! Instance state, checked funcref calls and sequentially consistent atomics.
//! The head of `code.rs` lists the registers a lowering may write.
use super::*;
use crate::runtime::{TableView, Vm};
use std::mem::offset_of;
const _: () = {
    assert!(offset_of!(Vm, tables) == 64 && offset_of!(Vm, signatures) == 72);
    assert!(offset_of!(Vm, segments) == 80 && offset_of!(Vm, elems) == 88);
    assert!(size_of::<TableView>() == 16);
};

impl Code {
    pub fn memory_size(&mut self, slot: u32) {
        if self.arm() {
            self.w(0xf9401289); // ldr x9,[x20,#32]
            self.w(0xc8dffd29); // ldar x9,[x9]
            self.w(0xd350fd29); // lsr x9,x9,#16
        } else {
            self.x(&[
                0x48, 0x8b, 0x45, 0x20, 0x48, 0x8b, 0x00, 0x48, 0xc1, 0xe8, 0x10,
            ]); // mov rax,[rbp+32];mov rax,[rax];shr rax,16
        }
        self.store(slot)
    }
    pub fn drop_segment(&mut self, elem: bool, index: u32) {
        if self.arm() {
            self.w(if elem {
                0xf9402e89 /* ldr x9,[x20,#88] */
            } else {
                0xf9402a89 /* ldr x9,[x20,#80] */
            });
            self.w(0x5280002a); // mov w10,#1
            self.amem(0x39000000, 10, 9, index, 0)
        } else {
            self.x(&[0x48, 0x8b, 0x45, if elem { 88 } else { 80 }, 0xc6]);
            self.xm(0, 0, index);
            self.x(&[1]);
        }
        self.top = None;
    }
    // A checked call leaves the native entry address in x9/rax. The
    // argument setup in Code::call preserves this register.
    pub fn table(&mut self, id: u32, slot: u32, op: u8, sig: u32) {
        let call = op == 0x11;
        let size = op == 0x10;
        if !size {
            self.load(0, Arg::Slot(slot));
        }
        let bounds = self.trap_label(if call { INVALID_CALL } else { TABLE_BOUNDS });
        if self.arm() {
            self.w(0xf940228a); // ldr x10,[x20,#64]
            if id != 0 {
                self.addr(10, 10, id * 16)
            }
            if size {
                self.w(0xf9400549); // ldr x9,[x10,#8]
            } else {
                self.w(0xa9402d4a); // ldp x10,x11,[x10]
                self.w(0x2a0903e9); // mov w9,w9
                self.w(0xeb0b013f); // cmp x9,x11
                self.cond(3, 2, bounds);
                if op == 0x26 {
                    self.load(2, Arg::Slot(slot + 1));
                    self.w(0xb829794b); // str w11,[x10,x9,lsl #2]
                } else {
                    self.w(0xb8697949); // ldr w9,[x10,x9,lsl #2]
                }
                if call {
                    self.w(0x71000529); // subs w9,w9,#1
                    self.cond(2, 3, bounds);
                    // What a table holds is a function's number: checked
                    // here too, so that no value that came to be there
                    // otherwise is read past the functions' addresses.
                    self.ai(11, self.functions as u64);
                    self.w(0x6b0b013f); // cmp w9,w11
                    self.cond(3, 2, bounds);
                    self.w(0xf940268a); // ldr x10,[x20,#72]
                    self.w(0xb869794a); // ldr w10,[x10,x9,lsl #2]
                    if sig < 4096 {
                        self.w(0x7100015f | (sig << 10));
                    } else {
                        self.ai(11, sig as u64);
                        self.w(0x6b0b015f); // cmp w10,w11
                    }
                    let mismatch = self.trap_label(BAD_SIGNATURE);
                    self.cond(5, 1, mismatch);
                    self.w(0xf940068a); // ldr x10,[x20,#8]
                    self.w(0xf8697949); // ldr x9,[x10,x9,lsl #3]
                }
            }
        } else {
            self.x(&[0x48, 0x8b, 0x4d, 0x40]); // mov rcx,[rbp+64]
            if size {
                self.x(&[0x48, 0x8b]);
                self.xm(0, 1, id * 16 + 8);
            } else {
                self.x(&[0x89, 0xc0]); // mov eax,eax
                self.x(&[0x48, 0x3b]);
                self.xm(0, 1, id * 16 + 8);
                self.cond(3, 2, bounds);
                self.x(&[0x48, 0x8b]);
                self.xm(1, 1, id * 16);
                if op == 0x26 {
                    self.load(2, Arg::Slot(slot + 1));
                    self.x(&[0x89, 0x14, 0x81]); /* mov [rcx+rax*4],edx */
                } else {
                    self.x(&[0x8b, 0x04, 0x81]); /* mov eax,[rcx+rax*4] */
                }
                if call {
                    self.x(&[0x83, 0xe8, 0x01]); // sub eax,1
                    self.cond(2, 3, bounds);
                    // (As on ARM: no entry is past the functions.)
                    self.x(&[0x3d]); // cmp eax,imm32
                    self.w(self.functions);
                    self.cond(3, 2, bounds);
                    self.x(&[0x48, 0x8b, 0x4d, 0x48]); // mov rcx,[rbp+72]
                    self.x(&[0x81, 0x3c, 0x81]);
                    self.w(sig);
                    let mismatch = self.trap_label(BAD_SIGNATURE);
                    self.cond(5, 1, mismatch);
                    self.x(&[0x48, 0x8b, 0x4d, 0x08, 0x48, 0x8b, 0x04, 0xc1]); /* mov rcx,[rbp+8];mov rax,[rcx+rax*8] */
                }
            }
        }
        self.top = None;
        if size || op == 0x25 {
            self.store(slot)
        }
    }

    pub fn atomic(&mut self, id: u32, off: u64, s: u32) {
        self.top = None;
        if id == 3 {
            if self.arm() {
                self.w(0xd5033bbf); // dmb ish
            } else {
                self.x(&[0x0f, 0xae, 0xf0]); // mfence
            }
            return;
        }
        let op = (id - 16) / 7;
        let scale = [2, 3, 0, 1, 0, 1, 2][((id - 16) % 7) as usize];
        let n = 1u64 << scale;
        if self
            .exact_address(off, n, Arg::Slot(s), false, op == 0)
            .is_none()
        {
            return;
        }
        if n > 1 {
            if self.arm() {
                self.w([
                    0, 0xf240015f, /* tst x10,#1 */
                    0xf240055f, /* tst x10,#3 */
                    0xf240095f, /* tst x10,#7 */
                ][scale as usize]);
            } else {
                self.x(&[0xa8, n as u8 - 1]);
            }
            let l = self.trap_label(UNALIGNED);
            self.cond(5, 1, l);
        }
        if self.arm() {
            self.arm_atomic(op, scale, s)
        } else {
            self.x_atomic(op, scale, s)
        }
        if op != 1 {
            self.store(s)
        }
    }
    fn arm_atomic(&mut self, op: u32, scale: u32, s: u32) {
        let sz = scale << 30;
        if op != 0 {
            self.load(2, Arg::Slot(s + 1))
        }
        if op == 8 {
            self.load(3, Arg::Slot(s + 2))
        }
        if op <= 1 {
            self.memory_site(false);
        }
        match op {
            0 => self.w(sz | 0x08dffd49 /* ldarb w9,[x10] */),
            1 => self.w(sz | 0x089ffd4b /* stlrb w11,[x10] */),
            _ if self.cpu.lse => {
                let ins = match op {
                    2 => 0x38eb0149, // ldaddalb w11,w9,[x10]
                    3 => {
                        self.w(0xcb0b03eb); // neg x11,x11
                        0x38eb0149 /* ldaddalb w11,w9,[x10] */
                    }
                    4 => {
                        self.w(0xaa2b03eb); // mvn x11,x11
                        0x38eb1149 /* ldclralb w11,w9,[x10] */
                    }
                    5 => 0x38eb3149, // ldsetalb w11,w9,[x10]
                    6 => 0x38eb2149, // ldeoralb w11,w9,[x10]
                    7 => 0x38eb8149, // swpalb w11,w9,[x10]
                    8 => 0x08ebfd4c, // casalb w11,w12,[x10]
                    _ => unreachable!(),
                };
                self.memory_site(false);
                self.w(sz | ins);
                if op == 8 {
                    self.w(0xaa0b03e9); // mov x9,x11
                }
            }
            _ => {
                if op == 8 && scale != 3 {
                    self.w([
                        0x53001d6b, /* uxtb w11,w11 */
                        0x53003d6b, /* uxth w11,w11 */
                        0x2a0b03eb, /* mov w11,w11 */
                    ][scale as usize])
                }
                let retry = self.label();
                self.bind(retry);
                self.memory_site(false);
                self.w(sz | 0x085ffd49 /* ldaxrb w9,[x10] */);
                match op {
                    2 => {
                        self.w(0x8b0b012c); // add x12,x9,x11
                    }
                    3 => {
                        self.w(0xcb0b012c); // sub x12,x9,x11
                    }
                    4 => {
                        self.w(0x8a0b012c); // and x12,x9,x11
                    }
                    5 => {
                        self.w(0xaa0b012c); // orr x12,x9,x11
                    }
                    6 => {
                        self.w(0xca0b012c); // eor x12,x9,x11
                    }
                    7 => {
                        self.w(0xaa0b03ec); // mov x12,x11
                    }
                    8 => {
                        self.w(0xeb0b013f); // cmp x9,x11
                        self.w(0x54000061); // b.ne .+12
                    }
                    _ => unreachable!(),
                }
                self.w(sz | 0x080dfd4c /* stlxrb w13,w12,[x10] */);
                let delta = self.labels[retry] as i32 - self.bytes.len() as i32;
                self.w(0x3500000d | (((delta >> 2) as u32 & 0x7ffff) << 5)); // cbnz w13,retry
            }
        }
    }
    fn x_atomic(&mut self, op: u32, scale: u32, s: u32) {
        let narrow = scale == 0;
        let load = |c: &mut Self| {
            c.memory_site(false);
            c.x(match scale {
                0 => &[0x41, 0x0f, 0xb6, 0x00],
                1 => &[0x41, 0x0f, 0xb7, 0x00],
                2 => &[0x41, 0x8b, 0x00],
                _ => &[0x49, 0x8b, 0x00],
            })
        };
        self.x(&[0x49, 0x89, 0xc0]); // mov r8,rax
        if op == 0 {
            load(self);
            return;
        }
        if op != 8 {
            self.load(1, Arg::Slot(s + 1));
        }
        if op == 3 {
            self.x(&[0x48, 0xf7, 0xd9]); // neg rcx
        }
        let retry = self.label();
        if op == 8 {
            self.load(0, Arg::Slot(s + 1));
            self.load(1, Arg::Slot(s + 2));
        }
        if matches!(op, 4..=6) {
            load(self);
            self.bind(retry);
            self.x(&[0x48, 0x89, 0xc2]); // mov rdx,rax
            self.x(&[0x48, [0x21, 0x09, 0x31][(op - 4) as usize], 0xca]);
        }
        self.memory_site(false);
        if !matches!(op, 1 | 7) {
            self.x(&[0xf0])
        }
        if scale == 1 {
            self.x(&[0x66])
        }
        self.x(&[if scale == 3 { 0x49 } else { 0x41 }]);
        let bit = (!narrow) as u8;
        match op {
            1 | 7 => self.x(&[0x86 + bit, 8]),     // xchg
            2 | 3 => self.x(&[15, 0xc0 + bit, 8]), // lock xadd
            4..=6 => {
                self.x(&[15, 0xb0 + bit, 16]);
                self.cond(5, 1, retry);
            }
            8 => self.x(&[15, 0xb0 + bit, 8]),
            _ => unreachable!(),
        }
        if op == 1 {
            return;
        }
        let src = matches!(op, 2 | 3 | 7) as u8;
        match scale {
            0 | 1 => self.x(&[15, 0xb6 + scale as u8, 0xc0 + src]),
            2 => self.x(&[0x8b, 0xc0 + src]),
            _ if src == 1 => {
                self.x(&[0x48, 0x89, 0xc8]); // mov rax,rcx
            }
            _ => {}
        }
    }
}
