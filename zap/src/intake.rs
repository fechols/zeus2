//! The limits of a module. A module is not trusted: each limit is checked
//! before the allocation it bounds, in 64-bit arithmetic that cannot wrap,
//! and a module past one is refused with a message that says which.
use anyhow::{Result, ensure};
use wasmparser::Payload;

/// The limits of a module. Each is refused past, never clamped, but for a
/// table's and the memory's declared maximum, which only bound growth.
pub mod limits {
    /// The whole module (the cartridge format's own limit).
    pub const MODULE_BYTES: u64 = 1 << 30;
    pub const TYPES: u64 = 100_000;
    /// Imports of every kind together.
    pub const IMPORTS: u64 = 10_000;
    /// Functions the module defines, and with those it imports.
    pub const FUNCTIONS: u64 = 1_000_000;
    pub const EXPORTS: u64 = 100_000;
    pub const GLOBALS: u64 = 100_000;
    pub const TAGS: u64 = 10_000;
    pub const DATA_SEGMENTS: u64 = 100_000;
    pub const ELEMENT_SEGMENTS: u64 = 100_000;
    /// The entries of every element segment together: no more than the
    /// tables they could fill.
    pub const ELEMENT_ITEMS: u64 = TABLE_ENTRIES;
    pub const TABLES: u64 = 100;
    /// The entries of an instance's tables together, at first and after any
    /// growth: 64 MiB of them, taken from the memory's budget. A declared
    /// maximum past it is allowed and never reached.
    pub const TABLE_ENTRIES: u64 = 16 << 20;
    /// A function's parameters, or its results; a block's likewise.
    pub const PARAMETERS: u64 = 1_000;
    /// A function's locals, its parameters among them.
    pub const LOCALS: u64 = 50_000;
    /// A function's body: its locals' declarations and its instructions.
    pub const FUNCTION_BYTES: u64 = 4 << 20;
    /// Blocks, loops, ifs and try_tables open at once in a function.
    pub const NESTING: u64 = 65_536;
    /// The targets of one `br_table`, but for its default.
    pub const BR_TABLE: u64 = 65_536;
    /// The catch clauses of one `try_table`.
    pub const CATCHES: u64 = 10_000;
    /// The name section, which is read for traces.
    pub const NAME_SECTION_BYTES: u64 = 64 << 20;
    /// Any other custom section, none of which is read.
    pub const CUSTOM_SECTION_BYTES: u64 = 256 << 20;
    /// The native code of one function is at most `NATIVE_BASE` bytes and
    /// `NATIVE_PER_BYTE` for each byte of its body: a function that would
    /// take more (branches that each copy a thousand results) is refused
    /// while it is compiled, not after.
    pub const NATIVE_BASE: u64 = 64 << 10;
    pub const NATIVE_PER_BYTE: u64 = 256;
}
use limits::*;

fn within(what: &str, count: u64, most: u64) -> Result<()> {
    ensure!(
        count <= most,
        "the module has {count} {what}: a program has at most {most}"
    );
    Ok(())
}

/// The whole module's size, before anything is read of it.
pub(crate) fn module(wasm: &[u8]) -> Result<()> {
    ensure!(
        wasm.len() as u64 <= MODULE_BYTES,
        "the module is {} bytes: a program is at most {MODULE_BYTES}",
        wasm.len()
    );
    Ok(())
}

/// The running totals a module's sections add to.
#[derive(Default)]
pub(crate) struct Counts {
    imports: u64,
    functions: u64,
}

impl Counts {
    /// A section's count or size, from its header alone: before the
    /// validator or `Meta` reads the section and keeps anything of it.
    pub(crate) fn section(&mut self, p: &Payload<'_>) -> Result<()> {
        match p {
            Payload::TypeSection(r) => within("types", r.count().into(), TYPES),
            Payload::ImportSection(r) => {
                // (A compact group would have more imports than the
                // section's count says; such a section is not accepted.)
                self.imports = r.count().into();
                within("imports", self.imports, IMPORTS)
            }
            Payload::FunctionSection(r) => {
                self.functions = r.count().into();
                // (The imported ones are among the imports just counted.)
                within("functions", self.functions.saturating_add(self.imports), FUNCTIONS)
            }
            Payload::TableSection(r) => within("tables", r.count().into(), TABLES),
            Payload::TagSection(r) => within("tags", r.count().into(), TAGS),
            Payload::GlobalSection(r) => within("globals", r.count().into(), GLOBALS),
            Payload::ExportSection(r) => within("exports", r.count().into(), EXPORTS),
            Payload::ElementSection(r) => {
                within("element segments", r.count().into(), ELEMENT_SEGMENTS)
            }
            Payload::DataSection(r) => within("data segments", r.count().into(), DATA_SEGMENTS),
            Payload::DataCountSection { count, .. } => {
                within("data segments", (*count).into(), DATA_SEGMENTS)
            }
            Payload::CodeSectionStart { count, .. } => {
                within("function bodies", (*count).into(), FUNCTIONS)
            }
            Payload::CodeSectionEntry(body) => {
                let r = body.range();
                let bytes = r.end.saturating_sub(r.start);
                ensure!(
                    bytes <= FUNCTION_BYTES,
                    "a function's body is {bytes} bytes: a function is at most {FUNCTION_BYTES}"
                );
                Ok(())
            }
            Payload::CustomSection(c) => {
                let bytes = c.data().len() as u64;
                let (what, most) = if c.name() == "name" {
                    ("name section", NAME_SECTION_BYTES)
                } else {
                    ("custom section", CUSTOM_SECTION_BYTES)
                };
                ensure!(
                    bytes <= most,
                    "the module's {what} {:?} is {bytes} bytes: one is at most {most}",
                    c.name()
                );
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

/// A function's locals, counted from their declarations before the
/// validator makes room for them.
pub(crate) fn locals(body: &wasmparser::FunctionBody<'_>, parameters: usize) -> Result<()> {
    let mut total = parameters as u64;
    for group in body.get_locals_reader()? {
        let (count, _) = group?;
        total = total.saturating_add(count.into());
        ensure!(
            total <= LOCALS,
            "a function has more than {LOCALS} locals"
        );
    }
    Ok(())
}

/// A function type's parameters and results.
pub(crate) fn signature(ty: &wasmparser::FuncType) -> Result<()> {
    ensure!(
        ty.params().len() as u64 <= PARAMETERS && ty.results().len() as u64 <= PARAMETERS,
        "a function type has more than {PARAMETERS} parameters or results"
    );
    Ok(())
}

/// The native code a function of `body` bytes may come to.
pub(crate) fn native(body: usize) -> u64 {
    NATIVE_BASE.saturating_add((body as u64).saturating_mul(NATIVE_PER_BYTE))
}
