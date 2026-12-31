use zap::*;
fn engine() -> Engine {
    Engine::new(Config {
        threads: 2,
        ..Default::default()
    })
    .unwrap()
}
fn instance(wat: &str) -> Result<Instance<()>> {
    Linker::new().instantiate(&engine().compile(&wat::parse_str(wat)?)?, ())
}

#[test]
fn integer_and_control() -> Result<()> {
    let mut i = instance(
        r#"(module
      (func (export "add") (param i32 i32) (result i32) local.get 0 local.get 1 i32.add)
      (func (export "count") (param i64) (result i64) (local i64)
        loop local.get 1 local.get 0 i64.add local.set 1
        local.get 0 i64.const 1 i64.sub local.tee 0 i64.const 0 i64.gt_s br_if 0 end
        local.get 1)
      (func $fib (export "fib") (param i64) (result i64)
        local.get 0 i64.const 2 i64.lt_u
        if (result i64) local.get 0
        else local.get 0 i64.const 1 i64.sub call $fib
             local.get 0 i64.const 2 i64.sub call $fib i64.add end)
      (func (export "trap") unreachable)
      (func (export "div") (param i32 i32) (result i32) local.get 0 local.get 1 i32.div_s)
      (func $deep (export "deep") call $deep))"#,
    )?;
    assert_eq!(i.call::<_, i32>("add", (42, -2))?, 40);
    assert_eq!(i.call::<_, i64>("count", 100i64)?, 5050);
    assert_eq!(i.call::<_, i64>("fib", 18i64)?, 2584);
    assert!(i.call::<_, ()>("trap", ()).is_err());
    assert!(i.call::<_, i32>("div", (1, 0)).is_err());
    assert!(i.call::<_, i32>("div", (i32::MIN, -1)).is_err());
    assert!(i.call::<_, ()>("deep", ()).is_err());
    Ok(())
}

#[test]
fn fp_simd_memory() -> Result<()> {
    let mut i = instance(
        r#"(module (memory 1 2)
      (func (export "math") (param f64 f64) (result f64) local.get 0 local.get 1 f64.mul f64.sqrt)
      (func (export "simd") (param v128 v128) (result v128) local.get 0 local.get 1 i32x4.add)
      (func (export "vector") (param i32 v128) (result v128)
        local.get 0 local.get 1 v128.store local.get 0 v128.load)
      (func (export "access") (param i32 i32) (result i32)
        local.get 0 local.get 1 i32.store offset=2 local.get 0 i32.load offset=2))"#,
    )?;
    assert_eq!(i.call::<_, f64>("math", (4f64, 16f64))?, 8.);
    assert_eq!(
        i.call::<_, u128>("simd", (1u128, u128::MAX))?,
        u128::MAX << 32
    );
    assert_eq!(i.call::<_, u128>("vector", (71, 19u128))?, 19);
    assert_eq!(i.call::<_, i32>("access", (65530, 123))?, 123);
    assert!(i.call::<_, i32>("access", (65531, 123)).is_err());
    Ok(())
}

#[test]
fn shared_instances_and_hosts() -> Result<()> {
    let wasm = wat::parse_str(
        r#"(module
      (import "env" "memory" (memory 1 4 shared))
      (import "zeus" "cpu" (func $cpu (result i32)))
      (global $id (mut i32) (i32.const 0))
      (func $init call $cpu global.set $id)
      (start $init)
      (func (export "who") (result i32) global.get $id)
      (func (export "add") (param i32) (result i32) local.get 0 i32.const 1 i32.atomic.rmw.add)
      (func (export "grow") (param i32) (result i32) local.get 0 memory.grow)
      (func (export "load") (param i32) (result i32) local.get 0 i32.load offset=1)
      (func (export "wait") (param i64) (result i32) i32.const 64 i32.const 0 local.get 0 memory.atomic.wait32)
      (func (export "wake") (result i32) i32.const 64 i32.const 1 memory.atomic.notify)
    )"#,
    )?;
    let module = engine().compile(&wasm)?;
    let memory = SharedMemory::new(1, 4)?;
    let mut l = Linker::<u32>::new();
    l.memory(memory.clone())
        .func_wrap("zeus", "cpu", |c, (): ()| Ok(*c.data));
    let mut a = l.instantiate(&module, 11)?;
    let mut b = l.instantiate(&module, 12)?;
    assert_eq!(a.call::<_, u32>("who", ())?, 11);
    assert_eq!(b.call::<_, u32>("who", ())?, 12);
    assert_eq!(a.call::<_, u32>("add", 0u32)?, 0);
    assert_eq!(b.call::<_, u32>("add", 0u32)?, 1);
    assert!(a.call::<_, u32>("add", 1u32).is_err());
    assert!(a.call::<_, u32>("load", u32::MAX).is_err());
    assert_eq!(a.call::<_, i32>("wait", 0i64)?, 2);
    let task = std::thread::spawn(move || -> Result<_> {
        let n = b.call::<_, i32>("wait", 2_000_000_000i64)?;
        let pages = b.call::<_, u32>("grow", 1u32)?;
        Ok((n, pages))
    });
    let start = std::time::Instant::now();
    while a.call::<_, u32>("wake", ())? == 0 {
        assert!(start.elapsed().as_secs() < 2);
        std::thread::yield_now()
    }
    let pages = a.call::<_, u32>("grow", 1u32)?;
    let (result, other) = task.join().unwrap()?;
    assert_eq!(result, 0);
    assert_eq!(pages + other, 3);
    assert_eq!(memory.len(), 3 * 65536);
    assert_eq!(a.call::<_, i32>("grow", 2u32)?, -1);
    Ok(())
}

#[test]
fn bulk_tables_and_exceptions() -> Result<()> {
    let mut i = instance(
        r#"(module
        (type $unary (func (param i32)(result i32)))
        (table 3 funcref)
        (memory 1)
        (data $text "abc")
        (tag $err (param i32))
        (func $inc (type $unary) local.get 0 i32.const 1 i32.add)
        (func $bad)
        (elem (i32.const 1) $inc $bad)
        (func (export "indirect") (param i32) (result i32)
          i32.const 10 local.get 0 call_indirect (type $unary))
        (func (export "copy") (result i32)
          i32.const 1 i32.const 0 i32.const 3 memory.init $text
          data.drop $text
          i32.const 2 i32.const 1 i32.const 3 memory.copy
          i32.const 4 i32.load8_u)
        (func $throw i32.const 88 throw $err)
        (func (export "catch") (result i32)
          (block $outer (result i32)
            (try_table (catch $err $outer)
              (block $inner (result exnref)
                (try_table (catch_all_ref $inner)
                  call $throw)
                unreachable)
              throw_ref)
            unreachable))
    )"#,
    )?;
    assert_eq!(i.call::<_, u32>("indirect", 1u32)?, 11);
    for bad in [0, 2, 3, u32::MAX] {
        assert!(i.call::<_, u32>("indirect", bad).is_err())
    }
    assert_eq!(i.call::<_, u32>("copy", ())?, 99);
    assert!(i.call::<_, u32>("copy", ()).is_err());
    assert_eq!(i.call::<_, u32>("catch", ())?, 88);
    Ok(())
}

#[test]
fn compilation_progress_determinism_and_validation() -> Result<()> {
    let mut large = String::from("(module ");
    for _ in 0..4200 {
        large.push_str("(func (result i32) i32.const 3)")
    }
    large.push_str("(func (export \"answer\") (result i32) call 0 call 4199 i32.add))");
    let wasm = wat::parse_str(&large)?;
    let e = engine();
    let mut reported = vec![];
    let direct = e.compile_with_progress(&wasm, |s| {
        reported.push(s.functions);
        true
    })?;
    assert_eq!(direct.stats().functions, 4201);
    assert_eq!(direct.stats().workers, 2);
    assert!(reported.windows(2).all(|w| w[0] < w[1]));
    assert_eq!(reported.last(), Some(&4201));
    assert!(e.compile_with_progress(&wasm, |_| false).is_err());
    let solo = Engine::new(Config {
        threads: 1,
        ..Default::default()
    })?;
    let other = solo.compile(&wasm)?;
    assert_eq!(direct.native_code(), other.native_code());
    let mut i = Linker::new().instantiate(&direct, ())?;
    assert_eq!(i.call::<_, i32>("answer", ())?, 6);
    assert!(e.compile(b"invalid").is_err());
    let invalid = wat::parse_str("(module (func i32.const 1))")?;
    assert!(e.compile(&invalid).is_err());
    for target in [Target::Aarch64Linux, Target::Aarch64Macos, Target::X64Linux, Target::X64Windows] {
        let cross = Engine::new(Config {
            threads: 1,
            target,
            ..Default::default()
        })?;
        let module = cross.compile(&wasm)?;
        assert_eq!(module.target(), target);
        if target != Target::host() {
            assert!(Linker::new().instantiate(&module, ()).is_err());
        }
    }
    Ok(())
}

#[test]
fn unsigned_word_constant_division() -> Result<()> {
    let mut divisors = vec![1, 2, 3, 7, 12, 31, 5461, 30704, 0x8000_0001, u32::MAX];
    for k in 2..32 {
        divisors.extend([(1 << k) - 1, 1 << k, (1 << k) + 1]);
    }
    divisors.sort_unstable();
    divisors.dedup();
    let mut wat = String::from("(module");
    for d in &divisors {
        wat += &format!(
            r#"(func (export "{d}") (param i32) (result i32 i32)
                loop
                    local.get 0 i32.const {d} i32.div_u
                    local.get 0 i32.const {d} i32.rem_u local.tee 0 return
                end unreachable)"#
        );
    }
    wat += r#"(func (export "zero") (param i32) (result i32)
                local.get 0 i32.const 0 i32.div_u))"#;
    let mut i = instance(&wat)?;
    assert!(i.call::<_, u32>("zero", 42u32).is_err());
    let mut seed = 1234u32;
    for d in divisors {
        let name = d.to_string();
        let last = u32::MAX / d * d;
        for n in [0, 1, d - 1, d, d.wrapping_add(1), last - 1, last, u32::MAX]
            .into_iter()
            .chain((0..32).map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                seed
            }))
        {
            assert_eq!(i.call::<_, (u32, u32)>(&name, n)?, (n / d, n % d), "{n} / {d}");
        }
    }
    Ok(())
}

#[test]
fn constant_divisors_and_frame_aliases() -> Result<()> {
    let ds = [
        1,
        2,
        3,
        5,
        7,
        31,
        40,
        96,
        0x1ffffffff,
        1 << 63,
        u64::MAX - 2,
        u64::MAX,
    ];
    let mut module = String::from("(module");
    for d in ds {
        module += &format!(
            r#"(func (export "{d}") (param i64) (result i64 i64)
            local.get 0 i64.const {d} i64.div_u local.get 0 i64.const {d} i64.rem_u)"#
        );
    }
    module += r#"(func (export "alias") (param i32 i32) (result i32 i32)
          local.get 0 local.get 1 local.set 0 local.get 0)
        (func (export "branch") (param i32) (result i32)
          block (result i32)
            block (result i32)
              i32.const 17 local.get 0 br_table 0 1 1
            end
            i32.const 1 i32.add
          end)
        (func (export "signed") (param i32) (result i32)
          local.get 0 i32.const 0 i32.lt_s if (result i32)
          i32.const 17 else i32.const 80 end)
        (func (export "float") (param f32 f32 i32) (result f32)
          (local f32)
          loop local.get 0 local.get 1 f32.mul f32.const 1 f32.add local.tee 0
          local.get 1 local.get 0 local.get 1 f32.gt select local.set 3
          local.get 2 i32.const 1 i32.sub local.tee 2 br_if 0 end local.get 3)
        (func (export "shuffle") (param v128 v128) (result v128)
          local.get 0 local.get 1 i8x16.shuffle 0 1 2 3 16 17 18 19 0 1 2 3 0 1 2 3)
    )"#;
    let mut i = instance(&module)?;
    for d in ds {
        let mut seed = 12345u64;
        for n in [0, 1, d - 1, d, d.wrapping_add(1), u64::MAX]
            .into_iter()
            .chain((0..30).map(|_| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                seed
            }))
        {
            assert_eq!(
                i.call::<_, (u64, u64)>(&d.to_string(), n)?,
                (n / d, n % d),
                "divisor {d} input {n}"
            );
        }
    }
    assert_eq!(i.call::<_, (i32, i32)>("alias", (10, 20))?, (10, 20));
    assert_eq!(i.call::<_, i32>("branch", 0)?, 18);
    assert_eq!(i.call::<_, i32>("branch", 3)?, 17);
    assert_eq!(i.call::<_, i32>("signed", -1)?, 17);
    assert_eq!(i.call::<_, i32>("signed", 1)?, 80);
    assert_eq!(i.call::<_, f32>("float", (2f32, 3f32, 3))?, 67.);
    assert_eq!(
        i.call::<_, u128>("shuffle", (1u128, 2u128))?,
        0x00000001000000010000000200000001
    );
    Ok(())
}

#[test]
fn bulk_arguments_and_values_live_across_calls() -> Result<()> {
    let mut i = instance(
        r#"(module (memory 1 1 shared)
          (func (export "run") (param i32 i32 i32) (result i32 i32)
            local.get 2 i32.const 11 i32.add
            local.get 1 i32.const 8 i32.add
            local.get 2 i32.const 1 i32.add
            i32.const 96 memory.fill
            local.get 0 i32.const 4 i32.add
            local.get 1 i32.const 8 i32.add
            local.get 2 i32.const 255 i32.and
            memory.copy
            local.get 0 i32.const 4 i32.add i32.load8_u))"#,
    )?;
    let mem = i.memory().clone();
    let mut got = [0; 128];
    for (to, from) in [(0, 256), (260, 256), (252, 256), (3, 12)] {
        mem.write(0, &[0; 512])?;
        assert_eq!(i.call::<_, (u32, u32)>("run", (to, from, 0x14cu32))?, (343, 0x4d));
        mem.read(to as u64 + 4, &mut got)?;
        assert_eq!(&got[..76], &[0x4d; 76]);
    }
    assert!(i.call::<_, (u32, u32)>("run", (65532, 256, 76)).is_err());
    assert!(i.call::<_, (u32, u32)>("run", (0, 65528, 76)).is_err());
    Ok(())
}

#[test]
fn mixed_width_atomics_and_overlaps() -> Result<()> {
    let mut i = instance(
        r#"(module (memory 1 2 shared)
      (func (export "copy") (param i32 i32 i32) local.get 0 local.get 1 local.get 2 memory.copy)
      (func (export "fill") (param i32 i32 i32) local.get 0 local.get 1 local.get 2 memory.fill)
      (func (export "cas") (param i32 i64 i64) (result i64)
        local.get 0 local.get 1 local.get 2 i64.atomic.rmw16.cmpxchg_u)
      (func (export "add") (param i32) (result i32) local.get 0 i32.const 1 i32.atomic.rmw8.add_u)
      (func (export "read") (result i64) i32.const 0 i64.atomic.load))"#,
    )?;
    let mem = i.memory().clone();
    mem.write(0, &[0x12, 0x34, 0x56, 0x78, 0x90, 0xAB, 0xCD, 0xFF])?;
    assert_eq!(
        i.call::<_, u64>("cas", (2, 0x12347856u64, 0x11111111u64))?,
        0x7856
    );
    assert_eq!(i.call::<_, u64>("cas", (2, 0x7856u64, 0x2222u64))?, 0x1111);
    assert_eq!(i.call::<_, u32>("add", 7)?, 255);
    assert_eq!(i.call::<_, u64>("read", ())?, 0x00cdab9011113412);
    assert!(i.call::<_, u64>("cas", (1, 0u64, 1u64)).is_err());
    let init: [u8; 128] = std::array::from_fn(|i| i as u8);
    let mut got = [0; 128];
    for from in 0..9usize {
        for to in 0..9usize {
            for n in [0, 1, 7, 8, 9, 33, 96] {
                let mut expected = init;
                mem.write(0, &init)?;
                expected.copy_within(from..from + n, to);
                i.call::<_, ()>("copy", (to as u32, from as u32, n as u32))?;
                mem.read(0, &mut got)?;
                assert_eq!(expected, got, "copy({to},{from},{n})");
            }
        }
    }
    i.call::<_, ()>("copy", (65536, 65536, 0))?;
    i.call::<_, ()>("fill", (65517, 0x14a, 19))?;
    mem.read(65517, &mut got[..19])?;
    assert_eq!(&got[..19], &[0x4a; 19]);
    assert!(i.call::<_, ()>("fill", (65517, 0, 20)).is_err());
    assert!(mem.read(u64::MAX, &mut got).is_err());
    Ok(())
}

#[test]
fn packed_integer_max_mul_and_shifts() -> Result<()> {
    let mut wat = String::from(
        r#"(module
        (func (export "max") (param v128 v128) (result v128)
          local.get 0 local.get 1 i16x8.max_u)
        (func (export "mul") (param v128 v128) (result v128)
          local.get 0 local.get 1 i32x4.mul)
        (func (export "chain") (param v128 v128) (result v128)
          local.get 0 local.get 1 i16x8.max_u local.tee 0
          i32.const 15 i32x4.shr_u local.get 0 i32x4.mul)
        (func (export "dynamic") (param v128 i32) (result v128)
          local.get 0 local.get 1 i32x4.shr_u)"#,
    );
    let counts = [0i32, 1, 8, 15, 21, 31, 32, 33, -1, i32::MIN];
    for n in counts {
        for op in ["shl", "shr_s", "shr_u"] {
            wat.push_str(&format!(
                r#"(func (export "{op}{n}") (param v128) (result v128)
                    local.get 0 i32.const {n} i32x4.{op})"#
            ));
        }
    }
    wat.push(')');
    let mut i = instance(&wat)?;
    let lanes = |f: &dyn Fn(u32) -> u32| {
        (0..128)
            .step_by(32)
            .fold(0u128, |v, j| v | (f(j) as u128) << j)
    };
    let mul = |a: u128, b: u128| lanes(&|j| ((a >> j) as u32).wrapping_mul((b >> j) as u32));
    for (a, b) in [
        (
            0x8000_0000_1234_ffff_fedc_ba98_ffff_ffffu128,
            0x7fff_ffff_8000_0000_0001_abcd_8765_4321u128,
        ),
        (u128::MAX, 0),
        (1, u128::MAX),
    ] {
        let max = (0..128).step_by(16).fold(0u128, |v, j| {
            v | (((a >> j) as u16).max((b >> j) as u16) as u128) << j
        });
        assert_eq!(i.call::<_, u128>("max", (a, b))?, max);
        assert_eq!(i.call::<_, u128>("mul", (a, b))?, mul(a, b));
        let shifted = lanes(&|j| ((max >> j) as u32) >> 15);
        assert_eq!(i.call::<_, u128>("chain", (a, b))?, mul(shifted, max));
        for n in counts {
            let s = n as u32 & 31;
            let right = lanes(&|j| ((a >> j) as u32) >> s);
            assert_eq!(i.call::<_, u128>(&format!("shr_u{n}"), a)?, right);
            assert_eq!(i.call::<_, u128>("dynamic", (a, n))?, right);
            assert_eq!(
                i.call::<_, u128>(&format!("shl{n}"), a)?,
                lanes(&|j| ((a >> j) as u32) << s)
            );
            assert_eq!(
                i.call::<_, u128>(&format!("shr_s{n}"), a)?,
                lanes(&|j| ((a >> j) as i32 >> s) as u32)
            );
        }
    }
    Ok(())
}

#[test]
fn floating_edges_and_register_lifetimes() -> Result<()> {
    let mut i = instance(
        r#"(module
      (func (export "select") (param f64 f64) (result f64)
         local.get 0 local.get 1 local.get 0 local.get 1 f64.le select)
      (func (export "min") (param f32 f32) (result f32) local.get 0 local.get 1 f32.min)
      (func (export "sat") (param f64) (result i64) local.get 0 i64.trunc_sat_f64_u)
      (func (export "trunc") (param f64) (result i64) local.get 0 i64.trunc_f64_u)
      (func (export "sx") (param i32) (result v128)
         local.get 0 i8x16.splat i16x8.extend_high_i8x16_s i32x4.extend_low_i16x8_u i64x2.extend_low_i32x4_u)
      (func (export "smear") (param i64) (result v128)
         local.get 0 i64x2.splat v128.const i64x2 0 0 i8x16.ne)
      (func (export "xor") (param i64 i64) (result i64)
         loop local.get 0 i64.const 13 i64.shl local.get 1 i64.xor local.set 0
         local.get 0 i64.const 7 i64.shr_u local.get 0 i64.xor local.set 0 end
         local.get 0)
      (func (export "aliases") (param i64 i64) (result i64 i64)
         loop (result i64 i64)
            local.get 0 local.get 0 local.get 1 i64.add local.tee 0
         end)
      (func (export "zero") (result i32) i32.const 0 i32.const 4 i32.lt_u))"#,
    )?;
    for (a, b) in [
        (1., 2.),
        (f64::NAN, 2.),
        (-0., 0.),
        (f64::INFINITY, 1.),
        (0., f64::NAN),
    ] {
        assert_eq!(
            i.call::<_, f64>("select", (a, b))?.to_bits(),
            (if a <= b { a } else { b }).to_bits()
        );
    }
    assert_eq!(i.call::<_, f32>("min", (0f32, -0f32))?.to_bits(), 1 << 31);
    assert_eq!(i.call::<_, u64>("sat", f64::NAN)?, 0);
    assert_eq!(i.call::<_, u64>("sat", f64::INFINITY)?, u64::MAX);
    assert!(i.call::<_, u64>("trunc", f64::INFINITY).is_err());
    assert_eq!(i.call::<_, u64>("trunc", -0.75f64)?, 0);
    assert_eq!(i.call::<_, u128>("sx", 0x80)?, 0xff80_0000_0000_0000_ff80);
    assert_eq!(i.call::<_, u128>("smear", 1u64)?, 0xff_0000_0000_0000_00ff);
    let x = 0x123456789abcdefu64;
    let y = (x << 13) ^ 789;
    assert_eq!(i.call::<_, u64>("xor", (x, 789u64))?, (y >> 7) ^ y);
    assert_eq!(
        i.call::<_, (i64, i64)>("aliases", (12i64, 20i64))?,
        (12, 32)
    );
    assert_eq!(i.call::<_, i32>("zero", ())?, 1);
    Ok(())
}

#[test]
fn large_frames_and_volatile_temporaries() -> Result<()> {
    // Exercise offsets outside the immediate range of an ARM load. Keep
    // multiple live floating point values across a call and a control edge.
    let locals = "i64 ".repeat(4300);
    let wasm = wat::parse_str(format!(
        r#"(module
          (func $mul (param f64 f64) (result f64) local.get 0 local.get 1 f64.mul)
          (func (export "large") (param i64) (result i64) (local {locals})
            local.get 0 local.set 4300 local.get 4300 i64.const 1 i64.add)
          (func (export "floats") (param f64 f64 f64 f64) (result f64)
            (local i32 f64 f64)
            i32.const 5 local.set 4
            loop
              local.get 0 local.get 1 f64.add
              local.get 2 local.get 3 f64.sub
              local.get 0 local.get 2 call $mul
              f64.add f64.mul local.set 5
              local.get 6 local.get 5 f64.add local.set 6
              local.get 4 i32.const 1 i32.sub local.tee 4 br_if 0
            end local.get 6)
          (func (export "local") (param f32 f32 f32) (result f32 f32)
            local.get 0 local.get 1 local.get 2 f32.mul local.tee 0)
        )"#
    ))?;
    let m = engine().compile(&wasm)?;
    let mut i = Linker::new().instantiate(&m, ())?;
    assert_eq!(i.call::<_, i64>("large", 42i64)?, 43);
    assert_eq!(i.call::<_, f64>("floats", (2., 3., 7., 11.))?, 250.);
    assert_eq!(
        i.call::<_, (f32, f32)>("local", (7f32, 3f32, 4f32))?,
        (7., 12.)
    );
    let small = Engine::new(Config {
        stack_bytes: 4096,
        threads: 1,
        ..Default::default()
    })?;
    let mut i = Linker::new().instantiate(&small.compile(&wasm)?, ())?;
    assert!(i.call::<_, i64>("large", 42i64).is_err());
    Ok(())
}

/// A program may throw without end: what is caught for good is dropped
/// (`exceptions.rs`). It stopped at its 1,048,576th throw.
#[test]
fn a_program_throws_and_catches_millions_of_times() -> Result<()> {
    let mut i = instance(
        r#"(module
        (tag $err (param i32))
        (func $throw (param i32) local.get 0 throw $err)
        ;; As a compiler makes a `catch`: the values, no reference.
        (func $caught (param i32) (result i32)
          (block $outer (result i32)
            (try_table (catch $err $outer) local.get 0 call $throw)
            unreachable))
        ;; As it makes a cleanup under a `catch`: a reference, thrown again.
        (func $cleaned (param i32) (result i32)
          (block $outer (result i32)
            (try_table (catch $err $outer)
              (block $inner (result exnref)
                (try_table (catch_all_ref $inner) local.get 0 call $throw)
                unreachable)
              throw_ref)
            unreachable))
        (func (export "many") (param $n i32) (result i32) (local $i i32) (local $sum i32)
          (loop $next
            (local.set $sum (i32.add (local.get $sum) (call $caught (local.get $i))))
            (local.set $sum (i32.add (local.get $sum) (call $cleaned (local.get $i))))
            (br_if $next (i32.lt_u (local.tee $i (i32.add (local.get $i) (i32.const 1))) (local.get $n))))
          local.get $sum)
        ;; A reference kept in a local while a great many others come and
        ;; go is still its own exception.
        (func (export "held") (param $n i32) (result i32) (local $i i32) (local $e exnref)
          (block $outer (result i32)
            (try_table (catch $err $outer)
              (block $inner (result exnref)
                (try_table (catch_all_ref $inner) i32.const 4242 call $throw)
                unreachable)
              local.set $e
              (loop $next
                (drop (call $caught (local.get $i)))
                (br_if $next (i32.lt_u (local.tee $i (i32.add (local.get $i) (i32.const 1))) (local.get $n))))
              local.get $e
              throw_ref)
            unreachable))
        (func (export "null") (local $e exnref) local.get $e throw_ref)
        (func (export "uncaught") (param i32) local.get 0 call $throw)
    )"#,
    )?;
    let n = 1_500_000u32;
    let sum = (0..n).fold(0u32, |s, i| s.wrapping_add(i).wrapping_add(i));
    assert_eq!(i.call::<_, u32>("many", n)?, sum);
    assert_eq!(i.call::<_, u32>("held", 100_000u32)?, 4242);
    assert!(i.call::<_, ()>("null", ()).is_err());
    // Calls that end with one uncaught, more than were ever kept.
    for n in 0..20_000u32 {
        assert!(i.call::<_, ()>("uncaught", n).is_err());
    }
    assert_eq!(i.call::<_, u32>("many", 10u32)?, 90);
    Ok(())
}

/// A function of a great many operands is compiled in time in proportion
/// to its size: each `local.set` looked through every operand not yet
/// written, which took minutes of a cartridge's start.
#[test]
fn a_function_of_many_operands_compiles_in_linear_time() -> Result<()> {
    let n = 200_000;
    let mut body = String::new();
    for _ in 0..n {
        body += "local.get 0 ";
    }
    for _ in 0..n {
        body += "local.get 0 local.set 1 ";
    }
    for _ in 0..n - 1 {
        body += "i32.add ";
    }
    let wat = format!("(module (func (export \"f\") (param i32) (result i32) (local i32) {body}))");
    let wasm = wat::parse_str(&wat)?;
    let start = std::time::Instant::now();
    let engine = Engine::new(Config { threads: 2, stack_bytes: 64 << 20, ..Default::default() })?;
    let mut i = Linker::new().instantiate(&engine.compile(&wasm)?, ())?;
    let took = start.elapsed();
    assert_eq!(i.call::<_, u32>("f", 3u32)?, 3 * n as u32);
    assert!(took.as_secs() < 5, "compiling took {took:?}");
    Ok(())
}

/// An instance's tables together have a limit, and are of its memory's
/// budget: a program with many tables grew each to the limit of one.
#[test]
fn tables_grow_within_one_limit_and_the_memorys_budget() -> Result<()> {
    let wasm = wat::parse_str(
        r#"(module
        (import "env" "memory" (memory 1 4 shared))
        (table $a 1 funcref) (table $b 1 funcref)
        (func (export "a") (param i32) (result i32) ref.null func local.get 0 table.grow $a)
        (func (export "b") (param i32) (result i32) ref.null func local.get 0 table.grow $b))"#,
    )?;
    let module = engine().compile(&wasm)?;
    // The limit: 16 M entries in all.
    let mut l = Linker::<()>::new();
    l.memory(SharedMemory::new(1, 4)?);
    let mut i = l.instantiate(&module, ())?;
    assert_eq!(i.call::<_, i32>("a", 12 << 20)?, 1);
    assert_eq!(i.call::<_, i32>("b", 12 << 20)?, -1);
    assert_eq!(i.call::<_, i32>("b", (4 << 20) - 2)?, 1);
    assert_eq!(i.call::<_, i32>("b", 1)?, -1);
    // The budget: 10 pages, one of them the memory's and one the tables'
    // as they start. 16384 entries are a page.
    let budget = Budget::new(10);
    let ty = MemoryType { memory64: false, shared: true, initial: 1, maximum: Some(4), page_size_log2: None };
    let mut l = Linker::<()>::new();
    l.memory(SharedMemory::for_type_within(ty, Some(budget.clone()))?);
    let mut i = l.instantiate(&module, ())?;
    assert_eq!(budget.left(), 8);
    assert_eq!(i.call::<_, i32>("a", 16384 * 4)?, 1);
    assert_eq!(budget.left(), 4);
    assert_eq!(i.call::<_, i32>("b", 16384 * 5)?, -1);
    assert_eq!(budget.left(), 4);
    assert_eq!(i.call::<_, i32>("b", 16384 * 5 - 2)?, 1);
    assert_eq!(budget.left(), 0);
    assert_eq!(i.call::<_, i32>("a", 1)?, -1);
    // Another instance has none left for its own; this one's go back with it.
    assert!(l.instantiate(&module, ()).is_err());
    drop(i);
    assert_eq!(budget.left(), 9);
    Ok(())
}

#[test]
fn defined_memory_and_tables_share_the_host_allowance() -> Result<()> {
    let wasm = wat::parse_str("(module (memory 1 8) (table 1 funcref))")?;
    let module = engine().compile(&wasm)?;
    let budget = Budget::new(4);
    let mut linker = Linker::<()>::new();
    linker.limit_defined_memory(3 * 65536, budget.clone());
    let instance = linker.instantiate(&module, ())?;
    assert_eq!(budget.left(), 2);
    assert!(budget.take(1)); // A shared GPU page.
    assert_eq!(instance.memory().grow(2), None);
    assert_eq!(instance.memory().grow(1), Some(1));
    budget.give(1);
    assert_eq!(instance.memory().grow(1), Some(2));
    assert_eq!(instance.memory().grow(1), None);
    drop(instance);
    assert_eq!(budget.left(), 4);
    Ok(())
}

/// Float comparisons that decide a branch or a `select`, float lanes of
/// vectors, float constants and sign operations, and `br_table` through
/// a table: each against what Rust computes.
#[test]
fn float_branches_selects_lanes_and_jump_tables() -> Result<()> {
    let ops = ["eq", "ne", "lt", "gt", "le", "ge"];
    let constants = [0.0f64, -0.0, 1.0, 0.5, -2.0, 31.0, 0.125, 0.1, 1e10, -1.9375];
    let tables = [1usize, 3, 4, 5, 300];
    let mut wat = String::from("(module (memory 1)\n");
    wat += r#"(data (i32.const 16) "\01\02\03\04\05\06\07\08\09\0a\0b\0c\0d\0e\0f\10")"#;
    for ty in ["f32", "f64"] {
        for op in ops {
            wat += &format!(
                r#"(func (export "{ty}{op}") (param {ty} {ty}) (result i32)
                  block local.get 0 local.get 1 {ty}.{op} br_if 0 i32.const 0 return end i32.const 1)
                (func (export "{ty}{op}n") (param {ty} {ty}) (result i32)
                  block local.get 0 local.get 1 {ty}.{op} i32.eqz br_if 0 i32.const 0 return end
                  i32.const 1)
                (func (export "{ty}{op}l") (param {ty} {ty} i32) (result i32) (local i32)
                  loop
                    block local.get 0 local.get 1 {ty}.{op} br_if 0
                      local.get 3 i32.const 1 i32.add local.set 3 end
                    block local.get 1 {ty}.const 1 {ty}.{op} i32.eqz br_if 0
                      local.get 3 i32.const 100 i32.add local.set 3 end
                    local.get 2 i32.const 1 i32.sub local.tee 2 br_if 0 end
                  local.get 3)
                (func (export "{ty}{op}s") (param {ty} {ty} {ty} {ty}) (result {ty})
                  local.get 2 local.get 3 local.get 0 local.get 1 {ty}.{op} select)
                (func (export "{ty}{op}z") (param {ty} {ty} {ty}) (result {ty})
                  local.get 2 {ty}.const 0 local.get 0 local.get 1 {ty}.{op} select)
                (func (export "{ty}{op}c") (param {ty} {ty} {ty}) (result {ty})
                  local.get 2 {ty}.const 3 local.get 0 local.get 1 {ty}.{op} select)
                (func (export "{ty}{op}m") (param {ty} {ty} {ty}) (result {ty})
                  local.get 0 local.get 1 local.get 0 local.get 1 {ty}.{op} select)
                (func (export "{ty}{op}ml") (param {ty} {ty} {ty} i32) (result {ty}) (local {ty})
                  loop
                    local.get 0 local.get 1 local.get 0 local.get 1 {ty}.{op} select local.set 4
                    local.get 3 i32.const 1 i32.sub local.tee 3 br_if 0 end
                  local.get 4)
                (func (export "{ty}{op}x") (param {ty} {ty} {ty}) (result {ty})
                  local.get 1 local.get 0 local.get 0 local.get 1 {ty}.{op} select)
                (func (export "{ty}{op}xl") (param {ty} {ty} {ty} i32) (result {ty}) (local {ty})
                  loop
                    local.get 1 local.get 0 local.get 0 local.get 1 {ty}.{op} select local.set 4
                    local.get 3 i32.const 1 i32.sub local.tee 3 br_if 0 end
                  local.get 4)
                (func (export "{ty}{op}mc") (param {ty} {ty} {ty}) (result {ty})
                  local.get 0 {ty}.const 1 local.get 0 {ty}.const 1 {ty}.{op} select)
                (func (export "{ty}{op}mcl") (param {ty} {ty} {ty} i32) (result {ty}) (local {ty})
                  loop
                    local.get 0 {ty}.const 1 local.get 0 {ty}.const 1 {ty}.{op} select local.set 4
                    local.get 3 i32.const 1 i32.sub local.tee 3 br_if 0 end
                  local.get 4)
                (func (export "{ty}{op}xc") (param {ty} {ty} {ty}) (result {ty})
                  {ty}.const 1 local.get 0 local.get 0 {ty}.const 1 {ty}.{op} select)
                (func (export "{ty}{op}xcl") (param {ty} {ty} {ty} i32) (result {ty}) (local {ty})
                  loop
                    {ty}.const 1 local.get 0 local.get 0 {ty}.const 1 {ty}.{op} select local.set 4
                    local.get 3 i32.const 1 i32.sub local.tee 3 br_if 0 end
                  local.get 4)
                (func (export "{ty}{op}o") (param {ty} {ty} {ty}) (result {ty})
                  {ty}.const 3 local.get 2 local.get 0 local.get 1 {ty}.{op} select)
                (func (export "{ty}{op}ol") (param {ty} {ty} {ty} i32) (result {ty}) (local {ty})
                  loop
                    {ty}.const 3 local.get 2 local.get 0 local.get 1 {ty}.{op} select local.set 4
                    local.get 3 i32.const 1 i32.sub local.tee 3 br_if 0 end
                  local.get 4)
                (func (export "{ty}{op}p") (param {ty} {ty} {ty}) (result {ty})
                  local.get 2 {ty}.const 3 local.get 0 local.get 1 {ty}.{op} select)
                (func (export "{ty}{op}pl") (param {ty} {ty} {ty} i32) (result {ty}) (local {ty})
                  loop
                    local.get 2 {ty}.const 3 local.get 0 local.get 1 {ty}.{op} select local.set 4
                    local.get 3 i32.const 1 i32.sub local.tee 3 br_if 0 end
                  local.get 4)
                (func (export "{ty}{op}sl") (param {ty} {ty} {ty} i32) (result {ty}) (local {ty} {ty})
                  loop
                    local.get 2 {ty}.const 0 local.get 0 local.get 1 {ty}.{op} select local.set 4
                    local.get 4 local.get 2 local.get 1 local.get 0 {ty}.{op} select local.set 5
                    local.get 3 i32.const 1 i32.sub local.tee 3 br_if 0 end
                  local.get 4 local.get 5 {ty}.add)
                "#
            );
        }
        for (i, c) in constants.iter().enumerate() {
            wat += &format!(
                r#"(func (export "{ty}k{i}") (param {ty}) (result {ty}) local.get 0 {ty}.const {c:?} {ty}.add)
                (func (export "{ty}r{i}") (result {ty}) {ty}.const {c:?})
                "#
            );
        }
        wat += &format!(
            r#"(func (export "{ty}abs") (param {ty}) (result {ty}) local.get 0 {ty}.abs)
            (func (export "{ty}neg") (param {ty}) (result {ty}) local.get 0 {ty}.neg)
            (func (export "{ty}cs") (param {ty} {ty}) (result {ty}) local.get 0 local.get 1 {ty}.copysign)
            (func (export "{ty}absl") (param {ty} i32) (result {ty}) (local {ty})
              loop local.get 0 {ty}.neg {ty}.abs local.get 2 {ty}.add {ty}.neg local.set 2
                local.get 1 i32.const 1 i32.sub local.tee 1 br_if 0 end local.get 2)
            "#
        );
    }
    for l in 0..4 {
        wat += &format!(
            r#"(func (export "x{l}") (param v128) (result f32) local.get 0 f32x4.extract_lane {l})
            (func (export "xl{l}") (param v128 i32) (result f32) (local f32)
              loop local.get 0 f32x4.extract_lane {l} local.get 2 f32.add local.set 2
                local.get 1 i32.const 1 i32.sub local.tee 1 br_if 0 end local.get 2)
            (func (export "xa{l}") (param v128 v128) (result f32)
              local.get 0 local.get 1 f32x4.add f32x4.extract_lane {l}
              local.get 0 f32x4.extract_lane {l} f32.sub)
            (func (export "r{l}") (param v128 f32) (result v128)
              local.get 0 local.get 1 f32x4.replace_lane {l})
            (func (export "rk{l}") (param v128) (result v128)
              local.get 0 f32.const 2.5 f32x4.replace_lane {l})
            (func (export "rm{l}") (param v128 f32) (result v128)
              local.get 0 local.get 1 local.get 1 f32.mul f32x4.replace_lane {l})
            "#
        );
    }
    for l in 0..2 {
        wat += &format!(
            r#"(func (export "y{l}") (param v128) (result f64) local.get 0 f64x2.extract_lane {l})
            (func (export "ya{l}") (param v128 v128) (result f64)
              local.get 0 local.get 1 f64x2.add f64x2.extract_lane {l}
              local.get 0 f64x2.extract_lane {l} f64.sub)
            (func (export "q{l}") (param v128 f64) (result v128)
              local.get 0 local.get 1 f64x2.replace_lane {l})
            (func (export "qm{l}") (param v128 f64) (result v128)
              local.get 0 local.get 1 local.get 1 f64.mul f64x2.replace_lane {l})
            "#
        );
    }
    wat += r#"(func (export "sp") (param f32) (result v128) local.get 0 f32x4.splat)
        (func (export "spm") (param f32) (result v128) local.get 0 local.get 0 f32.add f32x4.splat)
        (func (export "dp") (param f64) (result v128) local.get 0 f64x2.splat)
        (func (export "dpm") (param f64) (result v128) local.get 0 local.get 0 f64.add f64x2.splat)
        (func (export "st8") (param i32 i32) (result i32)
          local.get 0 i32.const 1 i32.add local.get 1 i32.store8
          local.get 0 i32.const 1 i32.add i32.load8_u
          local.get 0 i32.load8_u i32.const 8 i32.shl i32.or)
        (func (export "st8p") (param i32 i32) (result i32)
          local.get 0 local.get 1 i32.store8 local.get 0 i32.load8_u)
        (func (export "st8l") (param i32 i32 i32) (result i32)
          loop local.get 0 local.get 2 i32.add local.get 1 local.get 2 i32.add i32.store8
            local.get 2 i32.const 1 i32.sub local.tee 2 br_if 0 end
          local.get 0 i32.load offset=1)
        (func (export "f32p") (param f32 f32 i32) (result f32)
          local.get 0 local.get 1 local.get 2 select)
        (func (export "f32pc") (param f32 i32) (result f32)
          local.get 0 f32.const 3 local.get 1 select f32.const 0 local.get 0 local.get 1 select f32.add)
        (func (export "f32pl") (param f32 f32 i32 i32) (result f32) (local f32)
          loop
            local.get 0 local.get 1 f32.add local.get 4 local.get 3 local.get 2 i32.and select local.set 4
            local.get 4 local.get 1 local.get 3 i32.const 1 i32.and select local.set 0
            local.get 3 i32.const 1 i32.sub local.tee 3 br_if 0 end
          local.get 0 local.get 4 f32.add)
        (func (export "f64p") (param f64 f64 i32) (result f64)
          local.get 0 local.get 1 local.get 2 select)
        (func (export "f64pc") (param f64 i32) (result f64)
          local.get 0 f64.const 3 local.get 1 select f64.const 0 local.get 0 local.get 1 select f64.add)
        (func (export "f64pl") (param f64 f64 i32 i32) (result f64) (local f64)
          loop
            local.get 0 local.get 1 f64.add local.get 4 local.get 3 local.get 2 i32.and select local.set 4
            local.get 4 local.get 1 local.get 3 i32.const 1 i32.and select local.set 0
            local.get 3 i32.const 1 i32.sub local.tee 3 br_if 0 end
          local.get 0 local.get 4 f64.add)
        (func (export "i32eqpick") (param i32 i32 i32 i32) (result i32)
          local.get 2 local.get 3 local.get 0 local.get 1 i32.eq select)
        (func (export "i32eqpickc") (param i32 i32) (result i32) (local i32)
          loop
            local.get 0 i32.const 7 i32.add i32.const 0 local.get 0 local.get 1 i32.eq select local.set 2
            local.get 2 local.get 1 local.get 1 i32.const 5 i32.eq select local.set 2
            i32.const 0 br_if 0 end
          local.get 2)
        (func (export "i32nepick") (param i32 i32 i32 i32) (result i32)
          local.get 2 local.get 3 local.get 0 local.get 1 i32.ne select)
        (func (export "i32nepickc") (param i32 i32) (result i32) (local i32)
          loop
            local.get 0 i32.const 7 i32.add i32.const 0 local.get 0 local.get 1 i32.ne select local.set 2
            local.get 2 local.get 1 local.get 1 i32.const 5 i32.ne select local.set 2
            i32.const 0 br_if 0 end
          local.get 2)
        (func (export "i32lt_spick") (param i32 i32 i32 i32) (result i32)
          local.get 2 local.get 3 local.get 0 local.get 1 i32.lt_s select)
        (func (export "i32lt_spickc") (param i32 i32) (result i32) (local i32)
          loop
            local.get 0 i32.const 7 i32.add i32.const 0 local.get 0 local.get 1 i32.lt_s select local.set 2
            local.get 2 local.get 1 local.get 1 i32.const 5 i32.lt_s select local.set 2
            i32.const 0 br_if 0 end
          local.get 2)
        (func (export "i32lt_upick") (param i32 i32 i32 i32) (result i32)
          local.get 2 local.get 3 local.get 0 local.get 1 i32.lt_u select)
        (func (export "i32lt_upickc") (param i32 i32) (result i32) (local i32)
          loop
            local.get 0 i32.const 7 i32.add i32.const 0 local.get 0 local.get 1 i32.lt_u select local.set 2
            local.get 2 local.get 1 local.get 1 i32.const 5 i32.lt_u select local.set 2
            i32.const 0 br_if 0 end
          local.get 2)
        (func (export "i32gt_spick") (param i32 i32 i32 i32) (result i32)
          local.get 2 local.get 3 local.get 0 local.get 1 i32.gt_s select)
        (func (export "i32gt_spickc") (param i32 i32) (result i32) (local i32)
          loop
            local.get 0 i32.const 7 i32.add i32.const 0 local.get 0 local.get 1 i32.gt_s select local.set 2
            local.get 2 local.get 1 local.get 1 i32.const 5 i32.gt_s select local.set 2
            i32.const 0 br_if 0 end
          local.get 2)
        (func (export "i32gt_upick") (param i32 i32 i32 i32) (result i32)
          local.get 2 local.get 3 local.get 0 local.get 1 i32.gt_u select)
        (func (export "i32gt_upickc") (param i32 i32) (result i32) (local i32)
          loop
            local.get 0 i32.const 7 i32.add i32.const 0 local.get 0 local.get 1 i32.gt_u select local.set 2
            local.get 2 local.get 1 local.get 1 i32.const 5 i32.gt_u select local.set 2
            i32.const 0 br_if 0 end
          local.get 2)
        (func (export "i32le_spick") (param i32 i32 i32 i32) (result i32)
          local.get 2 local.get 3 local.get 0 local.get 1 i32.le_s select)
        (func (export "i32le_spickc") (param i32 i32) (result i32) (local i32)
          loop
            local.get 0 i32.const 7 i32.add i32.const 0 local.get 0 local.get 1 i32.le_s select local.set 2
            local.get 2 local.get 1 local.get 1 i32.const 5 i32.le_s select local.set 2
            i32.const 0 br_if 0 end
          local.get 2)
        (func (export "i32le_upick") (param i32 i32 i32 i32) (result i32)
          local.get 2 local.get 3 local.get 0 local.get 1 i32.le_u select)
        (func (export "i32le_upickc") (param i32 i32) (result i32) (local i32)
          loop
            local.get 0 i32.const 7 i32.add i32.const 0 local.get 0 local.get 1 i32.le_u select local.set 2
            local.get 2 local.get 1 local.get 1 i32.const 5 i32.le_u select local.set 2
            i32.const 0 br_if 0 end
          local.get 2)
        (func (export "i32ge_spick") (param i32 i32 i32 i32) (result i32)
          local.get 2 local.get 3 local.get 0 local.get 1 i32.ge_s select)
        (func (export "i32ge_spickc") (param i32 i32) (result i32) (local i32)
          loop
            local.get 0 i32.const 7 i32.add i32.const 0 local.get 0 local.get 1 i32.ge_s select local.set 2
            local.get 2 local.get 1 local.get 1 i32.const 5 i32.ge_s select local.set 2
            i32.const 0 br_if 0 end
          local.get 2)
        (func (export "i32ge_upick") (param i32 i32 i32 i32) (result i32)
          local.get 2 local.get 3 local.get 0 local.get 1 i32.ge_u select)
        (func (export "i32ge_upickc") (param i32 i32) (result i32) (local i32)
          loop
            local.get 0 i32.const 7 i32.add i32.const 0 local.get 0 local.get 1 i32.ge_u select local.set 2
            local.get 2 local.get 1 local.get 1 i32.const 5 i32.ge_u select local.set 2
            i32.const 0 br_if 0 end
          local.get 2)
        (func (export "i64eqpick") (param i64 i64 i64 i64) (result i64)
          local.get 2 local.get 3 local.get 0 local.get 1 i64.eq select)
        (func (export "i64eqpickc") (param i64 i64) (result i64) (local i64)
          loop
            local.get 0 i64.const 7 i64.add i64.const 0 local.get 0 local.get 1 i64.eq select local.set 2
            local.get 2 local.get 1 local.get 1 i64.const 5 i64.eq select local.set 2
            i64.const 0 i32.wrap_i64 br_if 0 end
          local.get 2)
        (func (export "i64nepick") (param i64 i64 i64 i64) (result i64)
          local.get 2 local.get 3 local.get 0 local.get 1 i64.ne select)
        (func (export "i64nepickc") (param i64 i64) (result i64) (local i64)
          loop
            local.get 0 i64.const 7 i64.add i64.const 0 local.get 0 local.get 1 i64.ne select local.set 2
            local.get 2 local.get 1 local.get 1 i64.const 5 i64.ne select local.set 2
            i64.const 0 i32.wrap_i64 br_if 0 end
          local.get 2)
        (func (export "i64lt_spick") (param i64 i64 i64 i64) (result i64)
          local.get 2 local.get 3 local.get 0 local.get 1 i64.lt_s select)
        (func (export "i64lt_spickc") (param i64 i64) (result i64) (local i64)
          loop
            local.get 0 i64.const 7 i64.add i64.const 0 local.get 0 local.get 1 i64.lt_s select local.set 2
            local.get 2 local.get 1 local.get 1 i64.const 5 i64.lt_s select local.set 2
            i64.const 0 i32.wrap_i64 br_if 0 end
          local.get 2)
        (func (export "i64lt_upick") (param i64 i64 i64 i64) (result i64)
          local.get 2 local.get 3 local.get 0 local.get 1 i64.lt_u select)
        (func (export "i64lt_upickc") (param i64 i64) (result i64) (local i64)
          loop
            local.get 0 i64.const 7 i64.add i64.const 0 local.get 0 local.get 1 i64.lt_u select local.set 2
            local.get 2 local.get 1 local.get 1 i64.const 5 i64.lt_u select local.set 2
            i64.const 0 i32.wrap_i64 br_if 0 end
          local.get 2)
        (func (export "i64gt_spick") (param i64 i64 i64 i64) (result i64)
          local.get 2 local.get 3 local.get 0 local.get 1 i64.gt_s select)
        (func (export "i64gt_spickc") (param i64 i64) (result i64) (local i64)
          loop
            local.get 0 i64.const 7 i64.add i64.const 0 local.get 0 local.get 1 i64.gt_s select local.set 2
            local.get 2 local.get 1 local.get 1 i64.const 5 i64.gt_s select local.set 2
            i64.const 0 i32.wrap_i64 br_if 0 end
          local.get 2)
        (func (export "i64gt_upick") (param i64 i64 i64 i64) (result i64)
          local.get 2 local.get 3 local.get 0 local.get 1 i64.gt_u select)
        (func (export "i64gt_upickc") (param i64 i64) (result i64) (local i64)
          loop
            local.get 0 i64.const 7 i64.add i64.const 0 local.get 0 local.get 1 i64.gt_u select local.set 2
            local.get 2 local.get 1 local.get 1 i64.const 5 i64.gt_u select local.set 2
            i64.const 0 i32.wrap_i64 br_if 0 end
          local.get 2)
        (func (export "i64le_spick") (param i64 i64 i64 i64) (result i64)
          local.get 2 local.get 3 local.get 0 local.get 1 i64.le_s select)
        (func (export "i64le_spickc") (param i64 i64) (result i64) (local i64)
          loop
            local.get 0 i64.const 7 i64.add i64.const 0 local.get 0 local.get 1 i64.le_s select local.set 2
            local.get 2 local.get 1 local.get 1 i64.const 5 i64.le_s select local.set 2
            i64.const 0 i32.wrap_i64 br_if 0 end
          local.get 2)
        (func (export "i64le_upick") (param i64 i64 i64 i64) (result i64)
          local.get 2 local.get 3 local.get 0 local.get 1 i64.le_u select)
        (func (export "i64le_upickc") (param i64 i64) (result i64) (local i64)
          loop
            local.get 0 i64.const 7 i64.add i64.const 0 local.get 0 local.get 1 i64.le_u select local.set 2
            local.get 2 local.get 1 local.get 1 i64.const 5 i64.le_u select local.set 2
            i64.const 0 i32.wrap_i64 br_if 0 end
          local.get 2)
        (func (export "i64ge_spick") (param i64 i64 i64 i64) (result i64)
          local.get 2 local.get 3 local.get 0 local.get 1 i64.ge_s select)
        (func (export "i64ge_spickc") (param i64 i64) (result i64) (local i64)
          loop
            local.get 0 i64.const 7 i64.add i64.const 0 local.get 0 local.get 1 i64.ge_s select local.set 2
            local.get 2 local.get 1 local.get 1 i64.const 5 i64.ge_s select local.set 2
            i64.const 0 i32.wrap_i64 br_if 0 end
          local.get 2)
        (func (export "i64ge_upick") (param i64 i64 i64 i64) (result i64)
          local.get 2 local.get 3 local.get 0 local.get 1 i64.ge_u select)
        (func (export "i64ge_upickc") (param i64 i64) (result i64) (local i64)
          loop
            local.get 0 i64.const 7 i64.add i64.const 0 local.get 0 local.get 1 i64.ge_u select local.set 2
            local.get 2 local.get 1 local.get 1 i64.const 5 i64.ge_u select local.set 2
            i64.const 0 i32.wrap_i64 br_if 0 end
          local.get 2)
        (func (export "f32w") (param f32 f32 i32) (result f32)
          loop local.get 0 local.get 1 local.get 0 local.get 1 f32.add local.tee 0
            f32.mul f32.sub local.set 1
            local.get 2 i32.const 1 i32.sub local.tee 2 br_if 0 end
          local.get 0 local.get 1 f32.add)
        (func (export "f64w") (param f64 f64 i32) (result f64)
          loop local.get 0 local.get 1 local.get 0 local.get 1 f64.add local.tee 0
            f64.mul f64.sub local.set 1
            local.get 2 i32.const 1 i32.sub local.tee 2 br_if 0 end
          local.get 0 local.get 1 f64.add)
        (func (export "i32w") (param i32 i32 i32) (result i32)
          loop local.get 0 local.get 1 local.get 0 local.get 1 i32.add local.tee 0
            i32.mul i32.sub local.set 1
            local.get 2 i32.const 1 i32.sub local.tee 2 br_if 0 end
          local.get 0 local.get 1 i32.add)
        (func (export "i64w") (param i64 i64 i32) (result i64)
          loop local.get 0 local.get 1 local.get 0 local.get 1 i64.add local.tee 0
            i64.mul i64.sub local.set 1
            local.get 2 i32.const 1 i32.sub local.tee 2 br_if 0 end
          local.get 0 local.get 1 i64.add)
        (func (export "f32u") (param f32 f32 i32) (result f32)
          local.get 0 local.get 1 local.get 0 local.get 1 f32.add local.tee 0
            f32.mul f32.sub local.set 1
          local.get 0 local.get 1 f32.add)
        (func (export "i64u") (param i64 i64 i32) (result i64)
          local.get 0 local.get 1 local.get 0 local.get 1 i64.add local.tee 0
            i64.mul i64.sub local.set 1
          local.get 0 local.get 1 i64.add)
        (func (export "vw") (param v128 v128 i32) (result v128)
          loop local.get 0 local.get 1 local.get 0 local.get 1 f32x4.add local.tee 0
            f32x4.mul f32x4.sub local.set 1
            local.get 2 i32.const 1 i32.sub local.tee 2 br_if 0 end
          local.get 0 local.get 1 f32x4.add)
        (func (export "z32") (param i32) (result v128) local.get 0 v128.load32_zero)
        (func (export "z64") (param i32) (result v128) local.get 0 v128.load64_zero offset=4)
        "#;
    for n in tables {
        let blocks = |result: &str| {
            (0..n).rev().fold(String::new(), |s, i| s + &format!("block $b{i} {result} "))
        };
        let names = (0..n).fold(String::new(), |s, i| s + &format!("$b{i} "));
        let plain = (0..n).fold(String::new(), |s, i| s + &format!("end i32.const {} return ", 1000 + i));
        let added =
            (0..n).fold(String::new(), |s, i| s + &format!("end i32.const {} i32.add return ", 1000 + i));
        wat += &format!(
            r#"(func (export "t{n}") (param i32) (result i32)
              block $d {} local.get 0 br_table {names} $d {plain} end i32.const -1)
            (func (export "a{n}") (param i32) (result i32)
              block $d (result i32) {} i32.const 99 i32.const 7 local.get 0 br_table {names} $d
              {added} end i32.const 5000 i32.add)
            "#,
            blocks(""),
            blocks("(result i32)"),
        );
    }
    wat += ")";
    let mut i = instance(&wat)?;
    let holds = |op: &str, a: f64, b: f64| match op {
        "eq" => a == b,
        "ne" => a != b,
        "lt" => a < b,
        "gt" => a > b,
        "le" => a <= b,
        _ => a >= b,
    };
    let values = [1., 2., -0., 0., f64::NAN, f64::INFINITY, -3.5];
    for op in ops {
        for a in values {
            for b in values {
                let yes = holds(op, a, b);
                let looped = 5 * (!yes as i32 + 100 * holds(op, b, 1.) as i32);
                let first = if yes { 7. } else { 0. };
                let both = first + if holds(op, b, a) { first } else { 7. };
                let (x, y) = (a as f32, b as f32);
                let at = format!("{op} of {a} and {b}");
                assert_eq!(i.call::<_, i32>(&format!("f64{op}"), (a, b))?, yes as i32, "{at}");
                assert_eq!(i.call::<_, i32>(&format!("f32{op}"), (x, y))?, yes as i32, "{at}");
                assert_eq!(i.call::<_, i32>(&format!("f64{op}n"), (a, b))?, !yes as i32, "{at}");
                assert_eq!(i.call::<_, i32>(&format!("f32{op}n"), (x, y))?, !yes as i32, "{at}");
                assert_eq!(i.call::<_, i32>(&format!("f64{op}l"), (a, b, 5))?, looped, "{at}");
                assert_eq!(i.call::<_, i32>(&format!("f32{op}l"), (x, y, 5))?, looped, "{at}");
                assert_eq!(
                    i.call::<_, f64>(&format!("f64{op}s"), (a, b, 7f64, 9f64))?,
                    if yes { 7. } else { 9. },
                    "{at}"
                );
                assert_eq!(
                    i.call::<_, f32>(&format!("f32{op}s"), (x, y, 7f32, 9f32))?,
                    if yes { 7. } else { 9. },
                    "{at}"
                );
                assert_eq!(i.call::<_, f64>(&format!("f64{op}z"), (a, b, 7f64))?, if yes { 7. } else { 0. }, "{at}");
                assert_eq!(i.call::<_, f32>(&format!("f32{op}z"), (x, y, 7f32))?, if yes { 7. } else { 0. }, "{at}");
                assert_eq!(i.call::<_, f64>(&format!("f64{op}c"), (a, b, 7f64))?, if yes { 7. } else { 3. }, "{at}");
                assert_eq!(i.call::<_, f32>(&format!("f32{op}c"), (x, y, 7f32))?, if yes { 7. } else { 3. }, "{at}");
                // The shapes of a minimum, a maximum and a clamp, and a
                // constant on either side: bit for bit, NaNs and zeros
                // of either sign included.
                let one = holds(op, a, 1.);
                let shapes = [
                    ("m", if yes { a } else { b }),
                    ("x", if yes { b } else { a }),
                    ("mc", if one { a } else { 1. }),
                    ("xc", if one { 1. } else { a }),
                    ("o", if yes { 3. } else { -7.5 }),
                    ("p", if yes { -7.5 } else { 3. }),
                ];
                for (shape, want) in shapes {
                    // (The narrow result is picked from the narrow values.)
                    let narrow = match shape {
                        "m" => if yes { x } else { y },
                        "x" => if yes { y } else { x },
                        "mc" => if one { x } else { 1. },
                        "xc" => if one { 1. } else { x },
                        _ => want as f32,
                    };
                    let at = format!("{at}, shape {shape}");
                    let got = i.call::<_, f64>(&format!("f64{op}{shape}"), (a, b, -7.5f64))?;
                    assert_eq!(got.to_bits(), want.to_bits(), "{at}");
                    let got = i.call::<_, f64>(&format!("f64{op}{shape}l"), (a, b, -7.5f64, 2))?;
                    assert_eq!(got.to_bits(), want.to_bits(), "{at}, in a loop");
                    let got = i.call::<_, f32>(&format!("f32{op}{shape}"), (x, y, -7.5f32))?;
                    assert_eq!(got.to_bits(), narrow.to_bits(), "{at}");
                    let got = i.call::<_, f32>(&format!("f32{op}{shape}l"), (x, y, -7.5f32, 2))?;
                    assert_eq!(got.to_bits(), narrow.to_bits(), "{at}, in a loop");
                }
                assert_eq!(i.call::<_, f64>(&format!("f64{op}sl"), (a, b, 7f64, 3))?, both, "{at}");
                assert_eq!(i.call::<_, f32>(&format!("f32{op}sl"), (x, y, 7f32, 3))?, both as f32, "{at}");
            }
        }
    }
    for (n, c) in constants.into_iter().enumerate() {
        assert_eq!(i.call::<_, f64>(&format!("f64r{n}"), ())?.to_bits(), c.to_bits());
        assert_eq!(i.call::<_, f32>(&format!("f32r{n}"), ())?.to_bits(), (c as f32).to_bits());
        assert_eq!(i.call::<_, f64>(&format!("f64k{n}"), 1.25f64)?, 1.25 + c);
        assert_eq!(i.call::<_, f32>(&format!("f32k{n}"), 1.25f32)?, 1.25 + c as f32);
    }
    let odd = f64::from_bits(0xfff8_0000_0000_1234);
    let odd32 = f32::from_bits(0xffc0_1234);
    for a in values.into_iter().chain([odd]) {
        assert_eq!(i.call::<_, f64>("f64abs", a)?.to_bits(), a.abs().to_bits());
        assert_eq!(i.call::<_, f64>("f64neg", a)?.to_bits(), (-a).to_bits());
        for b in values.into_iter().chain([odd]) {
            assert_eq!(i.call::<_, f64>("f64cs", (a, b))?.to_bits(), a.copysign(b).to_bits());
        }
    }
    for a in values.into_iter().map(|v| v as f32).chain([odd32]) {
        assert_eq!(i.call::<_, f32>("f32abs", a)?.to_bits(), a.abs().to_bits());
        assert_eq!(i.call::<_, f32>("f32neg", a)?.to_bits(), (-a).to_bits());
        for b in values.into_iter().map(|v| v as f32).chain([odd32]) {
            assert_eq!(i.call::<_, f32>("f32cs", (a, b))?.to_bits(), a.copysign(b).to_bits());
        }
    }
    assert_eq!(i.call::<_, f64>("f64absl", (-3.5f64, 3))?, -3.5);
    assert_eq!(i.call::<_, f32>("f32absl", (2f32, 4))?, 0.);
    let lanes = [1.5f32, -2.25, 1e10, f32::from_bits(0x7fc0_0042)];
    let vector = lanes.iter().rev().fold(0u128, |v, l| v << 32 | l.to_bits() as u128);
    let doubles = [-7.125f64, f64::from_bits(0x7ff8_0000_0000_0099)];
    let wide = (doubles[1].to_bits() as u128) << 64 | doubles[0].to_bits() as u128;
    let ones = [1f32; 4].iter().fold(0u128, |v, l| v << 32 | l.to_bits() as u128);
    let halves = (0.5f64.to_bits() as u128) << 64 | 0.5f64.to_bits() as u128;
    for (l, lane) in lanes.into_iter().enumerate() {
        let put = |v: f32| vector & !(0xffff_ffffu128 << (32 * l)) | (v.to_bits() as u128) << (32 * l);
        assert_eq!(i.call::<_, f32>(&format!("x{l}"), vector)?.to_bits(), lane.to_bits());
        if l < 3 {
            assert_eq!(i.call::<_, f32>(&format!("xl{l}"), (vector, 2))?, lane + lane);
            assert_eq!(i.call::<_, f32>(&format!("xa{l}"), (vector, ones))?, (lane + 1.) - lane);
        }
        assert_eq!(i.call::<_, u128>(&format!("r{l}"), (vector, 6.5f32))?, put(6.5));
        assert_eq!(i.call::<_, u128>(&format!("rk{l}"), vector)?, put(2.5));
        assert_eq!(i.call::<_, u128>(&format!("rm{l}"), (vector, 3f32))?, put(9.));
    }
    for (l, lane) in doubles.into_iter().enumerate() {
        let put = |v: f64| {
            if l == 0 {
                wide >> 64 << 64 | v.to_bits() as u128
            } else {
                wide & u64::MAX as u128 | (v.to_bits() as u128) << 64
            }
        };
        assert_eq!(i.call::<_, f64>(&format!("y{l}"), wide)?.to_bits(), lane.to_bits());
        if l == 0 {
            assert_eq!(i.call::<_, f64>(&format!("ya{l}"), (wide, halves))?, (lane + 0.5) - lane);
        }
        assert_eq!(i.call::<_, u128>(&format!("q{l}"), (wide, 6.5f64))?, put(6.5));
        assert_eq!(i.call::<_, u128>(&format!("qm{l}"), (wide, 3f64))?, put(9.));
    }
    let four = |v: f32| (0..4).fold(0u128, |a, _| a << 32 | v.to_bits() as u128);
    let two = |v: f64| (v.to_bits() as u128) << 64 | v.to_bits() as u128;
    assert_eq!(i.call::<_, u128>("sp", 1.5f32)?, four(1.5));
    assert_eq!(i.call::<_, u128>("spm", 1.5f32)?, four(3.));
    assert_eq!(i.call::<_, u128>("dp", -1.5f64)?, two(-1.5));
    assert_eq!(i.call::<_, u128>("dpm", -1.5f64)?, two(-3.));
    // A local that is set while its old value still waits to be used.
    let mut model = (1.5f64, 0.25f64);
    let mut whole = (7i64, 3i64);
    for _ in 0..3 {
        let old = model.0;
        model.0 += model.1;
        model.1 = old - model.1 * model.0;
        let old = whole.0;
        whole.0 += whole.1;
        whole.1 = old - whole.1 * whole.0;
    }
    assert_eq!(i.call::<_, f64>("f64w", (1.5f64, 0.25f64, 3))?, model.0 + model.1);
    // An integer comparison that decides a `select`.
    let names = ["eq", "ne", "lt_s", "lt_u", "gt_s", "gt_u", "le_s", "le_u", "ge_s", "ge_u"];
    let edge = [0i64, 1, 5, -1, -5, i64::MIN, i64::MAX, 0x7fff_ffff, 0x8000_0000, 0xffff_ffff];
    for (n, name) in names.into_iter().enumerate() {
        for a in edge {
            for b in edge {
                let wide = |a: i64, b: i64| match n {
                    0 => a == b,
                    1 => a != b,
                    2 => a < b,
                    3 => (a as u64) < b as u64,
                    4 => a > b,
                    5 => a as u64 > b as u64,
                    6 => a <= b,
                    7 => a as u64 <= b as u64,
                    8 => a >= b,
                    _ => a as u64 >= b as u64,
                };
                let narrow = |a: i32, b: i32| match n & 1 {
                    _ if n < 2 => wide(a as i64, b as i64),
                    0 => wide(a as i64, b as i64),
                    _ => wide(a as u32 as i64, b as u32 as i64),
                };
                let (x, y) = (a as i32, b as i32);
                let at = format!("{name} of {a} and {b}");
                assert_eq!(
                    i.call::<_, i64>(&format!("i64{name}pick"), (a, b, 11i64, 22i64))?,
                    if wide(a, b) { 11 } else { 22 },
                    "{at}"
                );
                assert_eq!(
                    i.call::<_, i32>(&format!("i32{name}pick"), (x, y, 11, 22))?,
                    if narrow(x, y) { 11 } else { 22 },
                    "{at}"
                );
                let first = if wide(a, b) { a.wrapping_add(7) } else { 0 };
                assert_eq!(
                    i.call::<_, i64>(&format!("i64{name}pickc"), (a, b))?,
                    if wide(b, 5) { first } else { b },
                    "{at}"
                );
                let first = if narrow(x, y) { x.wrapping_add(7) } else { 0 };
                assert_eq!(
                    i.call::<_, i32>(&format!("i32{name}pickc"), (x, y))?,
                    if narrow(y, 5) { first } else { y },
                    "{at}"
                );
            }
        }
    }
    // A float `select` on an integer condition.
    for cond in [0, 1, -1, 256] {
        let pick = |a: f64, b: f64| if cond != 0 { a } else { b };
        assert_eq!(i.call::<_, f64>("f64p", (1.5f64, -2f64, cond))?, pick(1.5, -2.));
        assert_eq!(i.call::<_, f32>("f32p", (1.5f32, -2f32, cond))?, pick(1.5, -2.) as f32);
        assert_eq!(i.call::<_, f64>("f64pc", (1.5f64, cond))?, pick(1.5, 3.) + pick(0., 1.5));
        assert_eq!(i.call::<_, f32>("f32pc", (1.5f32, cond))?, (pick(1.5, 3.) + pick(0., 1.5)) as f32);
        let (mut a, b, mut kept) = (1.5f64, 0.25f64, 0f64);
        for n in (1..=5).rev() {
            kept = if n & cond != 0 { a + b } else { kept };
            a = if n & 1 != 0 { kept } else { b };
        }
        assert_eq!(i.call::<_, f64>("f64pl", (1.5f64, 0.25f64, cond, 5))?, a + kept);
        assert_eq!(i.call::<_, f32>("f32pl", (1.5f32, 0.25f32, cond, 5))?, (a + kept) as f32);
    }
    assert_eq!(i.call::<_, f32>("f32w", (1.5f32, 0.25f32, 3))?, (model.0 + model.1) as f32);
    assert_eq!(i.call::<_, i64>("i64w", (7i64, 3i64, 3))?, whole.0 + whole.1);
    assert_eq!(i.call::<_, i32>("i32w", (7, 3, 3))?, (whole.0 + whole.1) as i32);
    assert_eq!(i.call::<_, f32>("f32u", (1.5f32, 0.25f32, 0))?, 1.75 + (1.5 - 0.25 * 1.75));
    assert_eq!(i.call::<_, i64>("i64u", (7i64, 3i64, 0))?, 10 + (7 - 3 * 10));
    assert_eq!(i.call::<_, u128>("vw", (four(1.5), four(0.25), 3))?, four((model.0 + model.1) as f32));
    // (A byte stored at an address just computed, from the frame.)
    assert_eq!(i.call::<_, i32>("st8", (200, 0x5a))?, 0x5a);
    assert_eq!(i.call::<_, i32>("st8p", (400, 0x77))?, 0x77);
    assert_eq!(i.call::<_, i32>("st8l", (300, 0x10, 4))?, 0x1413_1211);
    assert_eq!(i.call::<_, u128>("z32", 17)?, 0x0504_0302);
    assert_eq!(i.call::<_, u128>("z64", 13)?, 0x0908_0706_0504_0302);
    for n in tables {
        for index in [0, 1, 2, 3, 4, 5, 150, 298, 299, 300, 301, 1 << 20, -1, i32::MIN] {
            let hit = (index as u32 as usize) < n;
            assert_eq!(
                i.call::<_, i32>(&format!("t{n}"), index)?,
                if hit { 1000 + index } else { -1 },
                "table of {n} at {index}"
            );
            assert_eq!(
                i.call::<_, i32>(&format!("a{n}"), index)?,
                7 + if hit { 1000 + index } else { 5000 },
                "table of {n} with a value at {index}"
            );
        }
    }
    Ok(())
}

/// On Windows a function keeps rsi and its float locals' registers
/// (xmm6 and up) for its caller, and says where in records the system
/// reads to walk the stack: a walk from a host call under two such
/// functions gets back to this test's own callers, and floats held
/// across calls, a caught panic among them, come back as they were.
#[cfg(windows)]
#[test]
fn a_stack_walk_passes_functions_that_save_float_registers() -> Result<()> {
    use std::sync::{Arc, Mutex};
    use windows_sys::Win32::System::Diagnostics::Debug::{
        CONTEXT, RtlCaptureContext, RtlLookupFunctionEntry, RtlVirtualUnwind,
    };
    // Each frame's address, as the system's unwinder finds them from the
    // records of each function. (`RtlCaptureStackBackTrace` does not read
    // those of generated code.)
    #[inline(never)]
    fn walk() -> Vec<usize> {
        let mut frames = Vec::new();
        // SAFETY: the context is this thread's own, and a frame with no
        // record is taken for a leaf, whose return address is on top of
        // the stack: a wrong step only reads further up this stack.
        unsafe {
            // (The system saves vector registers into it with aligned
            // stores, which the type's own alignment does not promise.)
            #[repr(align(16))]
            struct Aligned(CONTEXT);
            let mut aligned: Aligned = std::mem::zeroed();
            let context = &mut aligned.0;
            RtlCaptureContext(context);
            while context.Rip != 0 && frames.len() < 62 {
                frames.push(context.Rip as usize);
                let mut base = 0;
                let entry = RtlLookupFunctionEntry(context.Rip, &mut base, std::ptr::null_mut());
                if entry.is_null() {
                    context.Rip = *(context.Rsp as *const u64);
                    context.Rsp += 8
                } else {
                    let (mut data, mut frame) = (std::ptr::null_mut(), 0);
                    RtlVirtualUnwind(
                        0,
                        base,
                        context.Rip,
                        entry,
                        context,
                        &mut data,
                        &mut frame,
                        std::ptr::null_mut(),
                    );
                }
            }
        }
        frames
    }
    let wasm = wat::parse_str(
        r#"(module
      (import "env" "walk" (func $walk))
      (func $inner (param f64 f32 i32) (result f64) (local f64 f32 f64 f64 v128)
        (local i32 i32 i32 i32 f64 f64 f64)
        loop
          local.get 8 local.set 9 local.get 10 local.set 11
          local.get 12 local.set 12 local.get 13 local.set 13 local.get 14 local.set 14
          local.get 0 local.get 3 f64.add local.set 3
          local.get 1 local.get 4 f32.add local.set 4
          local.get 3 local.get 5 f64.mul local.get 0 f64.add local.set 5
          local.get 5 local.get 6 f64.sub local.set 6
          local.get 7 local.get 4 f32x4.splat f32x4.add local.set 7
          call $walk
          local.get 2 i32.const 1 i32.sub local.tee 2 br_if 0 end
        local.get 3 local.get 4 f64.promote_f32 f64.add local.get 5 f64.add local.get 6 f64.add
        local.get 7 f32x4.extract_lane 3 f64.promote_f32 f64.add)
      (func (export "outer") (param f64 f64 i32) (result f64) (local f64 f64)
        loop
          local.get 0 local.get 3 f64.add local.set 3
          local.get 1 local.get 4 f64.add local.set 4
          local.get 3 f32.const 0.5 i32.const 2 call $inner local.get 4 f64.add local.set 4
          local.get 2 i32.const 1 i32.sub local.tee 2 br_if 0 end
        local.get 3 local.get 4 f64.add local.get 0 f64.add local.get 1 f64.add))"#,
    )?;
    let seen = Arc::new(Mutex::new(Vec::new()));
    let host = seen.clone();
    let mut l = Linker::<()>::new();
    l.func_wrap("env", "walk", move |_, (): ()| {
        host.lock().unwrap().push(walk());
        let caught = std::panic::catch_unwind(|| std::panic::resume_unwind(Box::new(1)));
        assert!(caught.is_err());
        Ok(())
    });
    let mut i = l.instantiate(&engine().compile(&wasm)?, ())?;
    let here = walk();
    let got = i.call::<_, f64>("outer", (1.5f64, 0.25f64, 3))?;
    let inner = |x: f64| {
        let (mut a, mut b, mut c, mut d, mut v) = (0f64, 0f32, 0f64, 0f64, 0f32);
        for _ in 0..2 {
            a += x;
            b += 0.5;
            c = a * c + x;
            d = c - d;
            v += b;
        }
        a + b as f64 + c + d + v as f64
    };
    let (mut a, mut b) = (0f64, 0f64);
    for _ in 0..3 {
        a += 1.5;
        b += 0.25;
        b += inner(a);
    }
    assert_eq!(got, a + b + 1.5 + 0.25);
    // (`here` is this walk's own frame, then this test's, then its callers'.)
    let callers = &here[2..];
    assert!(callers.len() >= 2, "{here:x?}");
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 6);
    for frames in seen.iter() {
        assert!(frames.ends_with(callers), "{frames:x?} does not end with {callers:x?}");
    }
    Ok(())
}

/// A conditional branch forward over more than a megabyte of native
/// code, which is past what one AArch64 instruction reaches: the function
/// is compiled for every target, and here it runs.
#[test]
fn a_branch_over_a_megabyte_of_code() -> Result<()> {
    let many = 120_000;
    let mut wat = String::from(
        "(module (func (export \"far\") (param i32 i32) (result i32)
          block local.get 1 br_if 0\n",
    );
    for _ in 0..many {
        wat += "local.get 0 i32.const 0x12345 i32.add local.set 0\n";
    }
    wat += "end local.get 0))";
    let wasm = wat::parse_str(&wat)?;
    for target in [Target::Aarch64Linux, Target::Aarch64Macos, Target::X64Linux, Target::X64Windows] {
        let engine = Engine::new(Config { target, threads: 1, ..Default::default() })?;
        let module = engine.compile(&wasm)?;
        if target.is_aarch64() {
            assert!(module.stats().code_bytes > 1 << 20);
        }
    }
    let mut i = instance(&wat)?;
    assert_eq!(i.call::<_, i32>("far", (7, 1))?, 7);
    let expected = 0x12345_i32.wrapping_mul(many).wrapping_add(7);
    assert_eq!(i.call::<_, i32>("far", (7, 0))?, expected);
    Ok(())
}

/// A float written to a local in the frame with `local.tee` and used
/// again: from the register it was made in, also where the local is set
/// to something else before the use, or a label or a call lies between.
#[test]
fn a_float_teed_to_the_frame_is_used_from_its_register() -> Result<()> {
    let mut wat = String::from("(module (func $id (param f64) (result f64) local.get 0)\n");
    for ty in ["f32", "f64"] {
        wat += &format!(
            r#"(func (export "{ty}twice") (param {ty} {ty}) (result {ty}) (local {ty})
              local.get 0 local.get 1 {ty}.mul local.tee 2 local.get 2 {ty}.add local.get 2 {ty}.mul)
            (func (export "{ty}reset") (param {ty} {ty} {ty}) (result {ty}) (local {ty})
              local.get 0 local.get 1 {ty}.mul local.tee 3
              local.get 2 local.set 3
              local.get 3 {ty}.sub)
            (func (export "{ty}label") (param {ty} {ty} i32) (result {ty}) (local {ty})
              local.get 0 local.get 1 {ty}.sub local.tee 3
              block local.get 2 br_if 0 local.get 0 local.set 3 end
              local.get 3 {ty}.mul)
            (func (export "{ty}call") (param {ty} {ty}) (result {ty}) (local {ty})
              local.get 0 local.get 1 {ty}.div local.tee 2
              f64.const 3 call $id drop
              local.get 2 {ty}.add
              local.get 0 {ty}.sqrt local.tee 2 {ty}.add local.get 2 {ty}.add)
            (func (export "{ty}chain") (param {ty} {ty}) (result {ty}) (local {ty} {ty} {ty} {ty} {ty})
              local.get 0 local.get 1 {ty}.add local.tee 2
              local.get 0 local.get 1 {ty}.sub local.tee 3
              local.get 0 local.get 1 {ty}.mul local.tee 4
              local.get 0 local.get 1 {ty}.div local.tee 5
              local.get 2 local.get 3 {ty}.mul local.tee 6
              {ty}.add {ty}.sub {ty}.mul {ty}.sub
              local.get 2 {ty}.add local.get 3 {ty}.add local.get 4 {ty}.add
              local.get 5 {ty}.add local.get 6 {ty}.add)
            "#
        );
    }
    wat += ")";
    let mut i = instance(&wat)?;
    for (a, b) in [(1.5f64, 0.25f64), (-7.0, 3.0), (0.1, 1e10), (9.0, -0.0)] {
        let chain = |a: f64, b: f64| {
            let (l2, l3, l4, l5) = (a + b, a - b, a * b, a / b);
            let l6 = l2 * l3;
            l2 - l3 * (l4 - (l5 + l6)) + l2 + l3 + l4 + l5 + l6
        };
        let chain32 = |a: f32, b: f32| {
            let (l2, l3, l4, l5) = (a + b, a - b, a * b, a / b);
            let l6 = l2 * l3;
            l2 - l3 * (l4 - (l5 + l6)) + l2 + l3 + l4 + l5 + l6
        };
        let (x, y) = (a as f32, b as f32);
        assert_eq!(i.call::<_, f64>("f64twice", (a, b))?, (a * b + a * b) * (a * b));
        assert_eq!(i.call::<_, f32>("f32twice", (x, y))?, (x * y + x * y) * (x * y));
        assert_eq!(i.call::<_, f64>("f64reset", (a, b, 5f64))?, a * b - 5.);
        assert_eq!(i.call::<_, f32>("f32reset", (x, y, 5f32))?, x * y - 5.);
        for taken in [0, 1] {
            let other = if taken != 0 { a - b } else { a };
            assert_eq!(i.call::<_, f64>("f64label", (a, b, taken))?, (a - b) * other);
            let other = if taken != 0 { x - y } else { x };
            assert_eq!(i.call::<_, f32>("f32label", (x, y, taken))?, (x - y) * other);
        }
        let bits = |v: f64| v.to_bits();
        assert_eq!(bits(i.call::<_, f64>("f64call", (a, b))?), bits(a / b + a / b + a.sqrt() + a.sqrt()));
        assert_eq!(
            i.call::<_, f32>("f32call", (x, y))?.to_bits(),
            (x / y + x / y + x.sqrt() + x.sqrt()).to_bits()
        );
        assert_eq!(bits(i.call::<_, f64>("f64chain", (a, b))?), bits(chain(a, b)));
        assert_eq!(i.call::<_, f32>("f32chain", (x, y))?.to_bits(), chain32(x, y).to_bits());
    }
    Ok(())
}

/// Globals read and written without a frame slot, a function's result
/// left where its caller reads it, and memory used after a call with the
/// memory's address still in its register: also when the function called
/// grew the memory, and when it threw after it did.
#[test]
fn globals_results_and_memory_after_calls() -> Result<()> {
    let mut i = instance(
        r#"(module (memory 1 4) (tag $t)
        (global $i (mut i32) (i32.const 5)) (global $l (mut i64) (i64.const -6))
        (global $f (mut f32) (f32.const 1.5)) (global $d (mut f64) (f64.const -2.5))
        (func (export "sets") (param i32 i64 f32 f64)
          local.get 0 global.set $i local.get 1 global.set $l
          local.get 2 global.set $f local.get 3 global.set $d)
        (func (export "made") (param i32 i64 f32 f64) (local i32)
          loop
            local.get 0 i32.const 3 i32.add global.set $i
            local.get 1 local.get 1 i64.mul global.set $l
            local.get 2 local.get 2 f32.add global.set $f
            local.get 3 f64.sqrt global.set $d
            i32.const 0 br_if 0 end)
        (func (export "constants")
          i32.const -77 global.set $i i64.const 0x123456789a global.set $l
          f32.const 0.25 global.set $f f64.const 1e100 global.set $d)
        (func (export "geti") (result i32) global.get $i)
        (func (export "getl") (result i64) global.get $l)
        (func (export "getf") (result f32) global.get $f)
        (func (export "getd") (result f64) global.get $d)
        (func (export "sum") (param i32) (result i64) (local i32 i64 i64)
          loop
            global.get $i local.set 1
            global.get $l local.set 2
            local.get 3 local.get 1 i64.extend_i32_s i64.add local.get 2 i64.add
            global.get $i i64.extend_i32_u i64.add local.set 3
            local.get 1 i32.const 1 i32.add global.set $i
            local.get 0 i32.const 1 i32.sub local.tee 0 br_if 0 end
          local.get 3)

        (func (export "r_reg") (param i32 i32) (result i32) (local i32)
          loop local.get 0 local.get 1 i32.add local.set 2 i32.const 0 br_if 0 end
          local.get 2 i32.const 1 i32.add)
        (func (export "r_const") (param i32) (result i64) (local i64) i64.const 0x1234567890)
        (func (export "r_local") (param f32 i32) (result f32) (local f32) local.get 0)
        (func (export "r_none") (result i32) i32.const 9 i32.const 4 i32.sub)
        (func (export "r_return") (param i32 i32) (result i32) (local i32)
          local.get 0 if local.get 1 i32.const 7 i32.mul return end
          local.get 1 i32.const 1 i32.sub)
        (func (export "r_br") (param i32 i32) (result i32) (local i32)
          block local.get 1 i32.const 2 i32.shl local.get 0 br_if 1 drop end
          local.get 1 i32.const 100 i32.add local.tee 2 br 0)
        (func (export "r_table") (param i32 i32) (result i32) (local i32)
          block (result i32)
            block (result i32)
              local.get 1 i32.const 5 i32.add local.get 0 br_table 0 1 2 0
            end
            i32.const 1000 i32.add return
          end
          i32.const 2000 i32.add)
        (func (export "r_two") (param i32 i64) (result i64 i32) (local i32)
          local.get 1 i64.const 1 i64.add local.get 0 i32.const 2 i32.mul)
        (func (export "r_float") (param f64 f64) (result f64) (local f64)
          loop local.get 0 local.get 1 f64.mul local.set 2 i32.const 0 br_if 0 end
          local.get 2 local.get 0 f64.add)

        (func $id (param i32) (result i32) local.get 0)
        (func $grow (param i32) (result i32) local.get 0 memory.grow)
        (func $grow_throw (param i32) local.get 0 memory.grow drop throw $t)
        (func (export "after") (param i32 i32) (result i32) (local i32)
          local.get 0 local.get 1 i32.store
          local.get 0 call $id local.set 2
          local.get 2 i32.load local.get 0 i32.load offset=0 i32.add)
        (func (export "grown") (param i32) (result i32) (local i32)
          i32.const 16 i32.const 41 i32.store
          i32.const 1 call $grow local.set 1
          local.get 0 i32.const 0x01020304 i32.store
          local.get 0 i32.load i32.const 16 i32.load i32.add local.get 1 i32.add)
        (func (export "thrown") (param i32) (result i32)
          i32.const 16 i32.const 43 i32.store
          block
            try_table (catch $t 0) i32.const 1 call $grow_throw end
            i32.const -1 return
          end
          local.get 0 i32.const 0x0a0b0c0d i32.store
          local.get 0 i32.load i32.const 16 i32.load i32.add memory.size i32.add))"#,
    )?;
    let globals = |i: &mut Instance<()>| -> Result<(i32, i64, f32, f64)> {
        Ok((i.call("geti", ())?, i.call("getl", ())?, i.call("getf", ())?, i.call("getd", ())?))
    };
    assert_eq!(globals(&mut i)?, (5, -6, 1.5, -2.5));
    i.call::<_, ()>("sets", (-1, i64::MIN, -0.5f32, 8.25f64))?;
    assert_eq!(globals(&mut i)?, (-1, i64::MIN, -0.5, 8.25));
    i.call::<_, ()>("made", (i32::MAX, 1i64 << 33, 0.75f32, 9f64))?;
    assert_eq!(globals(&mut i)?, (i32::MIN + 2, 0, 1.5, 3.));
    i.call::<_, ()>("constants", ())?;
    assert_eq!(globals(&mut i)?, (-77, 0x12_3456_789a, 0.25, 1e100));
    // (Each round adds the counter twice, as signed and as unsigned.)
    let mut want = 0i64;
    for n in -77..-74i64 {
        want += n + 0x12_3456_789a + (n as u32 as i64);
    }
    assert_eq!(i.call::<_, i64>("sum", 3)?, want);
    assert_eq!(i.call::<_, i32>("geti", ())?, -74);

    assert_eq!(i.call::<_, i32>("r_reg", (40, 2))?, 43);
    assert_eq!(i.call::<_, i64>("r_const", 1)?, 0x12_3456_7890);
    assert_eq!(i.call::<_, f32>("r_local", (2.5f32, 1))?, 2.5);
    assert_eq!(i.call::<_, i32>("r_none", ())?, 5);
    assert_eq!(i.call::<_, i32>("r_return", (1, 6))?, 42);
    assert_eq!(i.call::<_, i32>("r_return", (0, 6))?, 5);
    assert_eq!(i.call::<_, i32>("r_br", (1, 6))?, 24);
    assert_eq!(i.call::<_, i32>("r_br", (0, 6))?, 106);
    assert_eq!(i.call::<_, i32>("r_table", (0, 1))?, 1006);
    assert_eq!(i.call::<_, i32>("r_table", (1, 1))?, 2006);
    assert_eq!(i.call::<_, i32>("r_table", (2, 1))?, 6);
    assert_eq!(i.call::<_, i32>("r_table", (9, 1))?, 1006);
    assert_eq!(i.call::<_, (i64, i32)>("r_two", (21, 9i64))?, (10, 42));
    assert_eq!(i.call::<_, f64>("r_float", (1.5f64, 4f64))?, 7.5);

    assert_eq!(i.call::<_, i32>("after", (64, 21))?, 42);
    // (An address in the page that the call adds.)
    assert_eq!(i.call::<_, i32>("grown", 65536 + 8)?, 0x0102_0304 + 41 + 1);
    assert_eq!(i.call::<_, i32>("thrown", 2 * 65536 + 8)?, 0x0a0b_0c0d + 43 + 3);
    Ok(())
}

/// A call of a function known by its number is a branch whose distance
/// is written once every function has its place: forward and back, into
/// another batch of the compiler, to itself, to an import, and across a
/// thrown exception. With `direct_calls` off the same calls go by way of
/// the function table, and give the same.
#[test]
fn calls_by_a_branch_and_by_the_table_give_the_same() -> Result<()> {
    // (More functions than one batch holds.)
    let count = 6000;
    let mut text = String::from(
        r#"(module (import "env" "twice" (func $twice (param i64) (result i64))) (tag $t (param i64))
        (func (export "chain") (param i64) (result i64) (call $f0 (local.get 0)))
        (func $fib (export "fib") (param i64) (result i64)
            (if (result i64) (i64.lt_u (local.get 0) (i64.const 2)) (then (local.get 0))
                (else (i64.add (call $fib (i64.sub (local.get 0) (i64.const 1))) (call $fib (i64.sub (local.get 0) (i64.const 2)))))))
        (func $throws (param i64) (throw $t (i64.add (local.get 0) (i64.const 1))))
        (func (export "caught") (param i64) (result i64)
            (block $h (result i64) (try_table (catch $t $h) (call $throws (local.get 0))) (i64.const 0)))
        (func (export "host") (param i64) (result i64) (i64.add (call $twice (local.get 0)) (call $last (i64.const 1))))
"#,
    );
    for i in 0..count {
        // Each calls the one after it, and every third also one far back.
        let next = if i + 1 < count { format!("(call $f{} (i64.add (local.get 0) (i64.const {i})))", i + 1) } else { "(local.get 0)".into() };
        let back = if i % 3 == 2 { format!("(i64.xor (call $leaf{} (local.get 0)))", i / 3) } else { String::new() };
        text += &format!("(func $f{i} (param i64) (result i64) {next} {back})\n");
        if i % 3 == 0 {
            text += &format!("(func $leaf{} (param i64) (result i64) (i64.rotl (local.get 0) (i64.const {})))\n", i / 3, i % 61);
        }
    }
    text += "(func $last (param i64) (result i64) (i64.mul (local.get 0) (i64.const 7))))";
    let wasm = wat::parse_str(&text)?;
    let mut results = vec![];
    for direct_calls in [true, false] {
        let engine = Engine::new(Config { threads: 2, direct_calls, ..Default::default() })?;
        let mut l = Linker::new();
        l.func_wrap("env", "twice", |_, (n,): (u64,)| Ok(n * 2));
        let mut i = l.instantiate(&engine.compile(&wasm)?, ())?;
        results.push((
            i.call::<_, u64>("chain", 5u64)?,
            i.call::<_, u64>("fib", 20u64)?,
            i.call::<_, u64>("caught", 41u64)?,
            i.call::<_, u64>("host", 100u64)?,
        ));
    }
    assert_eq!(results[0], results[1]);
    assert_eq!(results[0].1, 6765);
    assert_eq!(results[0].2, 42);
    assert_eq!(results[0].3, 207);
    // The chain, by hand.
    let (mut given, mut folded) = (5u64, 0u64);
    for i in 0..count as u64 {
        if i % 3 == 2 {
            folded ^= given.rotate_left((i / 3 * 3 % 61) as u32)
        }
        if i + 1 < count as u64 {
            given = given.wrapping_add(i)
        }
    }
    assert_eq!(results[0].0, given ^ folded);
    Ok(())
}
