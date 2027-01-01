//! Validated cartridges cannot name the private imports. Remap all function
//! references, including start, element, and ref.func instructions. Convert
//! defined memory into a private import so even a start function can use it.
use anyhow::Result;
mod trace;
use std::convert::Infallible;
use wasm_encoder::{
    CodeSection, EntityType, Function, ImportSection, Instruction as I, MemorySection, Module,
    SectionId, TypeSection,
    ValType::{I32, I64},
    reencode::{self, Reencode},
};
use wasmparser::{Operator, Parser};
const PRIVATE: &str = "zeusRuntime";
const HELPERS: [&str; 6] = [
    "grow",
    "wait32",
    "wait64",
    "notify",
    "reserveTable",
    "finishTable",
];

type Error = reencode::Error<Infallible>;

struct Policy {
    offsets: Option<Vec<Vec<(u32, u32)>>>,
    debug: Option<trace::Plan>,
    imports: u32,
    types: u32,
    wide: bool,
    memory: zeus_cart::Memory,
    added: bool,
    tables64: Vec<bool>,
}
pub(super) fn prepare(
    bytes: &[u8],
    memory: zeus_cart::Memory,
    imports: u32,
    debug: bool,
    locations: Option<&mut crate::dev::profile::Locations>,
) -> Result<Vec<u8>> {
    let mut module = Module::new();
    let mut policy = Policy {
        offsets: locations.is_some().then(Vec::new),
        debug: debug.then(|| trace::plan(bytes)).transpose()?,
        imports,
        types: 0,
        wide: memory.wide,
        memory,
        added: false,
        tables64: tables64(bytes)?,
    };
    policy.parse_core_module(&mut module, Parser::new(0), bytes)?;
    let image = module.finish();
    if let (Some(locations), Some(maps)) = (locations, policy.offsets) {
        let mut names = std::collections::HashMap::new();
        let functions_count = imports as usize;
        let mut functions = vec![];
        for payload in Parser::new(0).parse_all(bytes) {
            use wasmparser::{KnownCustom, Name, Payload};
            match payload? {
                Payload::CustomSection(s) => {
                    if let KnownCustom::Name(section) = s.as_known() {
                        for name in section.flatten() {
                            if let Name::Function(map) = name {
                                for n in map.into_iter().flatten() {
                                    names.insert(n.index, n.name.to_owned());
                                }
                            }
                        }
                    }
                }
                Payload::CodeSectionEntry(body) => {
                    functions.push(body.range().start as u32);
                    locations
                        .first
                        .push(body.get_operators_reader()?.original_position() as u32);
                }
                _ => {}
            }
        }
        for (n, start) in functions.into_iter().enumerate() {
            let index = (functions_count + n) as u32;
            locations.names.push((
                start,
                names.remove(&index).unwrap_or_else(|| format!("function {index}")),
            ));
        }
        let mut maps = maps.into_iter();
        for payload in Parser::new(0).parse_all(&image) {
            if let wasmparser::Payload::CodeSectionEntry(body) = payload? {
                let start = body.range().start as u32;
                for (within, original) in maps.next().unwrap() {
                    locations.offsets.push((start + within, original));
                }
            }
        }
    }
    Ok(image)
}
/// Which of the module's tables have 64-bit indices. (A module imports no
/// table: the runtime refuses one.)
fn tables64(bytes: &[u8]) -> Result<Vec<bool>> {
    let mut tables = vec![];
    for payload in Parser::new(0).parse_all(bytes) {
        if let wasmparser::Payload::TableSection(section) = payload? {
            for table in section {
                tables.push(table?.ty.table64);
            }
        }
    }
    Ok(tables)
}

impl Policy {
    fn add(&mut self, out: &mut ImportSection) {
        for (i, name) in HELPERS.into_iter().enumerate() {
            out.import(PRIVATE, name, EntityType::Function(self.types + i as u32));
        }
        if self.debug.is_some() {
            out.import(PRIVATE, "trace", EntityType::Function(self.types + 6));
            out.import(PRIVATE, "needed", EntityType::Function(self.types + 7));
        }
        if !self.memory.imported {
            out.import(
                "env",
                "memory",
                EntityType::Memory(wasm_encoder::MemoryType {
                    minimum: self.memory.initial,
                    maximum: Some(self.memory.maximum),
                    shared: true,
                    memory64: self.wide,
                    page_size_log2: None,
                }),
            );
        }
        self.added = true;
    }
}
impl Reencode for Policy {
    type Error = Infallible;
    fn function_index(&mut self, i: u32) -> Result<u32, Error> {
        Ok(if i < self.imports {
            i
        } else {
            i + HELPERS.len() as u32 + 2 * u32::from(self.debug.is_some())
        })
    }
    fn memory_type(
        &mut self,
        mut ty: wasmparser::MemoryType,
    ) -> Result<wasm_encoder::MemoryType, Error> {
        ty.shared = true;
        ty.maximum = Some(self.memory.maximum);
        Ok(reencode::utils::memory_type(self, ty))
    }
    fn parse_memory_section(
        &mut self,
        _: &mut MemorySection,
        _: wasmparser::MemorySectionReader,
    ) -> Result<(), Error> {
        Ok(())
    }
    fn intersperse_section_hook(
        &mut self,
        m: &mut Module,
        after: Option<SectionId>,
        before: Option<SectionId>,
    ) -> Result<(), Error> {
        if !self.added && after == Some(SectionId::Type) && before != Some(SectionId::Import) {
            let mut imports = ImportSection::new();
            self.add(&mut imports);
            m.section(&imports);
        }
        Ok(())
    }
    fn parse_import_section(
        &mut self,
        out: &mut ImportSection,
        s: wasmparser::ImportSectionReader,
    ) -> Result<(), Error> {
        reencode::utils::parse_import_section(self, out, s)?;
        self.add(out);
        Ok(())
    }
    fn parse_type_section(
        &mut self,
        out: &mut TypeSection,
        section: wasmparser::TypeSectionReader,
    ) -> Result<(), Error> {
        reencode::utils::parse_type_section(self, out, section)?;
        self.types = out.len();
        let ptr = if self.wide { I64 } else { I32 };
        out.ty().function([ptr], [ptr]);
        out.ty().function([ptr, I32, I64, I64], [I32]);
        out.ty().function([ptr, I64, I64, I64], [I32]);
        out.ty().function([ptr, I32, I64], [I32]);
        out.ty().function([I32], [I32]);
        out.ty().function([I32], [I32]);

        if self.debug.is_some(){
            out.ty().function([I32,I32,I64,I64],[I32]);
            out.ty().function([I32],[I32]);
        }
        Ok(())
    }
    fn parse_function_body(
        &mut self,
        out: &mut CodeSection,
        body: wasmparser::FunctionBody,
    ) -> Result<(), Error> {
        let hook=self.imports+6;
        let mut trace=self.debug.as_mut().map(|p|p.functions.pop_front().unwrap());
        let mut f:Function=match &trace {
            Some(t)=>t.start(hook,&self.debug.as_ref().unwrap().globals),
            None=>self.new_function_with_parsed_locals(&body)?,
        };
        let mut map = Vec::new();
        let mut ops = body.get_operators_reader()?;
        while !ops.eof() {
            let (op, pc) = ops.read_with_offset()?;
            if let Some(t) = &mut trace {
                t.before(&mut f, hook, pc as u32, &op);
            }
            if self.offsets.is_some() {
                let pos = f.byte_len() as u32;
                if map.last().is_none_or(|&(i, o)| pos - i != pc as u32 - o) {
                    map.push((pos, pc as u32));
                }
            }
            let (offset, index) = match op {
                Operator::TableGrow { table } => {
                    // Keep the reference operand on the Wasm stack. Only
                    // the requested delta and native result go to the host.
                    // A table of 64-bit indices takes and gives i64, and the
                    // helpers i32. A delta past 32 bits is made the largest
                    // of 32, which the helper refuses as it does for a
                    // table of 32 (and no table of V8's grows by); the
                    // result is a size below 2^31, or -1, either way.
                    let wide = self.tables64.get(table as usize).copied().unwrap_or(false);
                    if wide {
                        f.instruction(&I::F64ConvertI64U);
                        f.instruction(&I::I32TruncSatF64U);
                    }
                    f.instruction(&I::Call(self.imports + 4));
                    if wide {
                        f.instruction(&I::I64ExtendI32U);
                    }
                    f.instruction(&I::TableGrow(table));
                    if wide {
                        f.instruction(&I::I32WrapI64);
                    }
                    f.instruction(&I::Call(self.imports + 5));
                    if wide {
                        f.instruction(&I::I64ExtendI32S);
                    }
                    continue;
                }
                Operator::MemoryGrow { .. } => {
                    f.instruction(&I::Call(self.imports));
                    continue;
                }
                Operator::MemoryAtomicWait32 { memarg } => (memarg.offset, 1),
                Operator::MemoryAtomicWait64 { memarg } => (memarg.offset, 2),
                Operator::MemoryAtomicNotify { memarg } => (memarg.offset, 3),
                other => {
                    if let Some(t) = &trace {
                        f.instruction(&self.instruction(other.clone())?);
                        t.after(&mut f, hook, &self.debug.as_ref().unwrap().globals, &other);
                    } else {
                        f.instruction(&self.instruction(other)?);
                    }
                    continue;
                }
            };
            f.instruction(&I::I64Const(offset as i64));
            f.instruction(&I::Call(self.imports + index));
        }
        if let Some(maps) = self.offsets.as_mut() {
            maps.push(map);
        }
        out.function(&f);
        Ok(())
    }
}
