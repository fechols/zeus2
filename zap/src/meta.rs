use anyhow::{Context, Result, bail, ensure};
use wasmparser::*;
type ElementSegment = (Option<(usize, u64)>, Vec<u32>);

#[derive(Default)]
pub(crate) struct Meta {
    pub names: std::collections::HashMap<u32, String>,
    pub types: Vec<FuncType>,
    // Equal function signatures can have different Wasm type indices.
    pub signatures: Vec<u32>,
    pub functions: Vec<u32>,
    pub imports: Vec<(String, String)>,
    pub memory: Option<MemoryType>,
    pub memory_name: Option<(String, String)>,
    pub globals: Vec<u128>,
    /// Which of them are v128, moved whole.
    pub vector_globals: Vec<bool>,
    pub tables: Vec<(TableType, u32)>,
    pub elements: Vec<ElementSegment>,
    pub data: Vec<(Option<u64>, Vec<u8>)>,
    pub start: Option<u32>,
    pub exports: Vec<(String, ExternalKind, u32)>,
    pub tags: Vec<u32>,
}
impl Meta {
    pub fn sig(&self, f: u32) -> &FuncType {
        &self.types[self.functions[f as usize] as usize]
    }
    pub fn read(&mut self, payload: Payload<'_>) -> Result<()> {
        match payload {
            Payload::CustomSection(c) if c.name() == "name" => {
                if let KnownCustom::Name(names) = c.as_known() {
                    for sub in names.flatten() {
                        if let Name::Function(map) = sub {
                            for entry in map.flatten() {
                                // (No more names than functions, whatever
                                // the section says.)
                                if self.names.len() as u64 >= crate::intake::limits::FUNCTIONS {
                                    break;
                                }
                                self.names.insert(entry.index, entry.name.into());
                            }
                        }
                    }
                }
            }
            Payload::TypeSection(r) => {
                for t in r.into_iter_err_on_gc_types() {
                    let t = t?;
                    crate::intake::signature(&t)?;
                    self.types.push(t)
                }
                let mut ids = std::collections::HashMap::new();
                self.signatures = self
                    .types
                    .iter()
                    .enumerate()
                    .map(|(i, t)| *ids.entry(t).or_insert(i as u32))
                    .collect();
            }
            Payload::ImportSection(r) => {
                for i in r.into_imports() {
                    let i = i?;
                    let name = (i.module.to_owned(), i.name.to_owned());
                    match i.ty {
                        TypeRef::Func(t) => {
                            self.imports.push(name);
                            self.functions.push(t)
                        }
                        TypeRef::Memory(m) => {
                            self.memory = Some(m);
                            self.memory_name = Some(name)
                        }
                        _ => bail!("unsupported import {}.{}", i.module, i.name),
                    }
                }
            }
            Payload::FunctionSection(r) => {
                self.functions.reserve(r.count() as usize);
                for f in r {
                    self.functions.push(f?)
                }
            }
            Payload::TableSection(r) => {
                for t in r {
                    let t = t?;
                    ensure!(
                        t.ty.element_type == RefType::FUNCREF,
                        "expected a funcref table"
                    );
                    // What its tables hold at first, together: an instance
                    // of a module past this could never be made.
                    let held: u64 = self.tables.iter().map(|(t, _)| t.initial).sum();
                    ensure!(
                        t.ty.initial <= crate::intake::limits::TABLE_ENTRIES.saturating_sub(held),
                        "the module's tables start with more than {} entries together",
                        crate::intake::limits::TABLE_ENTRIES
                    );
                    let init = match t.init {
                        TableInit::RefNull => 0,
                        TableInit::Expr(e) => self.expr(e)? as u32,
                    };
                    self.tables.push((t.ty, init));
                }
            }
            Payload::MemorySection(r) => {
                for m in r {
                    self.memory = Some(m?)
                }
            }
            Payload::TagSection(r) => {
                for t in r {
                    self.tags.push(t?.func_type_idx)
                }
            }
            Payload::GlobalSection(r) => {
                for g in r {
                    let g = g?;
                    let value = self.expr(g.init_expr)?;
                    self.globals.push(value);
                    self.vector_globals.push(g.ty.content_type == ValType::V128);
                }
            }
            Payload::ExportSection(r) => {
                for e in r {
                    let e = e?;
                    self.exports.push((e.name.to_owned(), e.kind, e.index));
                }
            }
            Payload::StartSection { func, .. } => self.start = Some(func),
            Payload::ElementSection(r) => {
                // Counted as the segments come: adding them all up again for
                // each of a hundred thousand is seconds of a cartridge's making.
                let mut held: u64 = self.elements.iter().map(|(_, r)| r.len() as u64).sum();
                for e in r {
                    let e = e?;
                    let offset = match e.kind {
                        ElementKind::Active {
                            table_index,
                            offset_expr,
                        } => Some((
                            table_index.unwrap_or(0) as usize,
                            self.expr(offset_expr)? as u64,
                        )),
                        ElementKind::Passive => None,
                        ElementKind::Declared => {
                            self.elements.push((None, vec![]));
                            continue;
                        }
                    };
                    let count = match &e.items {
                        ElementItems::Functions(r) => r.count(),
                        ElementItems::Expressions(_, r) => r.count(),
                    };
                    ensure!(
                        u64::from(count) <= crate::intake::limits::ELEMENT_ITEMS.saturating_sub(held),
                        "the module's element segments have more than {} entries together",
                        crate::intake::limits::ELEMENT_ITEMS
                    );
                    let mut refs = vec![];
                    match e.items {
                        ElementItems::Functions(r) => {
                            refs.reserve(r.count() as usize);
                            for f in r {
                                refs.push(f? + 1)
                            }
                        }
                        ElementItems::Expressions(ty, r) => {
                            ensure!(ty == RefType::FUNCREF, "expected function references");
                            for e in r {
                                refs.push(self.expr(e?)? as u32)
                            }
                        }
                    }
                    held += refs.len() as u64;
                    self.elements.push((offset, refs));
                }
            }
            Payload::DataSection(r) => {
                for d in r {
                    let d = d?;
                    let offset = match d.kind {
                        DataKind::Active { offset_expr, .. } => {
                            Some(self.expr(offset_expr)? as u64)
                        }
                        DataKind::Passive => None,
                    };
                    self.data.push((offset, d.data.to_vec()))
                }
            }
            Payload::Version {
                encoding: Encoding::Component,
                ..
            } => bail!("expected a core module"),
            _ => {}
        }
        if let Some(m) = self.memory {
            ensure!(!m.memory64, "Zeus 2 requires wasm32");
            let cap = 65536;
            ensure!(
                m.initial <= cap && m.maximum.unwrap_or(cap) <= cap,
                "memory exceeds Zeus limit of {} MB",
                cap / 16
            );
        }
        Ok(())
    }

    fn expr(&self, e: ConstExpr<'_>) -> Result<u128> {
        use Operator::*;
        let mut s: Vec<u128> = vec![];
        let mut r = e.get_operators_reader();
        loop {
            let op = r.read()?;
            let v = match op {
                End => break,
                I32Const { value } => value as u32 as u128,
                I64Const { value } => value as u64 as u128,
                F32Const { value } => value.bits() as u128,
                F64Const { value } => value.bits() as u128,
                V128Const { value } => value.i128() as u128,
                RefNull { .. } => 0,
                RefFunc { function_index } => function_index as u128 + 1,
                GlobalGet { global_index } => *self
                    .globals
                    .get(global_index as usize)
                    .context("missing global")?,
                _ => {
                    let b = s.pop().context("invalid constant")?;
                    let a = s.pop().context("invalid constant")?;
                    match op {
                        I32Add => a.wrapping_add(b) as u32 as u128,
                        I32Sub => a.wrapping_sub(b) as u32 as u128,
                        I32Mul => a.wrapping_mul(b) as u32 as u128,
                        I64Add => a.wrapping_add(b) as u64 as u128,
                        I64Sub => a.wrapping_sub(b) as u64 as u128,
                        I64Mul => a.wrapping_mul(b) as u64 as u128,
                        _ => bail!("unsupported constant {op:?}"),
                    }
                }
            };
            s.push(v);
        }
        s.pop().context("empty expression")
    }
}
