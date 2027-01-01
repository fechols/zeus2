//! Debug-only Wasm instrumentation. A private import receives the program's
//! original offsets and copies of its values. Scratch locals hold operands
//! across the call, including the addresses needed by data watchpoints.
use anyhow::{Result, ensure};
use wasm_encoder::{Function, Instruction as I, ValType as T};
use wasmparser::Parser;
use wasmparser::{Operator, Payload, ValType, ValidPayload, Validator};

#[derive(Default)]
pub(super) struct Plan {
    pub globals: Vec<T>,
    pub functions: std::collections::VecDeque<Body>,
}
pub(super) struct Body {
    index: u32,
    locals: Vec<T>,
    declared: Vec<(u32, T)>,
    scratch: Vec<(u32, T)>,
    stack: std::collections::VecDeque<Vec<(u32, T)>>,
}
fn convert(ty: ValType) -> Result<T> {
    Ok(match ty {
        ValType::I32 => T::I32,
        ValType::I64 => T::I64,
        ValType::F32 => T::F32,
        ValType::F64 => T::F64,
        ValType::V128 => T::V128,
        ValType::Ref(r) if r == wasmparser::RefType::FUNCREF => T::FUNCREF,
        ValType::Ref(r) if r == wasmparser::RefType::EXTERNREF => T::EXTERNREF,
        ValType::Ref(_) => {
            use wasm_encoder::reencode::Reencode;
            wasm_encoder::reencode::RoundtripReencoder.val_type(ty)?
        }
    })
}

pub(super) fn plan(bytes: &[u8]) -> Result<Plan> {
    let mut plan = Plan::default();
    let mut validator = Validator::new();
    let mut copies = 0u64;
    for p in Parser::new(0).parse_all(bytes) {
        let p = p?;
        if let Payload::GlobalSection(globals) = &p {
            for g in globals.clone() {
                plan.globals.push(convert(g?.ty.content_type)?);
            }
        }
        if let ValidPayload::Func(f, b) = validator.payload(&p)? {
            let mut v = f.into_validator(Default::default());
            let mut reader = b.get_binary_reader();
            v.read_locals(&mut reader)?;
            let locals = (0..v.len_locals())
                .map(|i| convert(v.get_local_type(i).unwrap()))
                .collect::<Result<Vec<_>>>()?;
            let mut declared = vec![];
            for local in b.get_locals_reader()? {
                let (n, t) = local?;
                declared.push((n, convert(t)?));
            }
            let mut body = Body {
                index: v.index(),
                locals,
                declared,
                scratch: vec![],
                stack: Default::default(),
            };
            let mut slots = std::collections::HashMap::new();
            let mut ops = b.get_operators_reader()?;
            while !ops.eof() {
                let (op, pc) = ops.read_with_offset()?;
                let mut stack = vec![];
                let height = v.operand_stack_height();
                copies += height as u64 + 1;
                ensure!(copies <= 8_000_000, "debug image too large");
                for d in 0..height {
                    let Some(Some(t)) = v.get_operand_type(d as usize) else {
                        stack.clear();
                        break;
                    };
                    if matches!(t,ValType::Ref(r) if !r.is_nullable()) {
                        stack.clear();
                        break;
                    }
                    let t = convert(t)?;
                    let slot = *slots.entry((d, t)).or_insert_with(|| {
                        let id = v.len_locals() + 1 + body.scratch.len() as u32;
                        body.scratch.push((1, t));
                        id
                    });
                    stack.push((slot, t));
                }
                body.stack.push_back(stack);
                v.op(pc, &op)?;
            }
            plan.functions.push_back(body);
        }
    }
    Ok(plan)
}

// action, index, low 64 bits, high 64 bits -> frame depth
fn event(f: &mut Function, hook: u32, action: i32, index: u32, value: I, keep: bool) {
    for i in [
        I::I32Const(action),
        I::I32Const(index as i32),
        value,
        I::I64ExtendI32U,
        I::I64Const(0),
        I::Call(hook),
    ] {
        f.instruction(&i);
    }
    if !keep {
        f.instruction(&I::Drop);
    }
}
fn value(f: &mut Function, hook: u32, action: i32, i: u32, ty: T, get: I) {
    f.instruction(&I::I32Const(action)).instruction(&I::I32Const(i as i32));
    match ty {
        T::I32 => {
            f.instruction(&get).instruction(&I::I64ExtendI32U);
        }
        T::F32 => {
            f.instruction(&get)
                .instruction(&I::I32ReinterpretF32)
                .instruction(&I::I64ExtendI32U);
        }
        T::I64 => {
            f.instruction(&get);
        }
        T::F64 => {
            f.instruction(&get).instruction(&I::I64ReinterpretF64);
        }
        T::V128 => {
            f.instruction(&get).instruction(&I::I64x2ExtractLane(0));
        }
        _ => {
            f.instruction(&I::I64Const(0));
        }
    }
    if ty == T::V128 {
        f.instruction(&get).instruction(&I::I64x2ExtractLane(1));
    } else {
        f.instruction(&I::I64Const(0));
    }
    f.instruction(&I::Call(hook)).instruction(&I::Drop);
}
impl Body {
    pub fn start(&self, hook: u32, globals: &[T]) -> Function {
        let depth = self.locals.len() as u32;
        let mut f = Function::new(
            self.declared
                .iter()
                .copied()
                .chain([(1, T::I32)])
                .chain(self.scratch.iter().copied())
                .collect::<Vec<_>>(),
        );
        event(&mut f, hook, 0, self.index, I::I32Const(depth as i32), true);
        f.instruction(&I::LocalSet(depth));
        let nparams = depth - self.declared.iter().map(|v| v.0).sum::<u32>();
        for i in 0..nparams {
            value(&mut f, hook, 1, i, self.locals[i as usize], I::LocalGet(i));
        }
        for (i, t) in globals.iter().enumerate() {
            value(&mut f, hook, 2, i as u32, *t, I::GlobalGet(i as u32));
        }
        f
    }
    pub fn before(&mut self, f: &mut Function, hook: u32, pc: u32, op: &Operator) {
        let stack = self.stack.pop_front().unwrap();
        // A regular instruction needs no snapshot when the debugger has
        // no reason to stop. Keep the caller when entering another frame.
        let call = matches!(
            op,
            Operator::Call { .. } | Operator::CallIndirect { .. } | Operator::CallRef { .. }
        );
        for (i, _) in &stack {
            f.instruction(&I::LocalSet(*i));
        }
        if !call {
            f.instruction(&I::I32Const(pc as i32))
                .instruction(&I::Call(hook + 1))
                .instruction(&I::If(wasm_encoder::BlockType::Empty));
        }
        event(f, hook, 3, pc, I::LocalGet(self.locals.len() as u32), false);
        for &(i, ty) in stack.iter().rev() {
            value(f, hook, 4, 0, ty, I::LocalGet(i));
        }
        event(f, hook, 5, pc, I::I32Const(0), false);
        if !call {
            f.instruction(&I::End);
        }
        for (i, _) in stack.into_iter().rev() {
            f.instruction(&I::LocalGet(i));
        }
        if matches!(
            op,
            Operator::ReturnCall { .. } | Operator::ReturnCallIndirect { .. } | Operator::ReturnCallRef { .. }
        ) {
            event(f, hook, 6, 0, I::I32Const(0), false);
        }
    }
    pub fn after(&self, f: &mut Function, hook: u32, globals: &[T], op: &Operator) {
        match *op {
            Operator::Call { .. } | Operator::CallIndirect { .. } | Operator::CallRef { .. } => {
                event(f, hook, 7, 0, I::LocalGet(self.locals.len() as u32), false)
            }
            Operator::LocalSet { local_index: i } | Operator::LocalTee { local_index: i } => {
                // A catch can bypass every normal return from a nested call.
                event(f, hook, 7, 0, I::LocalGet(self.locals.len() as u32), false);
                value(f, hook, 1, i, self.locals[i as usize], I::LocalGet(i));
            }
            Operator::GlobalSet { global_index: i } => value(f, hook, 2, i, globals[i as usize], I::GlobalGet(i)),
            _ => {}
        }
    }
}
