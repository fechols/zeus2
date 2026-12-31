//! Execute generated code against the independent scalar, vector and atomic
//! models. The test emitter also rejects unexpected runtime calls per operator.
use crate::{code::Cpu, *};
use ValType::*;
use wasm_encoder as enc;
use wasmparser::{BinaryReader, Operator, OperatorsReader};

macro_rules! inventory {
    ($( @$proposal:ident $op:ident $({ $($arg:ident: $argty:ty),* })? => $visit:ident ($($ann:tt)*))*) => {
        fn arity(op:&Operator<'_>)->usize {
            match op {
                $( Operator::$op $({$($arg:_),*})? => inventory!(@arity $($ann)*), )*
                _=>unreachable!()
            }
        }
        fn op_name(op:&Operator<'_>)->&'static str{
            match op{
                $(Operator::$op $({$($arg:_),*})? => stringify!($op),)*
                _=>unreachable!()
            }
        }
        const ALL:&[(&str,&str,&str,usize)]=&[$((stringify!($proposal),stringify!($op),stringify!($visit),inventory!(@arity $($ann)*)),)*];
    };
    (@arity arity $n:literal -> $r:literal)=>{$n};
    (@arity arity $kind:ident $n:literal -> $r:literal)=>{$n};
    (@arity $($other:tt)*)=>{usize::MAX};
}
wasmparser::for_each_operator!(inventory);

#[test]
fn supported_surface() {
    let mut n = 0;
    for &(proposal, name, ..) in ALL {
        match proposal {
            "mvp"
            | "simd"
            | "relaxed_simd"
            | "saturating_float_to_int"
            | "sign_extension"
            | "threads"
            | "bulk_memory"
            | "exceptions"
            | "reference_types" => n += usize::from(name != "TypedSelectMulti"),
            "gc"
            | "custom_descriptors"
            | "tail_call"
            | "function_references"
            | "memory_control"
            | "legacy_exceptions"
            | "shared_everything_threads"
            | "stack_switching"
            | "wide_arithmetic"
            | "acquire_release_atomics" => {}
            _ => panic!("classify proposal {proposal}"),
        }
    }
    assert_eq!(
        n, 527,
        "classify new operators and extend differential tests"
    );
}

fn engines() -> Vec<Engine> {
    let mut engines = vec![];
    for i in 0..4 {
        let mut e = Engine::new(Config {
            threads: 1,
            guard_pages: i != 1,
            debug: i == 3,
            metered: i == 3,
            ..Default::default()
        })
        .unwrap();
        if i == 1 {
            e.cpu = Cpu::default()
        }
        if i == 2 {
            e.cpu = Cpu {
                ssse3: e.cpu.ssse3,
                sse41: e.cpu.sse41,
                sse42: e.cpu.sse42,
                ..Cpu::default()
            }
        }
        engines.push(e)
    }
    engines
}

fn ty(t: ValType) -> enc::ValType {
    match t {
        I32 => enc::ValType::I32,
        I64 => enc::ValType::I64,
        F32 => enc::ValType::F32,
        F64 => enc::ValType::F64,
        V128 => enc::ValType::V128,
        _ => unreachable!(),
    }
}

// A loop with live locals exercises register allocation and spill/reload paths.
fn module(params: &[ValType], result: Option<ValType>, op: &[u8]) -> Vec<u8> {
    use enc::{BlockType, Instruction::*};
    let mut m = enc::Module::new();
    let mut types = enc::TypeSection::new();
    types
        .ty()
        .function(params.iter().copied().map(ty), result.map(ty));
    m.section(&types);
    m.section(enc::FunctionSection::new().function(0));
    m.section(enc::MemorySection::new().memory(enc::MemoryType {
        minimum: 1,
        maximum: Some(1),
        shared: true,
        memory64: false,
        page_size_log2: None,
    }));
    m.section(enc::ExportSection::new().export("x", enc::ExportKind::Func, 0));
    let mut f = enc::Function::new([]);
    f.instruction(&Loop(BlockType::Empty));
    for _ in 0..18 {
        f.instruction(&Nop);
    }
    f.instruction(&End);
    for (i, t) in params.iter().enumerate() {
        f.instruction(&LocalGet(i as u32));
        if i == 0 && *t == V128 {
            // Force a computed left operand in the scratch register.
            f.instruction(&V128Not).instruction(&V128Not);
        }
    }
    f.raw(op.iter().copied());
    f.instruction(&End);
    m.section(enc::CodeSection::new().function(&f));
    m.finish()
}

fn random(x: &mut u128) -> u128 {
    *x ^= *x << 23;
    *x ^= *x >> 17;
    *x ^= *x << 26;
    *x
}
fn cases() -> Vec<[u128; 3]> {
    let mut seed = 0xf00dfadeba5ecafe1234;
    let mut out = vec![];
    for a in [
        0,
        1,
        2,
        0x80000000,
        0x8000000000000000,
        u128::MAX,
        0x80808080808080808080808080808080,
        0x80008000800080008000800080008000,
        0x01010101010101010101010101010101,
    ] {
        for b in [0, 1, 31, 32, 63, 64, u128::MAX, a] {
            out.push([a, b, random(&mut seed)])
        }
    }
    for v in [
        0.,
        -0.,
        -0.9,
        -1.,
        0.5,
        -0.5,
        1.5,
        -2.5,
        2147483647.,
        2147483648.,
        -2147483648.75,
        -2147483649.,
        4294967296.,
        -9223372036854775808.,
        9223372036854775808.,
        18446744073709551616.,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
    ] {
        for a in [
            (v.to_bits() as u128) * 0x10000000000000001,
            ((v as f32).to_bits() as u128) * 0x1000000010000000100000001,
        ] {
            out.push([a, 0, 0]);
            out.push([a, random(&mut seed), a]);
        }
    }
    for _ in 0..100 {
        out.push([random(&mut seed), random(&mut seed), random(&mut seed)])
    }
    out
}
fn nan_equal(a: u128, b: u128, width: u32) -> bool {
    if a == b {
        return true;
    }
    if width == 0 {
        return false;
    }
    (0..128 / width).all(|i| {
        let x = a >> (width * i);
        let y = b >> (width * i);
        if width == 32 {
            x as u32 == y as u32
                || f32::from_bits(x as u32).is_nan() && f32::from_bits(y as u32).is_nan()
        } else {
            x as u64 == y as u64
                || f64::from_bits(x as u64).is_nan() && f64::from_bits(y as u64).is_nan()
        }
    })
}
fn args(tys: &[ValType], data: [u128; 3]) -> Vec<Value> {
    tys.iter()
        .zip(data)
        .map(|(&t, b)| Value::from_bits(t, b).unwrap())
        .collect()
}
fn result(i: &mut Instance<()>, args: &[Value]) -> Result<u128> {
    Ok(i.call_values("x", args)?.first().map_or(0, |v| v.bits()))
}
fn instantiate(e: &Engine, bytes: &[u8]) -> Instance<()> {
    let m = e
        .compile(bytes)
        .unwrap_or_else(|err| panic!("{bytes:x?}: {err:#}"));
    Linker::new().instantiate(&m, ()).unwrap()
}

#[test]
fn every_simd_operation() {
    let tests = cases();
    let engines = engines();
    let mem = SharedMemory::new(1, 1).unwrap();
    let mut count = 0;
    for k in 0u32..=0x113 {
        let mut bytes = vec![0xfd];
        enc::Encode::encode(&k, &mut bytes);
        let lane = match k {
            21..=23 | 84 | 88 => 15,
            24..=26 | 85 | 89 => 7,
            27 | 28 | 31 | 32 | 86 | 90 => 3,
            29 | 30 | 33 | 34 | 87 | 91 => 1,
            _ => 0,
        };
        let memory = k <= 11 || (84..=93).contains(&k);
        if memory {
            bytes.extend([0, 5])
        }
        if lane != 0 {
            bytes.push(lane)
        }
        let shuffle = [3, 31, 1, 23, 7, 29, 8, 0, 19, 13, 4, 5, 27, 18, 6, 6];
        if k == 12 {
            bytes.extend([0x5a; 16])
        }
        if k == 13 {
            bytes.extend(shuffle)
        }
        let mut reader = OperatorsReader::new(BinaryReader::new(&bytes, 0));
        let Ok(op) = reader.read() else { continue };
        count += 1;
        let mut params = vec![V128; arity(&op)];
        let st = matches!(k, 11 | 88..=91);
        let scalar = match k {
            18 | 29 | 30 => I64,
            19 | 31 | 32 => F32,
            20 | 33 | 34 => F64,
            _ => I32,
        };
        if memory {
            params[0] = I32
        }
        if matches!(k, 15..=20) {
            params[0] = scalar
        }
        if matches!(k,23|26|28|30|32|34|0x6b..=0x6d|0x8b..=0x8d|0xab..=0xad|0xcb..=0xcd) {
            params[1] = scalar
        }
        let r = if st {
            None
        } else if matches!(
            k,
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
        ) {
            Some(scalar)
        } else {
            Some(V128)
        };
        let wasm = module(&params, r, &bytes);
        let width = match k {
            0x5e | 0x67..=0x6a | 0xe3..=0xe9 | 0x105 | 0x106 | 0x10d | 0x10e => 32,
            0x5f | 0x74 | 0x75 | 0x7a | 0x94 | 0xef..=0xf5 | 0x107 | 0x108 | 0x10f | 0x110 => 64,
            _ => 0,
        };
        for (tier, engine) in engines.iter().enumerate() {
            let mut i = instantiate(engine, &wasm);
            for &input in &tests {
                let mut data = input;
                if memory {
                    i.memory().write(6, &input[0].to_le_bytes()).unwrap();
                    mem.write(6, &input[0].to_le_bytes()).unwrap();
                    data[0] = 1;
                }
                let a = args(&params, data);
                if k == 13 {
                    data[2] = u128::from_le_bytes(shuffle)
                }
                let expected = match k {
                    0 => input[0],
                    11 => input[1],
                    12 => u128::from_le_bytes([0x5a; 16]),
                    _ => {
                        let imm = if memory {
                            5 | ((lane as u64) << 56)
                        } else {
                            lane as u64
                        };
                        simd::eval(k, &mut data, imm, &mem).unwrap();
                        if st {
                            let mut buf = [0; 16];
                            mem.read(6, &mut buf).unwrap();
                            u128::from_le_bytes(buf)
                        } else {
                            data[0]
                        }
                    }
                };
                let mut actual = result(&mut i, &a).unwrap();
                if st {
                    let mut buf = [0; 16];
                    i.memory().read(6, &mut buf).unwrap();
                    actual = u128::from_le_bytes(buf)
                }
                assert!(
                    nan_equal(actual, expected, width),
                    "{op:?} tier {tier} {input:x?} got {actual:x}, expected {expected:x}"
                );
            }
            if memory {
                let n = match k {
                    0 | 11 => 16,
                    1..=6 | 93 => 8,
                    7..=10 => 1 << (k - 7),
                    92 => 4,
                    _ => 1 << (k & 3),
                };
                let mut a = args(&params, [0; 3]);
                a[0] = Value::I32(65536 - n - 5);
                result(&mut i, &a).unwrap();
                a[0] = Value::I32(65536 - n - 4);
                assert!(result(&mut i, &a).is_err(), "{op:?}");
            }
        }
    }
    assert_eq!(count, 256)
}

#[test]
fn scalar_edges() {
    let engines = engines();
    let inputs = cases();
    for k in 0x5bu8..=0xcc {
        if matches!(k,0x6a..=0x6c|0x71..=0x78|0x7c..=0x7e|0x83..=0x8a|0x92..=0x95|0xa0..=0xa3) {
            continue;
        }
        let bytes = if k >= 0xc5 {
            vec![0xfc, k - 0xc5]
        } else {
            vec![k]
        };
        let n = arity(
            &OperatorsReader::new(BinaryReader::new(&bytes, 0))
                .read()
                .unwrap(),
        );
        let ty = match k {
            0x5b..=0x60
            | 0x8b..=0x98
            | 0xa8
            | 0xa9
            | 0xae
            | 0xaf
            | 0xbb
            | 0xbc
            | 0xc5
            | 0xc6
            | 0xc9
            | 0xca => F32,
            0x61..=0x66
            | 0x99..=0xa6
            | 0xaa
            | 0xab
            | 0xb0
            | 0xb1
            | 0xb6
            | 0xbd
            | 0xc7
            | 0xc8
            | 0xcb
            | 0xcc => F64,
            0x79..=0x82 | 0xa7 | 0xb4 | 0xb5 | 0xb9 | 0xba | 0xbf | 0xc2..=0xc4 => I64,
            _ => I32,
        };
        let r = match k {
            0x79..=0x82 | 0xac..=0xb1 | 0xbd | 0xc2..=0xc4 | 0xc9..=0xcc => I64,
            0x8b..=0x98 | 0xb2..=0xb6 | 0xbe => F32,
            0x99..=0xa6 | 0xb7..=0xbb | 0xbf => F64,
            _ => I32,
        };
        let p = vec![ty; n];
        let wasm = module(&p, Some(r), &bytes);
        for (tier, engine) in engines.iter().enumerate() {
            let mut i = instantiate(engine, &wasm);
            for &input in &inputs {
                let mut data = input;
                let status = helpers::reference::number(k as u32, &mut data);
                let actual = result(&mut i, &args(&p, input));
                if status != 0 {
                    assert!(actual.is_err(), "0x{k:x} {input:x?} should trap");
                    continue;
                }
                let x = actual.unwrap();
                let width = match k {
                    0x8d..=0x97 | 0xb6 => 32,
                    0x9b..=0xa5 | 0xbb => 64,
                    _ => 0,
                };
                assert!(
                    nan_equal(x, data[0], width),
                    "op 0x{k:x} tier {tier}, {input:x?} got {x:x}, expected {:x}",
                    data[0]
                );
            }
        }
    }
}

#[test]
fn all_atomic_widths() {
    let engines = engines();
    let mem = SharedMemory::new(1, 1).unwrap();
    for k in 16..=78 {
        let op = (k - 16) / 7;
        let j = (k - 16) % 7;
        let ty = if matches!(j, 1 | 4..=6) { I64 } else { I32 };
        let bits = [2, 3, 0, 1, 0, 1, 2][j as usize];
        let mut p = vec![I32];
        if op > 0 {
            p.push(ty)
        }
        if op == 8 {
            p.push(ty)
        }
        let bytes = module(&p, (op != 1).then_some(ty), &[0xfe, k, bits, 3]);
        for e in &engines {
            let mut i = instantiate(e, &bytes);
            for addr in (8..16u64).step_by(1 << bits) {
                for &x in &[
                    0,
                    0xabababababababab,
                    0xffffffffffffffff,
                    0x0123456789abcdef,
                ] {
                    let y = 0x8000010203ff7788;
                    let mut buf = [0xab; 16];
                    i.memory().write(8, &buf).unwrap();
                    mem.write(8, &buf).unwrap();
                    let old = mem.atomic(k as u32, addr, x, y).unwrap();
                    let got = result(
                        &mut i,
                        &args(&p, [(addr - 3) as u128, x as u128, y as u128]),
                    )
                    .unwrap();
                    if op != 1 {
                        assert_eq!(got, old as u128, "atomic {k:x}")
                    }
                    let mut expected = [0; 16];
                    mem.read(8, &mut expected).unwrap();
                    i.memory().read(8, &mut buf).unwrap();
                    assert_eq!(buf, expected, "atomic {k:x}");
                }
            }
            if bits != 0 {
                assert!(result(&mut i, &args(&p, [0; 3])).is_err())
            }
            assert!(result(&mut i, &args(&p, [65533, 0, 0])).is_err());
        }
    }
}

#[test]
fn shuffle_preserves_pending_store_address() -> Result<()> {
    let bytes = wat::parse_str(
        r#"(module (memory 1)
        (func (export "x") (param i32 v128 v128) (result i32)
            local.get 0 i32.const 16 i32.add
            local.get 1 local.get 2
            i8x16.shuffle 16 17 2 3 20 21 22 23 8 9 10 11 28 29 14 15
            v128.store
            i32.const 32 i32.load))"#,
    )?;
    for engine in engines() {
        let mut i = instantiate(&engine, &bytes);
        let values = args(&[ValType::I32, ValType::V128, ValType::V128], [16, 0x11223344, 0x55667788]);
        assert_eq!(result(&mut i, &values)?, 0x11227788);
    }
    Ok(())
}

#[test]
fn grow_relocates_table_and_preserves_structural_calls() -> Result<()> {
    let bytes = wat::parse_str(
        r#"(module
        (type $a (func (param i32) (result i32)))
        (type $b (func (param i32) (result i32)))
        (func $f (type $a) local.get 0 i32.const 1 i32.add)
        (table 1 2048 funcref) (table 2 funcref)
        (elem $e func $f)
        (func (export "grow") (result i32)
            ref.null func i32.const 1023 table.grow 0 drop
            i32.const 1023 ref.func $f table.set 0
            i32.const 0 i32.const 0 i32.const 1 table.init 1 $e
            elem.drop $e
            i32.const 1 i32.const 0 i32.const 1 table.copy 0 1
            i32.const 2 i32.const 1 table.get 0 i32.const 1 table.fill 0
            table.size 0)
        (func (export "call") (param i32) (result i32)
            i32.const 41 local.get 0 call_indirect (type $b))
        (func (export "bounds") (param i32) local.get 0 table.get 0 drop)
    )"#,
    )?;
    for e in engines() {
        let mut i = instantiate(&e, &bytes);
        assert_eq!(i.call::<_, u32>("grow", ())?, 1024);
        for x in [1u32, 2, 1023] {
            assert_eq!(i.call::<_, u32>("call", x)?, 42)
        }
        assert!(i.call::<_, u32>("call", 0u32).is_err());
        assert!(i.call::<_, ()>("bounds", 1024u32).is_err());
        assert!(i.call::<_, u32>("grow", ()).is_err());
    }
    Ok(())
}

#[test]
fn bulk_alignment_overlap_and_sentinels() -> Result<()> {
    let memory = SharedMemory::new(1, 1)?;
    let original = std::array::from_fn::<_, 288, _>(|n| n as u8);
    let mut actual = [0; 288];
    for from in (0..16).chain(144..152) {
        for to in (0..16).chain(144..152) {
            for n in [0, 1, 7, 8, 9, 15, 16, 17, 24, 31, 32, 33, 63, 64, 65, 87, 128] {
                memory.write(0, &original)?;
                let mut expected = original;
                memory.copy(to, from, n)?;
                expected.copy_within(from..from + n, to);
                memory.read(0, &mut actual)?;
                assert_eq!(actual, expected);
                memory.fill(to, 0xaa, n)?;
                expected[to..to + n].fill(0xaa);
                memory.read(0, &mut actual)?;
                assert_eq!(actual, expected);
            }
        }
    }
    memory.write(0, &original)?;
    for n in 64..72 {
        memory.copy(65536 - n, 7, n)?;
        memory.copy(144, 65536 - n, n)?;
        memory.read(144, &mut actual[..n])?;
        assert_eq!(actual[..n], original[7..7 + n]);
    }
    assert!(memory.copy(0, 65535, 2).is_err());
    assert!(memory.copy(0, 65536 - 64, 65).is_err());
    memory.read(0, &mut actual[..65])?;
    assert_eq!(actual[..65], original[..65]);
    memory.read(65536 - 64, &mut actual[..64])?;
    assert!(memory.copy(65536 - 64, 0, 65).is_err());
    assert!(memory.fill(65536 - 64, 0, 65).is_err());
    let mut tail = [0; 64];
    memory.read(65536 - 64, &mut tail)?;
    assert_eq!(tail, actual[..64]);
    Ok(())
}

#[test]
fn float_selection_bits() -> Result<()> {
    let bytes = wat::parse_str(
        r#"(module
            (func (export "eq") (param f64 f64 f64 f64) (result i64)
                local.get 2 local.get 3 local.get 0 local.get 1 f64.eq select
                i64.reinterpret_f64)
            (func (export "ne") (param f32 f32 f32) (result i32)
                f32.const -0.0 local.get 2 local.get 0 local.get 1 f32.ne select
                i32.reinterpret_f32)
            (func (export "mask") (param f64 f64 i32) (result i64)
                local.get 0 local.get 0 f64.add local.get 1 local.get 2 select
                i64.reinterpret_f64)
            (func (export "alias") (param f32 f32) (result i32)
                loop
                    local.get 0 local.get 1 local.get 0 local.get 1 f32.ne select local.set 1
                    local.get 1 i32.reinterpret_f32 return
                end unreachable))"#,
    )?;
    let nan = f64::from_bits(0x7ff8_0000_0000_0123);
    let single = f32::from_bits(0x7fc0_1234);
    for e in engines() {
        let mut i = instantiate(&e, &bytes);
        for (x, y) in [(0.0, -0.0), (3.0, 4.0), (nan, nan), (1.0, nan), (nan, 1.0)] {
            let expected = if x == y { nan } else { -0.0 };
            assert_eq!(i.call::<_, u64>("eq", (x, y, nan, -0.0f64))?, expected.to_bits());
            let (x, y) = (x as f32, y as f32);
            let expected = if x != y { -0.0 } else { single };
            assert_eq!(i.call::<_, u32>("ne", (x, y, single))?, expected.to_bits());
            let expected = if x != y { x } else { y };
            assert_eq!(i.call::<_, u32>("alias", (x, y))?, expected.to_bits());
        }
        for cond in [0u32, 1, 2, 1 << 31, u32::MAX] {
            let expected = if cond == 0 { nan } else { 6.0 };
            assert_eq!(i.call::<_, u64>("mask", (3.0f64, nan, cond))?, expected.to_bits());
        }
    }
    Ok(())
}

#[test]
fn scalar_and_bulk_instruction_selection() -> Result<()> {
    let wasm = wat::parse_str(
        r#"(module (memory 1 2 shared)
            (func (param i32 i32)
                local.get 0 local.get 1 i32.const 96 memory.copy
                local.get 0 i32.const 0 i32.const 160 memory.fill)
            (func (param f32 f32 f32 f32) (result f32)
                local.get 0 local.get 1 local.get 2 local.get 3 f32.ne select)
            (func (param i32) (result i32)
                local.get 0 i32.const 7 i32.div_u))"#,
    )?;
    // Compile only. These checks cover all four targets on every test host.
    for target in [Target::Aarch64Linux, Target::Aarch64Macos, Target::X64Windows, Target::X64Linux] {
        let mut e = Engine::new(Config { target, threads: 1, ..Default::default() })?;
        e.cpu = Cpu { avx: true, sse41: true, ..Cpu::default() };
        let module = e.compile(&wasm)?;
        let code = module.native_code();
        if target.is_aarch64() {
            let words = code.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes);
            for len in [96, 160] {
                assert!(words.clone().any(|w| w == 0xd280_0003 | (len << 5))); // mov x3,#len
            }
            assert!(words.clone().any(|w| w & 0xffe0_fc00 == 0x1e20_1c00)); // fcsel ...,ne
            assert!(words.clone().any(|w| w & 0xffe0_fc00 == 0x1ac0_0800)); // udiv
        } else {
            for len in [96, 160] {
                // mov r9d,#len on Windows and mov ecx,#len on Linux.
                let mov = [0x41, 0xb9, len, 0, 0, 0];
                let ins = &mov[usize::from(target == Target::X64Linux)..];
                assert!(code.windows(ins.len()).any(|w| w == ins));
            }
            assert!(code.windows(4).any(|w| w[0] == 0xc4 && w[1] & 31 == 3 && w[3] == 0x4a));
            assert!(code.windows(4).any(|w| w == [0x48, 15, 0xaf, 0xc1])); // imul rax,rcx
        }
    }
    Ok(())
}

#[test]
fn loop_instruction_selection() -> Result<()> {
    let bytes = wat::parse_str(
        r#"(module (func (param i32 i32 f32) (result i32 f32)
            loop
                local.get 0 i32.const 0x80808080 i32.and
                local.get 1 local.get 0 i32.mul i32.add local.set 0
                local.get 2 f32.const 0.2 f32.mul
                f32.const 0.2 f32.add local.set 2
                local.get 1 i32.const 1 i32.sub local.tee 1 br_if 0
            end
            local.get 0 local.get 2))"#,
    )?;
    for target in [Target::Aarch64Linux, Target::Aarch64Macos, Target::X64Windows] {
        let module = Engine::new(Config { target, threads: 1, ..Default::default() })?.compile(&bytes)?;
        let code = module.native_code();
        if target.is_aarch64() {
            let words = code.as_chunks::<4>().0.iter().copied().map(u32::from_le_bytes);
            // AND immediate and MADD with a real accumulator. Ignore register allocation.
            assert!(words.clone().any(|w| w & !0x3ff == 0x1201_c000));
            assert!(words.clone().any(|w| w & 0xffe0_8000 == 0x1b00_0000 && w >> 10 & 31 != 31));
            // One MOVK for the high half of 0.2f32 across both uses.
            assert_eq!(words.filter(|w| w & !31 == 0xf2a7_c980).count(), 1);
        } else {
            let bits = 0.2f32.to_le_bytes();
            assert_eq!(code.windows(4).filter(|w| *w == bits).count(), 1);
        }
    }
    Ok(())
}

// In the two loops below the accumulator is set just before call 0.
// A result produced in the local's register leaves local.set no code to emit.
fn writes_accumulator(bytes: &[u8], target: Target, local: u8) -> Result<bool> {
    let set = bytes
        .windows(4)
        .position(|w| w == [0x21, local, 0x10, 0])
        .unwrap() as u32;
    let e = Engine::build(Config {
        target,
        address_map: true,
        threads: 1,
        ..Default::default()
    })?;
    let m = e.compile(bytes)?;
    let mut sites = m.address_map().unwrap();
    let (start, _) = sites.find(|&(_, pc)| pc == Some(set)).unwrap();
    Ok(sites.next() == Some((start, Some(set + 2))))
}

#[test]
fn integer_registers_in_medium_loops() -> Result<()> {
    // Eight locals get more static references than the loop accumulator.
    let mut init = String::new();
    for i in 1..=8 {
        init.push_str(&format!("local.get {i} i32.const 1 i32.add local.set {i} ").repeat(2));
    }
    let body = |padding| {
        wat::parse_str(format!(
            r#"(module
                (func $scratch (local i32) loop i32.const 7 local.set 0 end)
                (func (export "run") (param i32) (result i32) (local i32 i32 i32 i32 i32 i32 i32 i32 i32)
                    {init} {}
                    loop
                        local.get 9 i32.const 3 i32.add local.set 9
                        call $scratch
                        local.get 0 i32.const 1 i32.sub local.tee 0 br_if 0
                    end
                    local.get 1 local.get 9 i32.add))"#,
            "nop ".repeat(padding)
        ))
    };
    for padding in [1100, 4100] {
        let bytes = body(padding)?;
        for target in [Target::X64Windows, Target::Aarch64Linux, Target::Aarch64Macos, Target::X64Linux] {
            let expected = target == Target::X64Windows && padding == 1100;
            assert_eq!(writes_accumulator(&bytes, target, 9)?, expected);
        }
        for engine in engines() {
            let mut i = instantiate(&engine, &bytes);
            assert_eq!(i.call::<_, i32>("run", 19)?, 59);
        }
    }
    Ok(())
}

#[test]
fn preserved_float_follows_the_loop() -> Result<()> {
    // Each cold local has more static references than the accumulator.
    // Two calls per iteration make a volatile register too expensive.
    let mut body = String::new();
    for i in 1..=10 {
        body.push_str(&format!(
            "local.get {i} f64.const {i} f64.add local.set {i} "
        ));
    }
    let mut sum = String::from("local.get 11 ");
    for i in 1..=10 {
        sum.push_str(&format!("local.get {i} local.get {i} f64.add f64.add "));
    }
    let locals = "(local f64)".repeat(11);
    let bytes = wat::parse_str(format!(
        r#"(module
            (func $scratch {locals} loop {body} end)
            (func (export "run") (param i32) (result f64) {locals}
                {body}
                loop
                    local.get 11 f64.const 2 f64.add local.set 11
                    call $scratch call $scratch
                    local.get 0 i32.const 1 i32.sub local.tee 0 br_if 0
                end
                {sum}))"#
    ))?;
    assert!(writes_accumulator(&bytes, Target::X64Windows, 11)?);
    assert!(!writes_accumulator(&bytes, Target::Aarch64Linux, 11)?);
    for engine in engines() {
        let mut i = instantiate(&engine, &bytes);
        assert_eq!(i.call::<_, f64>("run", 19)?, 148.0);
    }
    Ok(())
}

#[test]
fn loop_constants_survive_calls_and_keep_their_bits() -> Result<()> {
    let wasm = wat::parse_str(
        r#"(module
            (func $scratch (local i64 f64)
                loop
                    i64.const 912345678910 local.set 0 local.get 0 drop
                    f64.const 1.9 local.set 1 local.get 1 drop
                end)
            (func (export "run") (param i32 i64 f64) (result i64 f64)
                loop
                    local.get 1 i64.const 0x123456789abcdef i64.mul local.set 1
                    call $scratch
                    local.get 2 f64.const 0.2 f64.add local.set 2
                    local.get 0 i32.const 1 i32.sub local.tee 0 br_if 0
                end
                local.get 1 local.get 2)
            (func (export "bits") (param i32) (result i64)
                loop
                    call $scratch
                    f64.const nan:0x80000000000ab i64.reinterpret_f64
                    local.get 0 i64.extend_i32_u i64.xor return
                end unreachable))"#,
    )?;
    for engine in engines() {
        let mut i = instantiate(&engine, &wasm);
        let (a, b): (u64, f64) = i.call("run", (17u32, 11u64, -0.0f64))?;
        assert_eq!(a, 11u64.wrapping_mul(0x123456789abcdefu64.wrapping_pow(17)));
        assert_eq!(b.to_bits(), (0..17).fold(-0.0f64, |v, _| v + 0.2).to_bits());
        assert_eq!(i.call::<_, u64>("bits", 0u32)?, 0x7ff8_0000_0000_00ab);
    }
    Ok(())
}

#[test]
fn wrapping_products_and_operand_aliases() -> Result<()> {
    let bytes = wat::parse_str(
        r#"(module
            (func (export "run") (param i32 i32 i32) (result i32)
                loop
                    local.get 0 local.get 1 local.get 2 i32.mul i32.add local.set 2
                    local.get 1 local.get 2 local.get 2 i32.mul i32.sub return
                end unreachable)
            (func (export "wide") (param i64 i64) (result i64)
                local.get 1 local.get 0 i64.const 0x123456789 i64.mul i64.sub))"#,
    )?;
    for engine in engines() {
        let mut i = instantiate(&engine, &bytes);
        for x in [0u32, 17, 0x8000_0000, u32::MAX] {
            let y = x.wrapping_mul(123).wrapping_add(71);
            assert_eq!(i.call::<_, u32>("run", (71u32, x, 123u32))?, x.wrapping_sub(y.wrapping_mul(y)));
            let a = x as u64 * 0x100000001;
            assert_eq!(
                i.call::<_, u64>("wide", (a, 42u64))?,
                42u64.wrapping_sub(a.wrapping_mul(0x123456789))
            );
        }
    }
    Ok(())
}

#[test]
fn register_operands_and_shifted_addresses() -> Result<()> {
    // Five live integers across a call, including a byte store from the
    // fifth. Exercise both guarded and explicit addresses and a scaled
    // displacement above 4095. A failed store must leave the tail intact.
    let wasm = wat::parse_str(
        r#"(module (memory 1 1)
            (func $clobber (param i32) (result i32)
                local.get 0 i32.const 3 i32.mul)
            (func (export "run") (param i32 i32 i32 i32 i32) (result i32)
                loop
                    local.get 0 local.get 1 i32.const 34 i32.shl i32.add
                    local.get 2 local.get 3 i32.const 3 i32.shl i32.sub
                    i32.store offset=8200
                    local.get 0 local.get 4 i32.store8
                    local.get 0 local.get 1 i32.const 2 i32.shl i32.add
                    i32.load offset=8200 call $clobber
                    local.get 0 i32.load8_u i32.xor
                    local.get 2 local.get 3 i32.xor i32.add
                    return
                end unreachable)
            (func (export "bits") (param i64) (result i64)
                loop
                    local.get 0 i64.const 0xff000000000000ff i64.and
                    local.get 0 i64.const 0x00000000ffff0000 i64.or i64.xor
                    i64.const 0xabc000 i64.sub
                    return
                end unreachable)
            (func (export "store") (param i32)
                local.get 0 i32.const 0xfe i32.store8
                local.get 0 i32.const 0xabcd i32.store16 offset=1
                local.get 0 i64.const -17 i64.store offset=3
                local.get 0 i64.const 0x80000000 i64.store offset=11))"#,
    )?;
    for engine in engines() {
        let mut i = instantiate(&engine, &wasm);
        for x in [0u32, 1, 0xfedcba98, u32::MAX] {
            let got = i.call::<_, u32>("run", (7u32, 5u32, x, 123u32, 0x1234u32))?;
            assert_eq!(
                got,
                (x.wrapping_sub(123 * 8).wrapping_mul(3) ^ 0x34).wrapping_add(x ^ 123)
            );
            let y = x as u64 * 0x100000001;
            let want = (y & 0xff000000000000ff) ^ (y | 0xffff0000);
            assert_eq!(i.call::<_, u64>("bits", y)?, want.wrapping_sub(0xabc000));
        }
        i.call::<_, ()>("store", 65517u32)?;
        let mut tail = [0; 19];
        i.memory().read(65517, &mut tail)?;
        assert_eq!(&tail[..3], &[0xfe, 0xcd, 0xab]);
        assert_eq!(&tail[3..11], &(-17i64).to_le_bytes());
        assert_eq!(&tail[11..], &0x80000000u64.to_le_bytes());
        assert!(
            i.call::<_, ()>("run", (65535u32 - 8200, 0u32, 1u32, 2u32, 3u32))
                .is_err()
        );
        let mut after = [0; 19];
        i.memory().read(65517, &mut after)?;
        assert_eq!(after, tail);
    }
    Ok(())
}

#[test]
fn ten_vector_locals_across_a_call() -> Result<()> {
    // Windows has to save the high XMM registers in the callee. Linux
    // x64 has to spill the same registers in the caller. Make the callee
    // use all of them, with different values from the caller.
    let mut wat = String::from("(module");
    for (name, base) in [("inner", 100), ("outer", 1)] {
        wat.push_str(&format!("(func ${name} (export \"{name}\") (result i32)"));
        wat.push_str(&"(local v128)".repeat(10));
        wat.push_str(" loop ");
        for i in 0..10 {
            wat.push_str(&format!(
                "local.get {i} i32.const {} i32x4.splat i32x4.add local.set {i} ", base + i
            ));
        }
        if name == "outer" {
            wat.push_str("call $inner drop ");
        }
        wat.push_str("local.get 0 ");
        for i in 1..10 {
            wat.push_str(&format!("local.get {i} i32x4.add "));
        }
        wat.push_str("i32x4.extract_lane 3 return end unreachable)");
    }
    wat.push(')');
    let wasm = wat::parse_str(wat)?;
    for engine in engines() {
        let mut i = instantiate(&engine, &wasm);
        assert_eq!(i.call::<_, u32>("inner", ())?, 1045);
        for _ in 0..3 {
            assert_eq!(i.call::<_, u32>("outer", ())?, 55);
        }
    }
    Ok(())
}

#[test]
fn trapping_stores_preserve_the_entire_memory_tail() -> Result<()> {
    let wasm = wat::parse_str(
        r#"(module (memory 1 2)
            (func (export "half") (param i32)
                local.get 0 i32.const 0 i32.store16)
            (func (export "word") (param i32)
                local.get 0 i32.const 0 i32.store offset=17)
            (func (export "long") (param i32)
                local.get 0 i64.const 0 i64.store offset=300)
            (func (export "vector") (param i32)
                local.get 0 v128.const i32x4 0 0 0 0 v128.store)
            (func (export "lane") (param i32)
                local.get 0 v128.const i32x4 0 0 0 0 v128.store64_lane offset=32 1))"#,
    )?;
    for engine in engines() {
        let mut i = instantiate(&engine, &wasm);
        for end in [65536u32, 131072] {
            if end > 65536 {
                i.memory().grow(1).unwrap();
            }
            for (op, width, offset) in [
                ("half", 2, 0),
                ("word", 4, 17),
                ("long", 8, 300),
                ("vector", 16, 0),
                ("lane", 8, 32),
            ] {
                let tail = end as u64 - 16;
                i.memory().write(tail, &[0x5a; 16])?;
                for n in 1..width {
                    assert!(i.call::<_, ()>(op, end - n - offset).is_err());
                    let mut bytes = [0; 16];
                    i.memory().read(tail, &mut bytes)?;
                    assert_eq!(bytes, [0x5a; 16], "{op} changed bytes before trapping at {end} - {n}");
                }
                i.call::<_, ()>(op, end - width - offset)?;
                let mut bytes = [0; 16];
                i.memory().read(tail, &mut bytes)?;
                assert_eq!(&bytes[16 - width as usize..], vec![0; width as usize]);
            }
        }
    }
    Ok(())
}

#[test]
fn wasm32_vector_addressing_and_atomic_fence() -> Result<()> {
    let bytes = wat::parse_str(
        r#"(module (memory 1 2 shared)
        (func (export "load") (param i32) (result v128)
            local.get 0 v128.load8_splat offset=17)
        (func (export "store") (param i32 v128)
            local.get 0 local.get 1 v128.store16_lane offset=300 6)
        (func (export "overflow") (param i32) (result v128)
            local.get 0 v128.load32_zero offset=4294967295)
        (func (export "atomic") (param i32) (result i64)
            atomic.fence local.get 0 i64.atomic.load offset=8)
        (func (export "size") (result i32) memory.size)
    )"#,
    )?;
    for e in engines() {
        let mut i = instantiate(&e, &bytes);
        i.call::<_, ()>("store", (65234u32, 0xaabb_u128 << 96))?;
        assert_eq!(
            i.call::<_, u128>("load", 65518u32)?,
            u128::from_le_bytes([0xaa; 16])
        );
        assert_eq!(i.call::<_, u64>("atomic", 65520u32)?, 0xaabb << 48);
        for x in [65519u32, u32::MAX, u32::MAX - 16] {
            assert!(i.call::<_, u128>("load", x).is_err());
            assert!(i.call::<_, u128>("overflow", x).is_err());
        }
        assert!(i.call::<_, ()>("store", (65235u32, 0u128)).is_err());
        assert!(i.call::<_, u64>("atomic", u32::MAX - 7).is_err());
        assert_eq!(i.call::<_, u32>("size", ())?, 1);
        i.memory().grow(1).unwrap();
        assert_eq!(i.call::<_, u32>("size", ())?, 2);
    }
    Ok(())
}

#[test]
fn concurrent_atomic_contention() -> Result<()> {
    let bytes = wat::parse_str(
        r#"(module (import "env" "mem" (memory 1 1 shared))
        (func (export "run") (param i32)
            (loop $l
             i32.const 0 i32.const 1 i32.atomic.rmw.add drop
             i32.const 4 i32.const 1 i32.atomic.rmw16.add_u drop
             local.get 0 i32.const 1 i32.sub local.tee 0 br_if $l))
    )"#,
    )?;
    let shared = SharedMemory::new(1, 1)?;
    let mut workers = vec![];
    for e in engines() {
        let m = e.compile(&bytes)?;
        let mem = shared.clone();
        workers.push(std::thread::spawn(move || {
            let mut i = Linker::new().memory(mem).instantiate(&m, ()).unwrap();
            i.call::<_, ()>("run", 25_000u32).unwrap();
        }));
    }
    for t in workers {
        t.join().unwrap()
    }
    assert_eq!(shared.load32(0)?, 100_000);
    assert_eq!(shared.load32(4)?, 100_000 & 65535);
    Ok(())
}

// Compile a reachable example of each remaining operator on all three ABIs.
// The SIMD and RMW families are checked individually by the tests below.
#[test]
fn complete_core_lowering() -> Result<()> {
    use std::collections::BTreeSet;
    use wasmparser::{Parser, Payload};
    let mut wat = String::from(
        r#"(module
        (type $void (func))
        (import "test" "host" (func $host))
        (memory 1 2 shared) (table 4 8 funcref)
        (global $g (mut i32) (i32.const 0))
        (tag $tag)
        (elem $e func $host) (data $d "a")
        (func unreachable)
        (func throw $tag)
        (func (param exnref) local.get 0 throw_ref)
        (func (param i32 i64 f32 f64)
            loop nop end
            block local.get 0 br_if 0 br 0 end
            block local.get 0 br_table 0 0 end
            block try_table (catch $tag 0) call $host end end
            local.get 0 if nop else nop end
            i32.const 0 call_indirect (type $void)
            i32.const 0 local.tee 0 local.set 0
            local.get 0 global.set $g global.get $g drop
            local.get 0 local.get 0 local.get 0 select drop
            ref.func $host ref.null func local.get 0 select (result funcref) ref.is_null drop
            local.get 0 table.get 0 drop
            i32.const 0 ref.func $host table.set 0
            table.size 0 drop ref.null func i32.const 0 table.grow 0 drop
            i32.const 0 ref.null func i32.const 0 table.fill 0
            i32.const 0 i32.const 0 i32.const 0 table.copy
            i32.const 0 i32.const 0 i32.const 1 table.init $e elem.drop $e
            memory.size drop i32.const 0 memory.grow drop
            i32.const 0 i32.const 0 i32.const 1 memory.init $d data.drop $d
            i32.const 0 i32.const 0 i32.const 1 memory.copy
            i32.const 0 i32.const 0 i32.const 1 memory.fill
            i32.const 0 i32.const 0 memory.atomic.notify drop
            i32.const 0 i32.const 0 i64.const 0 memory.atomic.wait32 drop
            i32.const 0 i64.const 0 i64.const 0 memory.atomic.wait64 drop
            atomic.fence
            f32.const 0 drop f64.const 0 drop
    "#,
    );
    // Generate the simple numeric and memory instructions from the actual
    // parser's spelling and arity rather than duplicating opcode ranges.
    for &(proposal, _, visit, n) in ALL {
        let name = visit.trim_start_matches("visit_").replacen('_', ".", 1);
        if !matches!(
            proposal,
            "mvp" | "saturating_float_to_int" | "sign_extension"
        ) || !["i32.", "i64.", "f32.", "f64."]
            .iter()
            .any(|p| name.starts_with(p))
            || name.ends_with(".const")
        {
            continue;
        }
        let index = |s: &str| {
            ["i32", "i64", "f32", "f64"]
                .iter()
                .position(|t| s.starts_with(t))
                .unwrap()
        };
        if name.contains(".load") || name.contains(".store") {
            wat.push_str(" local.get 0");
            if name.contains(".store") {
                wat.push_str(&format!(" local.get {}", index(&name)))
            }
        } else {
            let src = name
                .split('_')
                .skip(1)
                .find(|s| matches!(*s, "i32" | "i64" | "f32" | "f64"))
                .unwrap_or(&name);
            assert!(n <= 2, "{name}");
            for _ in 0..n {
                wat.push_str(&format!(" local.get {}", index(src)))
            }
        }
        wat.push(' ');
        wat.push_str(&name);
        if !name.contains(".store") {
            wat.push_str(" drop")
        }
    }
    wat.push_str(" return))");
    let bytes = wat::parse_str(wat)?;
    let mut covered = BTreeSet::new();
    for p in Parser::new(0).parse_all(&bytes) {
        if let Payload::CodeSectionEntry(body) = p? {
            for op in body.get_operators_reader()? {
                covered.insert(op_name(&op?));
            }
        }
    }
    // 256 vector operations, 9 atomic groups of seven widths, and this module.
    assert_eq!(covered.len() + 256 + 63, 527);
    for target in [Target::Aarch64Linux, Target::Aarch64Macos, Target::X64Linux, Target::X64Windows] {
        for (debug, metered) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut e = Engine::new(Config {
                target,
                threads: 1,
                debug,
                metered,
                address_map: true,
                ..Default::default()
            })?;
            e.cpu = Cpu::default();
            e.compile(&bytes)?;
        }
    }
    Ok(())
}

#[test]
fn arithmetic_nan_and_zero_signs() -> Result<()> {
    let wasm = wat::parse_str(
        r#"(module
      (func (export "min") (param f32 f32)(result f32)
        local.get 0 local.get 1 f32.min)
      (func (export "max") (param f64 f64)(result f64)
        local.get 0 local.get 1 f64.max))"#,
    )?;
    for e in engines() {
        let mut i = instantiate(&e, &wasm);
        for (a, b) in [(0f32, -0f32), (-0f32, 0f32)] {
            assert_eq!(
                i.call::<_, f32>("min", (a, b))?.to_bits(),
                (-0f32).to_bits()
            );
            assert_eq!(i.call::<_, f64>("max", (a as f64, b as f64))?.to_bits(), 0);
        }
        assert_eq!(
            i.call::<_, f32>("min", (f32::NAN, 0f32))?.abs().to_bits(),
            f32::NAN.to_bits()
        );
        assert_eq!(
            i.call::<_, f64>("max", (0f64, f64::NAN))?.abs().to_bits(),
            f64::NAN.to_bits()
        );
    }
    Ok(())
}

// Inspect optional instruction encodings on machines that cannot execute them.
// Synthetic CPU flags are only used on the byte emitter, never on an instance.
#[test]
fn feature_selection() {
    use code::{Arg::Slot, Code};
    fn contains(bytes: &[u8], ins: &[u8]) -> bool {
        bytes.windows(ins.len()).any(|w| w == ins)
    }
    for target in [Target::X64Windows, Target::X64Linux] {
        for enabled in [false, true] {
            let mut code = Code::new(target);
            code.cpu = Cpu {
                ssse3: enabled,
                sse41: enabled,
                sse42: enabled,
                avx: enabled,
                avx2: enabled,
                avx512vl: enabled,
                avx512dq: enabled,
                bitalg: enabled,
                vbmi: enabled,
                ..Cpu::default()
            };
            for (id, expected) in [
                (0x62, &[0x62, 0xf2, 0x7d, 0x08, 0x54, 0xc0][..]), // vpopcntb
                (0xd5, &[0x62, 0xf2, 0xfd, 0x08, 0x40, 0xc1]),     // vpmullq
                (
                    0x52,
                    &[0x62, 0xf3, 0x75, 0x08, 0x25, 0x83, 32, 0, 0, 0, 0xe4],
                ), // vpternlogd
                (0xcc, &[0x62, 0xf1, 0xfd, 0x08, 0xe2, 0xc1]),     // vpsraq
                (0x10, &[0xc4, 0xe2, 0x79, 0x79, 0xc0]),           // vpbroadcastw
            ] {
                code.bytes.clear();
                code.simd(id, [Slot(0), Slot(1), Slot(2)], 0, 0, 0, 0);
                assert_eq!(contains(&code.bytes, expected), enabled, "{id:x}");
            }
            code.bytes.clear();
            code.general_shuffle(Slot(0), Slot(1), [26; 16], 0);
            assert_eq!(
                contains(&code.bytes, &[0x62, 0xf2, 0x6d, 8, 0x7d, 0xc1]),
                enabled
            );
        }
    }
}

/// `Config::canary` is only worth its name if it traps when a lowering
/// writes a register that is not its own. Here `nop` is made to do so,
/// one rule at a time.
#[test]
fn the_canary_finds_a_register_that_was_written() -> Result<()> {
    let wat = r#"(module (memory 1)
        (func (export "f") (param i32 i32 f64 f64) (result i32)
            local.get 0
            local.get 1
            i32.mul
            local.get 0
            i32.load offset=4
            nop
            i32.add
            local.get 2
            local.get 3
            f64.mul
            nop
            i32.trunc_sat_f64_s
            i32.add
            local.get 0
            i32.add
            local.get 0
            i32.add))"#;
    let bytes = wat::parse_str(wat)?;
    let run = |spoil: u8, canary: bool| {
        let mut e = Engine::new(Config { threads: 1, canary, ..Default::default() }).unwrap();
        e.cpu.spoil = spoil;
        let mut i = instantiate(&e, &bytes);
        i.call::<_, u32>("f", (8u32, 5u32, 1.5f64, 4.0f64))
    };
    assert_eq!(run(0, true)?, 8 * 5 + 6 + 16);
    let rules = if Target::host().is_aarch64() { 1..=4 } else { 1..=3 };
    for rule in rules {
        let found = match run(rule, true) {
            Err(e) => format!("{e:#}"),
            Ok(n) => panic!("rule {rule}: the canary let a written register pass, with {n}"),
        };
        assert!(found.contains("canary"), "rule {rule}: {found}");
        // (And without the canary nothing says so: the answer is just
        // wrong, or by luck right.)
        if std::env::var_os("ZAP_CANARY").is_none() {
            assert!(run(rule, false).is_ok(), "rule {rule}");
        }
    }
    Ok(())
}
