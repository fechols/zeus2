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
    for target in [Target::Aarch64Linux, Target::X64Linux, Target::X64Windows] {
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
