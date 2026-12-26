//! Cartridge workloads. Check the same code with register caching and with
//! every WebAssembly instruction interruptible by the lockstep scheduler.
use zap::*;

fn build(wat: &str, metered: bool) -> Result<Instance<()>> {
    let engine = Engine::new(Config {
        metered,
        threads: 2,
        ..Default::default()
    })?;
    Linker::new().instantiate(&engine.compile(&wat::parse_str(wat)?)?, ())
}

fn floats(xs: [f32; 4]) -> u128 {
    u128::from_le_bytes(xs.map(f32::to_le_bytes).as_flattened().try_into().unwrap())
}
fn doubles(xs: [f64; 2]) -> u128 {
    u128::from_le_bytes(xs.map(f64::to_le_bytes).as_flattened().try_into().unwrap())
}
fn bytes(n: i8) -> u128 {
    u128::from_le_bytes([n as u8; 16])
}

#[test]
fn transform_vertices_and_mix_audio() -> Result<()> {
    let wat = r#"(module (memory 1)
        (func (export "project") (param $p i32) (param $n i32) (param $scale v128) (param $offset v128)
            (local $v v128)
            loop
                local.get $p v128.load local.set $v
                local.get $p local.get $v local.get $scale f32x4.mul
                local.get $offset f32x4.add local.tee $v local.get $v
                i8x16.shuffle 8 9 10 11 4 5 6 7 0 1 2 3 12 13 14 15
                v128.store
                local.get $p i32.const 16 i32.add local.set $p
                local.get $n i32.const 1 i32.sub local.tee $n br_if 0
            end)
        (func (export "mix") (param v128 v128) (result v128)
            local.get 0 local.get 1 i16x8.add_sat_s)
        (func (export "dot") (param v128 v128) (result v128)
            local.get 0 local.get 1 i32x4.dot_i16x8_s)
        (func (export "lane") (param i32 v128) (result v128)
            local.get 0 local.get 1 v128.load32_lane 3)
        (func (export "extend") (param v128) (result v128)
            local.get 0 i16x8.extend_high_i8x16_s i32x4.extend_low_i16x8_s)
    )"#;
    for metered in [false, true] {
        let mut i = build(wat, metered)?;
        let buf = i.memory().clone();
        for j in 0..16 {
            buf.write(7 + 16 * j, &floats([j as f32, -1., 0.5, 1.]).to_le_bytes())?;
        }
        i.call::<_, ()>(
            "project",
            (7, 16, floats([2., 3., 4., 1.]), floats([1., -1., 3., 0.])),
        )?;
        for j in 0..16 {
            let mut v = [0; 16];
            buf.read(7 + 16 * j, &mut v)?;
            assert_eq!(
                u128::from_le_bytes(v),
                floats([5., -4., 2. * j as f32 + 1., 1.])
            );
        }
        assert_eq!(
            i.call::<_, u128>("lane", (7, 0u128))?,
            floats([0., 0., 0., 5.])
        );
        assert!(i.call::<_, u128>("lane", (65533, 0u128)).is_err());
        assert_eq!(
            i.call::<_, u128>("mix", (bytes(0x60), bytes(0x60)))?,
            u128::MAX / 65535 * 32767
        );
        let twos = u128::MAX / 65535 * 2;
        assert_eq!(
            i.call::<_, u128>("dot", (twos, twos))?,
            u128::MAX / 0xffffffff * 8
        );
        assert_eq!(
            i.call::<_, u128>("extend", bytes(-2))?,
            u128::MAX - u128::MAX / 0xffffffff
        );
    }
    Ok(())
}

#[test]
fn relaxed_simd_all_twenty_operations() -> Result<()> {
    let x = floats([2., -2., 1., 3.]);
    let y = floats([1., 2., 3., 4.]);
    let a = doubles([1., -2.]);
    let b = doubles([2., 3.]);
    let ones = u128::MAX / 65535;
    let words = u128::MAX / 0xffffffff;
    let ops = [
        ("i8x16.relaxed_swizzle", 2, bytes(17), bytes(23), 0, 0),
        (
            "i32x4.relaxed_trunc_f32x4_s",
            1,
            x,
            0,
            0,
            0x0000_0003_0000_0001_ffff_fffe_0000_0002,
        ),
        (
            "i32x4.relaxed_trunc_f32x4_u",
            1,
            x,
            0,
            0,
            0x0000_0003_0000_0001_0000_0000_0000_0002,
        ),
        (
            "i32x4.relaxed_trunc_f64x2_s_zero",
            1,
            a,
            0,
            0,
            0xffff_fffe_0000_0001,
        ),
        ("i32x4.relaxed_trunc_f64x2_u_zero", 1, a, 0, 0, 1),
        ("f32x4.relaxed_madd", 3, x, y, x, floats([4., -6., 4., 15.])),
        (
            "f32x4.relaxed_nmadd",
            3,
            x,
            y,
            x,
            floats([0., 2., -2., -9.]),
        ),
        ("f64x2.relaxed_madd", 3, a, b, b, doubles([4., -3.])),
        ("f64x2.relaxed_nmadd", 3, a, b, b, doubles([0., 9.])),
        ("i8x16.relaxed_laneselect", 3, x, y, u128::MAX, x),
        ("i16x8.relaxed_laneselect", 3, x, y, 0, y),
        ("i32x4.relaxed_laneselect", 3, x, y, u128::MAX, x),
        ("i64x2.relaxed_laneselect", 3, x, y, 0, y),
        ("f32x4.relaxed_min", 2, x, y, 0, floats([1., -2., 1., 3.])),
        ("f32x4.relaxed_max", 2, x, y, 0, floats([2., 2., 3., 4.])),
        ("f64x2.relaxed_min", 2, a, b, 0, a),
        ("f64x2.relaxed_max", 2, a, b, 0, b),
        (
            "i16x8.relaxed_q15mulr_s",
            2,
            ones * 0x8000,
            ones * 0x8000,
            0,
            ones * 0x7fff,
        ),
        (
            "i16x8.relaxed_dot_i8x16_i7x16_s",
            2,
            bytes(-3),
            bytes(4),
            0,
            ones * 0xffe8,
        ),
        (
            "i32x4.relaxed_dot_i8x16_i7x16_add_s",
            3,
            bytes(-3),
            bytes(4),
            words * 50,
            words * 2,
        ),
    ];
    let mut w = String::from("(module");
    for (name, n, ..) in ops {
        let args = ["local.get 0", "local.get 1", "local.get 2"][..n].join(" ");
        w.push_str(&format!(
            r#"(func (export "{name}") (param v128 v128 v128) (result v128) {args} {name})"#
        ));
    }
    w.push(')');
    for meter in [false, true] {
        let mut i = build(&w, meter)?;
        for (op, _, x, y, z, expected) in ops {
            assert_eq!(i.call::<_, u128>(op, (x, y, z))?, expected, "{op}");
        }
    }
    Ok(())
}

#[test]
fn lockstep_preserves_data_but_normalizes_arithmetic_nans() -> Result<()> {
    let mut i = build(
        r#"(module
        (func (export "raw") (param f32) (result i32) local.get 0 f32.abs i32.reinterpret_f32)
        (func (export "add") (param f32) (result i32) local.get 0 f32.const 1 f32.add i32.reinterpret_f32)
        (func (export "div") (param v128) (result v128) local.get 0 local.get 0 f64x2.div)
    )"#,
        true,
    )?;
    let nan = f32::from_bits(0xffc01234);
    assert_eq!(i.call::<_, u32>("raw", nan)?, 0x7fc01234);
    assert_eq!(i.call::<_, u32>("add", nan)?, 0x7fc00000);
    assert_eq!(
        i.call::<_, u128>("div", doubles([1., 0.]))?,
        doubles([1., f64::NAN])
    );
    Ok(())
}

#[test]
fn guard_faults_match_explicit_checks_before_and_after_growth() -> Result<()> {
    let wasm = wat::parse_str(
        r#"(module (memory 1 2)
        (func $read (export "read") (param i32) (result i32)
            local.get 0 i32.load)
        (func (export "caller") (param i32) (result i32)
            local.get 0 call $read)
        (func (export "store") (param i32 v128) local.get 0 local.get 1 v128.store)
        (func (export "off") (param i32) (result i32) local.get 0 i32.load offset=65535)
        (func (export "big") (param i32) (result i32) local.get 0 i32.load offset=4294967295)
        (func (export "last") (param i32) (result v128) local.get 0 v128.load offset=67108848)
        (func (export "grow") (result i32) i32.const 1 memory.grow))"#,
    )?;
    let mut sizes = vec![];
    for guard_pages in [false, true] {
        let e = Engine::new(Config {
            guard_pages,
            threads: 2,
            address_map: true,
            ..Default::default()
        })?;
        let module = e.compile(&wasm)?;
        sizes.push(module.native_code().len());
        let mut i = Linker::new().instantiate(&module, ())?;
        for addr in [65533u32, 65536, u32::MAX] {
            let fault = i.call::<_, u32>("caller", addr).unwrap_err();
            assert!(
                fault
                    .root_cause()
                    .to_string()
                    .contains("memory out of bounds")
            );
            assert!(fault.to_string().contains("read"));
        }
        for op in ["off", "big"] {
            assert!(i.call::<_, u32>(op, u32::MAX).is_err());
        }
        assert!(i.call::<_, u128>("last", u32::MAX).is_err());
        i.call::<_, ()>("store", (65520, u128::from_le_bytes([0x12; 16])))?;
        assert!(i.call::<_, ()>("store", (65529, u128::MAX)).is_err());
        assert_eq!(i.call::<_, u32>("read", 65532)?, 0x12121212);
        assert_eq!(i.call::<_, u32>("grow", ())?, 1);
        i.call::<_, ()>("store", (65535, u128::from_le_bytes([0x12; 16])))?;
        assert_eq!(i.call::<_, u32>("off", 0)?, 0x12121212);
        assert_eq!(i.call::<_, u32>("read", 65536)?, 0x12121212);
    }
    assert!(
        sizes[1] < sizes[0],
        "expected shorter guarded native code: {sizes:?}"
    );
    Ok(())
}

#[test]
fn concurrent_faults_resume_in_the_right_vm() -> Result<()> {
    let e = Engine::new(Config {
        threads: 2,
        ..Default::default()
    })?;
    let m = e.compile(&wat::parse_str(
        r#"(module (memory 1)
        (func (export "f") (param i32) (result i32) local.get 0 i32.load8_u))"#,
    )?)?;
    std::thread::scope(|s| {
        for n in 1..=8u8 {
            let module = &m;
            s.spawn(move || {
                let mut i = Linker::new().instantiate(module, ()).unwrap();
                i.memory().write(0, &[n]).unwrap();
                for j in 0..50 {
                    assert!(i.call::<_, i32>("f", 65536 + j).is_err());
                    assert_eq!(i.call::<_, i32>("f", 0).unwrap(), n as i32);
                }
            });
        }
    });
    Ok(())
}
