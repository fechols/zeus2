//! What Zap refuses at the door, and what it keeps read-only.
//!
//! - The limits of a module (`zap::limits`): a module one past each.
//! - Modules shaped to make the compiler work without end: each is refused,
//!   or compiled within a bound of time.
//! - The tables generated code calls and checks through are read-only.
use std::time::{Duration, Instant};
use wasm_encoder as enc;
use zap::*;

fn engine() -> Engine {
    Engine::new(Config { threads: 2, ..Default::default() }).unwrap()
}
#[test]
fn cartridge_profile_is_distinct_from_test_engines() {
    let config = Config { threads: 1, ..Default::default() };
    for forbidden in [
        Config { unguarded: true, ..config.clone() },
        Config { guard_pages: false, ..config.clone() },
        Config { debug: true, ..config.clone() },
        Config { rom: true, ..config.clone() },
        Config { metered: true, ..config.clone() },
        Config { address_map: true, ..config.clone() },
    ] {
        assert!(Engine::for_cartridge(forbidden).is_err());
    }
    Engine::for_cartridge(config.clone()).unwrap();
    Engine::for_cartridge(Config { sparse: true, interruptible: true, ..config }).unwrap();
}

fn refused(wasm: &[u8]) -> String {
    match engine().compile(wasm) {
        Ok(_) => panic!("the module was accepted"),
        Err(e) => format!("{e:#}"),
    }
}
fn refused_text(wat: &str) -> String {
    refused(&wat::parse_str(wat).expect("the text of the test"))
}

/// A module of the sections given, in the order given.
fn sections(build: impl FnOnce(&mut enc::Module)) -> Vec<u8> {
    let mut m = enc::Module::new();
    build(&mut m);
    m.finish()
}
fn one_type(m: &mut enc::Module) {
    let mut types = enc::TypeSection::new();
    types.ty().function([], []);
    m.section(&types);
}
/// A module of one function of the locals and the body given.
fn function(locals: &[(u32, enc::ValType)], body: &[u8]) -> Vec<u8> {
    sections(|m| {
        one_type(m);
        m.section(enc::FunctionSection::new().function(0));
        let mut f = enc::Function::new(locals.iter().copied());
        f.raw(body.iter().copied());
        m.section(enc::CodeSection::new().function(&f));
    })
}

#[test]
fn a_module_one_past_each_limit_is_refused() {
    use enc::ValType::*;
    let over = |n: u64| n as u32 + 1;
    let mut cases: Vec<(&str, Vec<u8>)> = vec![];

    cases.push(("types", sections(|m| {
        let mut types = enc::TypeSection::new();
        for _ in 0..over(limits::TYPES) {
            types.ty().function([], []);
        }
        m.section(&types);
    })));
    cases.push(("imports", sections(|m| {
        one_type(m);
        let mut imports = enc::ImportSection::new();
        for i in 0..over(limits::IMPORTS) {
            imports.import("zeus", &i.to_string(), enc::EntityType::Function(0));
        }
        m.section(&imports);
    })));
    cases.push(("functions", sections(|m| {
        one_type(m);
        let mut functions = enc::FunctionSection::new();
        for _ in 0..over(limits::FUNCTIONS) {
            functions.function(0);
        }
        m.section(&functions);
    })));
    // (Imported functions count too.)
    cases.push(("functions", sections(|m| {
        one_type(m);
        let mut imports = enc::ImportSection::new();
        for i in 0..2u32 {
            imports.import("zeus", &i.to_string(), enc::EntityType::Function(0));
        }
        m.section(&imports);
        let mut functions = enc::FunctionSection::new();
        for _ in 0..limits::FUNCTIONS as u32 - 1 {
            functions.function(0);
        }
        m.section(&functions);
    })));
    cases.push(("tables", sections(|m| {
        let mut tables = enc::TableSection::new();
        for _ in 0..over(limits::TABLES) {
            tables.table(enc::TableType {
                element_type: enc::RefType::FUNCREF,
                minimum: 0,
                maximum: None,
                table64: false,
                shared: false,
            });
        }
        m.section(&tables);
    })));
    cases.push(("tags", sections(|m| {
        one_type(m);
        let mut tags = enc::TagSection::new();
        for _ in 0..over(limits::TAGS) {
            tags.tag(enc::TagType { kind: enc::TagKind::Exception, func_type_idx: 0 });
        }
        m.section(&tags);
    })));
    cases.push(("globals", sections(|m| {
        let mut globals = enc::GlobalSection::new();
        for _ in 0..over(limits::GLOBALS) {
            globals.global(
                enc::GlobalType { val_type: I32, mutable: false, shared: false },
                &enc::ConstExpr::i32_const(0),
            );
        }
        m.section(&globals);
    })));
    cases.push(("exports", sections(|m| {
        one_type(m);
        m.section(enc::FunctionSection::new().function(0));
        let mut exports = enc::ExportSection::new();
        for i in 0..over(limits::EXPORTS) {
            exports.export(&i.to_string(), enc::ExportKind::Func, 0);
        }
        m.section(&exports);
    })));
    cases.push(("element segments", sections(|m| {
        one_type(m);
        m.section(enc::FunctionSection::new().function(0));
        let mut elements = enc::ElementSection::new();
        for _ in 0..over(limits::ELEMENT_SEGMENTS) {
            elements.passive(enc::Elements::Functions(std::borrow::Cow::Borrowed(&[])));
        }
        m.section(&elements);
    })));
    cases.push(("data segments", sections(|m| {
        let mut data = enc::DataSection::new();
        for _ in 0..over(limits::DATA_SEGMENTS) {
            data.passive([]);
        }
        m.section(&enc::DataCountSection { count: over(limits::DATA_SEGMENTS) });
        m.section(&data);
    })));
    cases.push(("locals", function(&[(over(limits::LOCALS), I64)], &[0x0b])));
    // (The counts are added without wrapping.)
    cases.push(("locals", function(&[(u32::MAX, I64), (u32::MAX, I32), (2, F32)], &[0x0b])));
    cases.push(("function's body", {
        let mut body = vec![0x01; limits::FUNCTION_BYTES as usize];
        body.push(0x0b);
        function(&[], &body)
    }));
    cases.push(("nests more than", {
        let n = limits::NESTING as usize + 1;
        let mut body = [0x02, 0x40].repeat(n);
        body.extend(std::iter::repeat_n(0x0b, n + 1));
        function(&[], &body)
    }));
    cases.push(("br_table", {
        let n = limits::BR_TABLE as u32 + 1;
        let mut body = vec![0x41, 0x00, 0x0e];
        enc::Encode::encode(&n, &mut body);
        body.extend(std::iter::repeat_n(0x00, n as usize + 1));
        body.push(0x0b);
        function(&[], &body)
    }));
    cases.push(("param", sections(|m| {
        let mut types = enc::TypeSection::new();
        types.ty().function(std::iter::repeat_n(I32, limits::PARAMETERS as usize + 1), []);
        m.section(&types);
    })));
    cases.push(("name section", sections(|m| {
        m.section(&enc::CustomSection {
            name: "name".into(),
            data: vec![0; limits::NAME_SECTION_BYTES as usize + 1].into(),
        });
    })));
    cases.push(("custom section", sections(|m| {
        m.section(&enc::CustomSection {
            name: "anything".into(),
            data: vec![0; limits::CUSTOM_SECTION_BYTES as usize + 1].into(),
        });
    })));

    for (what, wasm) in &cases {
        let start = Instant::now();
        let message = refused(wasm);
        assert!(message.contains(what), "past the limit of {what}: {message}");
        assert!(start.elapsed() < Duration::from_secs(10), "{what} took {:?} to refuse", start.elapsed());
    }

    for (what, wat) in [
        ("tables start with", format!("(module (table {} funcref))", limits::TABLE_ENTRIES + 1)),
        (
            "tables start with",
            format!("(module (table {} funcref) (table 1 funcref))", limits::TABLE_ENTRIES),
        ),
        (
            "tables start with",
            format!("(module (table {} funcref))", u32::MAX),
        ),
    ] {
        let message = refused_text(&wat);
        assert!(message.contains(what), "{wat}: {message}");
    }

    // The whole module: looked at before anything is read of it.
    let message = refused(&vec![0; limits::MODULE_BYTES as usize + 1]);
    assert!(message.contains("the module is"), "{message}");
}

#[test]
fn a_module_at_its_limits_is_taken() -> Result<()> {
    use enc::ValType::*;
    // A declared maximum past the limit only bounds growth, which stops at
    // the limit (`tables_grow_within_one_limit_and_the_memorys_budget`).
    let wasm = wat::parse_str("(module (table 1 4000000000 funcref) (table 0 funcref))")?;
    Linker::<()>::new().instantiate(&engine().compile(&wasm)?, ())?;

    // As many locals as there may be, and a frame of them that runs.
    let mut wasm = sections(|m| {
        one_type(m);
        m.section(enc::FunctionSection::new().function(0));
        m.section(enc::ExportSection::new().export("f", enc::ExportKind::Func, 0));
        let f = {
            let mut f = enc::Function::new([(limits::LOCALS as u32, I64)]);
            f.raw([0x0b]);
            f
        };
        m.section(enc::CodeSection::new().function(&f));
    });
    Linker::<()>::new().instantiate(&engine().compile(&wasm)?, ())?.call::<_, ()>("f", ())?;

    // As many blocks one in another as there may be.
    let n = limits::NESTING as usize;
    let mut body = [0x02, 0x40].repeat(n);
    body.extend(std::iter::repeat_n(0x0b, n + 1));
    wasm = function(&[], &body);
    let start = Instant::now();
    engine().compile(&wasm)?;
    assert!(start.elapsed() < Duration::from_secs(10), "{:?}", start.elapsed());

    // A br_table of as many targets as one may have.
    let n = limits::BR_TABLE as u32;
    let mut body = vec![0x41, 0x00, 0x0e];
    enc::Encode::encode(&n, &mut body);
    body.extend(std::iter::repeat_n(0x00, n as usize + 1));
    body.push(0x0b);
    let start = Instant::now();
    engine().compile(&function(&[], &body))?;
    assert!(start.elapsed() < Duration::from_secs(10), "{:?}", start.elapsed());
    Ok(())
}

/// A thousand results, and branches that each copy them: four bytes of
/// WebAssembly to some sixteen thousand of native code. Without a bound a
/// function of 200 KB would be hundreds of megabytes.
fn copying_branches(branches: usize) -> Vec<u8> {
    let results = "i64 ".repeat(1000);
    let consts = "(i64.const 0) ".repeat(1000);
    let branch = "(br_if $out (i32.const 0)) ".repeat(branches);
    wat::parse_str(format!(
        "(module (func (result {results})
           (block $out (result {results})
             (i32.const 7) {consts} {branch} unreachable)))"
    ))
    .unwrap()
}

/// Every target of a br_table copying a thousand results to a block of its own.
fn copying_table(blocks: usize) -> Vec<u8> {
    let results = "i64 ".repeat(1000);
    let consts = "(i64.const 0) ".repeat(1000);
    let open = format!("(block (result {results}) ").repeat(blocks);
    let targets = (0..blocks).map(|d| d.to_string()).collect::<Vec<_>>().join(" ");
    let close = ") ".repeat(blocks);
    wat::parse_str(format!(
        "(module (func (result {results})
           {open} (i32.const 7) {consts} (i32.const 0) (br_table {targets} 0) {close}))"
    ))
    .unwrap()
}

#[test]
fn modules_shaped_to_exhaust_the_compiler_are_refused_or_compiled_within_a_bound() {
    let bound = Duration::from_secs(20);
    let timed = |what: &str, wasm: &[u8]| -> std::result::Result<Module, String> {
        let start = Instant::now();
        let result = engine().compile(wasm).map_err(|e| format!("{e:#}"));
        let took = start.elapsed();
        println!(
            "{what}: {} bytes of WebAssembly, {} in {took:?}",
            wasm.len(),
            match &result {
                Ok(m) => format!("{} bytes of native code", m.stats().code_bytes),
                Err(e) => format!("refused ({e})"),
            }
        );
        assert!(took < bound, "{what} took {took:?}");
        result
    };

    // Branches that copy: a few are a function like any other, many are refused.
    let few = timed("16 copying branches", &copying_branches(16)).expect("a function like any other");
    assert!(few.stats().code_bytes < 1 << 20);
    let e = timed("50,000 copying branches", &copying_branches(50_000)).err().expect("refused");
    assert!(e.contains("native code is past"), "{e}");
    let e = timed("a br_table of 4,000 copying targets", &copying_table(4_000)).err().expect("refused");
    assert!(e.contains("native code is past"), "{e}");
    timed("a br_table of 8 copying targets", &copying_table(8)).expect("a function like any other");

    // The longest function there may be, of the instruction that makes the
    // most native code of two bytes: a call with its frame's registers kept.
    let calls = (limits::FUNCTION_BYTES as usize - 64) / 2;
    let wasm = wat::parse_str(format!(
        "(module (func $f) (func (param i32) (local i32 i32 i32 i32) (loop {} (br_if 0 (local.get 0)))))",
        "(call $f) ".repeat(calls)
    ))
    .unwrap();
    // (With `ZAP_CANARY=1` every call is followed by the canary's marks,
    // and on AArch64 the loop's branch then no longer reaches its head:
    // the bound is of the code a player runs, not of the checked code.)
    let canary = std::env::var_os("ZAP_CANARY").is_some_and(|v| v == "1");
    match timed("a function of 2 million calls", &wasm) {
        Err(e) if canary && e.contains("out of range") => {}
        compiled => {
            let module = compiled.expect("within the bound of native code");
            assert!(canary || module.stats().code_bytes <= limits::NATIVE_BASE + wasm.len() as u64 * limits::NATIVE_PER_BYTE);
        }
    }

    // Many small functions.
    let wasm = sections(|m| {
        one_type(m);
        let mut functions = enc::FunctionSection::new();
        let mut code = enc::CodeSection::new();
        let mut f = enc::Function::new([]);
        f.raw([0x0b]);
        for _ in 0..200_000 {
            functions.function(0);
            code.function(&f);
        }
        m.section(&functions);
        m.section(&code);
    });
    timed("200,000 functions", &wasm).expect("compiled");

    // A function all of whose bytes open a block, and one of operands.
    let n = 60_000;
    let mut body = [0x03, 0x40].repeat(n);
    body.extend(std::iter::repeat_n(0x0b, n + 1));
    timed("60,000 loops one in another", &function(&[], &body)).expect("compiled");
    let mut body = [0x41, 0x00].repeat(1_000_000);
    body.extend(std::iter::repeat_n(0x1a, 1_000_000));
    body.push(0x0b);
    timed("a million operands", &function(&[], &body)).expect("compiled");
}

/// How the pages at `address` are protected: (readable, writable, executable).
#[cfg(windows)]
fn protection(address: usize) -> (bool, bool, bool) {
    use windows_sys::Win32::System::Memory::*;
    let mut info = unsafe { std::mem::zeroed::<MEMORY_BASIC_INFORMATION>() };
    let n = unsafe { VirtualQuery(address as *const _, &mut info, size_of::<MEMORY_BASIC_INFORMATION>()) };
    assert_ne!(n, 0);
    if info.State != MEM_COMMIT {
        return (false, false, false);
    }
    match info.Protect {
        PAGE_READONLY => (true, false, false),
        PAGE_READWRITE => (true, true, false),
        PAGE_EXECUTE_READ => (true, false, true),
        PAGE_EXECUTE_READWRITE => (true, true, true),
        PAGE_NOACCESS => (false, false, false),
        other => panic!("protection {other:#x}"),
    }
}
#[cfg(target_os = "macos")]
fn protection(address: usize) -> (bool, bool, bool) {
    unsafe extern "C" { fn zap_protection(address: usize) -> i32; }
    // SAFETY: query the current task's page permissions without dereferencing.
    let flags = unsafe { zap_protection(address) };
    (flags & 1 != 0, flags & 2 != 0, flags & 4 != 0)
}

#[cfg(target_os = "linux")]
fn protection(address: usize) -> (bool, bool, bool) {
    for line in std::fs::read_to_string("/proc/self/maps").unwrap().lines() {
        let (range, rest) = line.split_once(' ').unwrap();
        let (from, to) = range.split_once('-').unwrap();
        let (from, to) = (usize::from_str_radix(from, 16).unwrap(), usize::from_str_radix(to, 16).unwrap());
        if (from..to).contains(&address) {
            let p = rest.as_bytes();
            return (p[0] == b'r', p[1] == b'w', p[2] == b'x');
        }
    }
    (false, false, false)
}

#[test]
fn what_generated_code_calls_through_is_read_only() -> Result<()> {
    let wasm = wat::parse_str(
        r#"(module (type $t (func (result i32)))
          (import "zeus" "seven" (func $seven (result i32)))
          (table 2 funcref) (elem (i32.const 0) $seven $a)
          (func $a (result i32) call $seven)
          (func (export "call") (param i32) (result i32) local.get 0 call_indirect (type $t)))"#,
    )?;
    let module = engine().compile(&wasm)?;
    let mut linker = Linker::<()>::new();
    linker.func_wrap("zeus", "seven", |_, (): ()| Ok(7));
    let mut instance = linker.instantiate(&module, ())?;
    assert_eq!(instance.call::<_, i32>("call", 0)?, 7);
    assert_eq!(instance.call::<_, i32>("call", 1)?, 7);
    // The module's: the functions' addresses, their signatures, the code.
    // The instance's: the host functions its imports resolved to.
    let module_spans = module.sealed();
    assert!(module_spans.len() >= 3);
    let instance_spans = instance.sealed();
    assert_eq!(instance_spans.len(), 1);
    for (address, bytes) in module_spans.iter().chain(&instance_spans).copied() {
        assert!(bytes != 0 && address % 4096 == 0);
        for at in [address, address + bytes - 1] {
            let (read, write, _) = protection(at);
            assert!(read && !write, "{at:#x} of {address:#x}+{bytes:#x} is writable or unreadable");
        }
    }
    // Only the code is executable, and it is never writable.
    let code = module_spans[2].0;
    assert_eq!(protection(code), (true, false, true));
    for (address, _) in module_spans.iter().take(2).chain(&instance_spans).copied() {
        assert_eq!(protection(address), (true, false, false));
        // Each stands alone, with nothing accessible before it or after.
        assert_eq!(protection(address - 1), (false, false, false));
    }
    // It all still works once looked at, and after the instance moved.
    let mut moved = Box::new(instance);
    assert_eq!(moved.call::<_, i32>("call", 1)?, 7);
    Ok(())
}

#[test]
fn only_wasm32_addresses() -> Result<()> {
    for body in [
        "(memory i64 1)",
        "(table i64 0 funcref)",
        r#"(import "env" "memory" (memory i64 1 4 shared))"#,
    ] {
        let bytes = wat::parse_str(format!("(module {body})"))?;
        assert!(engine().compile(&bytes).is_err(), "{body}");
    }
    Ok(())
}
