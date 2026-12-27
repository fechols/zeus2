//! Random programs against the edge of their memory.
//!
//! The sandbox is the linear memory's bounds: a program reads and writes
//! its own memory and nothing else, and what is outside is a trap. Here
//! random modules of loads, stores, atomics, vector loads and bulk
//! operations, each with a constant offset of its own, are called with
//! addresses at and around every edge (the memory's end and 4 GiB),
//! under every way the compiler bounds an access: guard
//! pages, explicit checks, with and without the Spectre mask, metered,
//! and sparse. Each call is checked against a model: a `Vec` of
//! the memory's bytes. A call must trap exactly when the model says it is
//! outside, give the model's value when inside, and leave the memory the
//! model's, byte for byte.
//!
//! What this cannot see is a write outside the memory that lands on
//! nothing it looks at; what it does see is an access outside that does
//! not trap, which is how such a write would begin.
//!
//! `ZAP_FUZZ_CASES` (default 40) modules for each configuration and
//! `ZAP_FUZZ_SEED` choose the run; a failure prints both and the call.

use zap::*;

const PAGE: u64 = 65536;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len() as u64) as usize]
    }
}

/// What a function of the module does at `address + offset`.
#[derive(Clone, Copy, Debug)]
enum Op {
    /// A load of so many bytes, and how the result is made of them.
    Load(&'static str, u64, fn(&[u8]) -> u64, bool),
    /// A store of so many bytes, and the bytes of a value.
    Store(&'static str, u64, fn(u64) -> Vec<u8>, bool),
    /// `i32.atomic.rmw.add`: the old value, and old + value stored.
    Add,
    /// `i32.atomic.rmw.cmpxchg` of 0 for the value: the old value.
    Exchange,
    /// `memory.fill` of the value's low byte, the constant many times.
    Fill,
    /// `memory.copy` from the value as an address, the constant many bytes.
    Copy,
}

fn le(b: &[u8]) -> u64 {
    b.iter().rev().fold(0, |v, &x| v << 8 | x as u64)
}
/// Two lanes of 64 bits as the functions fold them: the first, and the
/// second turned by 17.
fn fold(low: u64, high: u64) -> u64 {
    low ^ high.rotate_left(17)
}

const FOLD: &str = "(local.set $v) (i64.xor (i64x2.extract_lane 0 (local.get $v)) (i64.rotl (i64x2.extract_lane 1 (local.get $v)) (i64.const 17)))";

/// The text of a load, its width, and its result of the bytes read.
const LOADS: &[Op] = &[
    Op::Load("(i64.extend_i32_u (i32.load MEM (local.get $a)))", 4, le, false),
    Op::Load("(i64.load MEM (local.get $a))", 8, le, false),
    Op::Load("(i64.extend_i32_u (i32.load8_s MEM (local.get $a)))", 1, |b| b[0] as i8 as i32 as u32 as u64, false),
    Op::Load("(i64.extend_i32_u (i32.load16_u MEM (local.get $a)))", 2, le, false),
    Op::Load("(i64.load32_s MEM (local.get $a))", 4, |b| le(b) as u32 as i32 as i64 as u64, false),
    Op::Load("(i64.load8_u MEM (local.get $a))", 1, le, false),
    Op::Load("(i64.reinterpret_f64 (f64.load MEM (local.get $a)))", 8, le, false),
    Op::Load("(i64.extend_i32_u (i32.reinterpret_f32 (f32.load MEM (local.get $a))))", 4, le, false),
    Op::Load("(v128.load MEM (local.get $a)) FOLD", 16, |b| fold(le(&b[..8]), le(&b[8..])), false),
    Op::Load("(v128.load8x8_u MEM (local.get $a)) FOLD", 8, |b| {
        let wide = |b: &[u8]| b.iter().rev().fold(0u64, |v, &x| v << 16 | x as u64);
        fold(wide(&b[..4]), wide(&b[4..]))
    }, false),
    Op::Load("(v128.load16x4_s MEM (local.get $a)) FOLD", 8, |b| {
        let wide = |b: &[u8]| (le(&b[2..4]) as u16 as i16 as i32 as u32 as u64) << 32 | le(&b[..2]) as u16 as i16 as i32 as u32 as u64;
        fold(wide(&b[..4]), wide(&b[4..]))
    }, false),
    Op::Load("(v128.load32x2_u MEM (local.get $a)) FOLD", 8, |b| fold(le(&b[..4]), le(&b[4..])), false),
    Op::Load("(v128.load32_zero MEM (local.get $a)) FOLD", 4, |b| le(b), false),
    Op::Load("(v128.load64_zero MEM (local.get $a)) FOLD", 8, |b| le(b), false),
    Op::Load("(v128.load8_splat MEM (local.get $a)) FOLD", 1, |b| fold(b[0] as u64 * 0x0101_0101_0101_0101, b[0] as u64 * 0x0101_0101_0101_0101), false),
    Op::Load("(v128.load64_splat MEM (local.get $a)) FOLD", 8, |b| fold(le(b), le(b)), false),
    Op::Load("(v128.load8_lane MEM 5 (local.get $a) (v128.const i64x2 0 0)) FOLD", 1, |b| (b[0] as u64) << 40, false),
    Op::Load("(v128.load32_lane MEM 3 (local.get $a) (v128.const i64x2 0 0)) FOLD", 4, |b| fold(0, le(b) << 32), false),
    Op::Load("(i64.extend_i32_u (i32.atomic.load MEM (local.get $a)))", 4, le, true),
    Op::Load("(i64.atomic.load MEM (local.get $a))", 8, le, true),
    Op::Load("(i64.atomic.load16_u MEM (local.get $a))", 2, le, true),
];

const STORES: &[Op] = &[
    Op::Store("(i32.store MEM (local.get $a) (i32.wrap_i64 (local.get $x)))", 4, |x| x.to_le_bytes()[..4].to_vec(), false),
    Op::Store("(i64.store MEM (local.get $a) (local.get $x))", 8, |x| x.to_le_bytes().to_vec(), false),
    Op::Store("(i32.store8 MEM (local.get $a) (i32.wrap_i64 (local.get $x)))", 1, |x| x.to_le_bytes()[..1].to_vec(), false),
    Op::Store("(i64.store16 MEM (local.get $a) (local.get $x))", 2, |x| x.to_le_bytes()[..2].to_vec(), false),
    Op::Store("(i64.store32 MEM (local.get $a) (local.get $x))", 4, |x| x.to_le_bytes()[..4].to_vec(), false),
    Op::Store("(f64.store MEM (local.get $a) (f64.reinterpret_i64 (local.get $x)))", 8, |x| x.to_le_bytes().to_vec(), false),
    Op::Store("(v128.store MEM (local.get $a) (i64x2.splat (local.get $x)))", 16, |x| [x.to_le_bytes(), x.to_le_bytes()].concat(), false),
    Op::Store("(v128.store16_lane MEM 3 (local.get $a) (i64x2.splat (local.get $x)))", 2, |x| x.to_le_bytes()[6..].to_vec(), false),
    Op::Store("(v128.store64_lane MEM 1 (local.get $a) (i64x2.splat (local.get $x)))", 8, |x| x.to_le_bytes().to_vec(), false),
    Op::Store("(i64.atomic.store MEM (local.get $a) (local.get $x))", 8, |x| x.to_le_bytes().to_vec(), true),
    Op::Store("(i32.atomic.store8 MEM (local.get $a) (i32.wrap_i64 (local.get $x)))", 1, |x| x.to_le_bytes()[..1].to_vec(), true),
];

/// How a module's memory is made, and how the compiler bounds it.
#[derive(Clone, Copy, Debug)]
struct Way {
    name: &'static str,
    /// The memory is the embedder's, shared; or the module's own.
    shared: bool,
    config: fn() -> Config,
}

fn ways() -> Vec<Way> {
    let base = || Config { threads: 1, ..Default::default() };
    vec![
        Way { name: "wasm32, as the engine chooses", shared: false, config: base },
        Way { name: "wasm32, guard pages", shared: false, config: || Config { guard_pages: true, threads: 1, ..Default::default() } },
        Way { name: "wasm32, explicit checks", shared: false, config: || Config { guard_pages: false, threads: 1, ..Default::default() } },
        Way { name: "wasm32, guard pages, no Spectre mask", shared: false, config: || Config { guard_pages: true, unguarded: true, threads: 1, ..Default::default() } },
        Way { name: "wasm32, explicit checks, no Spectre mask", shared: false, config: || Config { guard_pages: false, unguarded: true, threads: 1, ..Default::default() } },
        Way { name: "wasm32, metered", shared: false, config: || Config { metered: true, threads: 1, ..Default::default() } },
        Way { name: "wasm32, debug", shared: false, config: || Config { debug: true, guard_pages: false, address_map: true, threads: 1, ..Default::default() } },
        Way { name: "wasm32, shared, guard pages", shared: true, config: || Config { guard_pages: true, interruptible: true, threads: 1, ..Default::default() } },
        Way { name: "wasm32, shared, sparse", shared: true, config: || Config { guard_pages: true, sparse: true, threads: 1, ..Default::default() } },
    ]
}

/// An offset an instruction may carry: small ones, the ends of a page and
/// of 4 GiB.
fn offset(rng: &mut Rng) -> u64 {
    let near = |rng: &mut Rng, at: u64| at.wrapping_add(rng.below(40)).wrapping_sub(20);
    match rng.below(7) {
        0 | 1 => 0,
        2 => rng.below(64),
        3 => near(rng, PAGE),
        4 => rng.below(6 * PAGE),
        5 => near(rng, 1 << 32).min(u32::MAX as u64),
        _ => u32::MAX as u64 - rng.below(16),
    }
}

/// An address to call with: at and around what `around` names.
fn address(rng: &mut Rng, len: u64, off: u64) -> u64 {
    let near = |rng: &mut Rng, at: u64| at.wrapping_add(rng.below(48)).wrapping_sub(24);
    let a = match rng.below(11) {
        0 => rng.below(len.max(1)),
        1 | 2 => near(rng, len),
        // Where this function's offset brings it to the end.
        3 | 4 | 5 => near(rng, len.wrapping_sub(off)),
        6 => near(rng, 0),
        7 => near(rng, 1 << 32),
        8 => near(rng, (1u64 << 32).wrapping_sub(off)),
        9 => near(rng, 0u64.wrapping_sub(off)),
        _ => rng.next(),
    };
    a as u32 as u64
}

struct Module {
    text: String,
    /// Each function's operation, its offset and its constant.
    functions: Vec<(Op, u64, u64)>,
    first: u64,
    most: u64,
}

fn module(rng: &mut Rng, way: Way) -> Module {
    let (first, most) = (1 + rng.below(3), 3 + rng.below(4));
    let sparse = (way.config)().sparse;
    // A sparse memory is a whole wasm32 address space, grown as it likes.
    let most = if sparse { 65536 } else { most };
    let memory = match way.shared {
        true => format!("(import \"env\" \"memory\" (memory {first} {most} shared))"),
        false => format!("(memory {first} {most})"),
    };
    let mut text = format!("(module {memory}\n");
    let mut functions = vec![];
    for n in 0..24 {
        let (op, off) = match rng.below(10) {
            0..=3 => (rng.pick(LOADS), offset(rng)),
            4..=6 => (rng.pick(STORES), offset(rng)),
            7 => (rng.pick(&[Op::Add, Op::Exchange]), offset(rng)),
            8 => (Op::Fill, 0),
            _ => (Op::Copy, 0),
        };
        // (Bulk operations take their length as a constant.)
        let constant = match rng.below(5) {
            0 => 0,
            1 => rng.below(64),
            2 => PAGE - 8 + rng.below(16),
            3 => rng.below(3 * PAGE),
            _ => rng.next() as u32 as u64,
        };
        let mem = match off {
            0 => String::new(),
            off => format!("offset={off}"),
        };
        let n_of = |c: u64| format!("(i32.const {})", c as u32 as i32 as i64);
        let body = match op {
            Op::Load(t, ..) | Op::Store(t, ..) => {
                let t = t.replace("FOLD", FOLD).replace("MEM", &mem);
                if matches!(op, Op::Store(..)) { format!("{t} (i64.const 0)") } else { t }
            }
            Op::Add => format!("(i64.extend_i32_u (i32.atomic.rmw.add {mem} (local.get $a) (i32.wrap_i64 (local.get $x))))"),
            Op::Exchange => format!("(i64.extend_i32_u (i32.atomic.rmw.cmpxchg {mem} (local.get $a) (i32.const 0) (i32.wrap_i64 (local.get $x))))"),
            Op::Fill => format!("(memory.fill (local.get $a) (i32.wrap_i64 (local.get $x)) {}) (i64.const 0)", n_of(constant)),
            Op::Copy => {
                let from = "(i32.wrap_i64 (local.get $x))";
                format!("(memory.copy (local.get $a) {from} {}) (i64.const 0)", n_of(constant))
            }
        };
        text += &format!("  (func (export \"f{n}\") (param $a i32) (param $x i64) (result i64) (local $v v128) {body})\n");
        functions.push((op, off, constant));
    }
    let grown = "(i64.extend_i32_s (memory.grow (i32.wrap_i64 (local.get $x))))";
    text += &format!("  (func (export \"grow\") (param $a i32) (param $x i64) (result i64) {grown}))\n");
    Module { text, functions, first, most }
}

/// What the model says a call does: the result, or a trap. The model's
/// memory is changed as the call changes the program's.
fn model(memory: &mut Vec<u8>, (op, off, constant): (Op, u64, u64), a: u64, x: u64) -> Option<u64> {
    let len = (memory.len() as i64 + WRONG.with(|w| w.get())) as u128;
    // An access of `n` bytes at `a + off`, where it is inside.
    let at = |n: u64| {
        let start = a as u128 + off as u128;
        (start + n as u128 <= len).then_some(start as usize)
    };
    let aligned = |n: u64, atomic: bool| !atomic || (a as u128 + off as u128) % n as u128 == 0;
    match op {
        Op::Load(_, n, value, atomic) => {
            let at = at(n).filter(|_| aligned(n, atomic))?;
            // (Outside the real memory only when the model is made wrong.)
            Some(memory.get(at..at + n as usize).map_or(0, value))
        }
        Op::Store(_, n, bytes, atomic) => {
            let at = at(n).filter(|_| aligned(n, atomic))?;
            if let Some(to) = memory.get_mut(at..at + n as usize) {
                to.copy_from_slice(&bytes(x));
            }
            Some(0)
        }
        Op::Add | Op::Exchange => {
            let at = at(4).filter(|_| aligned(4, true))?;
            let old = le(&memory[at..at + 4]) as u32;
            let new = match op {
                Op::Add => old.wrapping_add(x as u32),
                _ if old == 0 => x as u32,
                _ => old,
            };
            memory[at..at + 4].copy_from_slice(&new.to_le_bytes());
            Some(old as u64)
        }
        Op::Fill => {
            (a as u128 + constant as u128 <= len).then(|| memory[a as usize..(a + constant) as usize].fill(x as u8))?;
            Some(0)
        }
        Op::Copy => {
            let from = x as u32 as u64;
            (a as u128 + constant as u128 <= len && from as u128 + constant as u128 <= len).then_some(())?;
            memory.copy_within(from as usize..(from + constant) as usize, a as usize);
            Some(0)
        }
    }
}

/// Runs `cases` modules one way; returns how many calls stayed inside and
/// how many trapped.
fn run(way: Way, seed: u64, cases: u64) -> (u64, u64) {
    let (mut inside, mut trapped) = (0u64, 0u64);
    let mut rng = Rng(seed | 1);
    let engine = Engine::new((way.config)()).unwrap();
    let sparse = (way.config)().sparse;
    for case in 0..cases {
        let m = module(&mut rng, way);
        let wasm = wat::parse_str(&m.text).unwrap_or_else(|e| panic!("{e}\n{}", m.text));
        let compiled = engine.compile(&wasm).unwrap_or_else(|e| panic!("{}: {e:?}\n{}", way.name, m.text));
        let mut linker = Linker::<()>::new();
        if way.shared {
            let memory = match sparse {
                true => SharedMemory::sparse32(m.first),
                false => SharedMemory::new(m.first, m.most),
            };
            linker.memory(memory.unwrap());
        }
        let mut i = linker.instantiate(&compiled, ()).unwrap();
        let mut memory = vec![0u8; (m.first * PAGE) as usize];
        // The memory starts as something: a store at every 13th byte.
        let said = |what: &str, a: u64, x: u64| format!("{}, seed {seed}, module {case}, {what}({a:#x}, {x:#x})", way.name);
        for step in 0..400 {
            // Now and then it grows, and what grows is zeros.
            if rng.below(40) == 0 {
                let by = rng.pick(&[0u64, 1, 1, 2, 70000]);
                let pages = memory.len() as u64 / PAGE;
                // (A sparse memory is kept small here: it would grow to 4 GiB.)
                let fits = pages + by <= if sparse { 8 } else { m.most };
                if sparse && !fits {
                    continue;
                }
                let x = by as u32 as u64;
                let got = i.call::<_, i64>("grow", (0u32, x));
                let want = if fits { pages as i64 } else { -1 };
                assert_eq!(got.ok(), Some(want), "{}", said("grow", 0, by));
                if fits {
                    memory.resize(((pages + by) * PAGE) as usize, 0);
                }
                continue;
            }
            let n = rng.below(m.functions.len() as u64) as usize;
            let f = m.functions[n];
            let a = address(&mut rng, memory.len() as u64, f.1);
            let x = match rng.below(4) {
                0 => rng.below(memory.len() as u64),
                1 => (memory.len() as u64).wrapping_sub(f.2).wrapping_add(rng.below(8)).wrapping_sub(4),
                _ => rng.next(),
            };
            let name = format!("f{n}");
            let got = i.call::<_, u64>(&name, (a as u32, x));
            let want = model(&mut memory, f, a, x);
            let what = || format!("{}\n  {:?} offset {:#x} constant {:#x}, memory of {:#x} bytes", said(&name, a, x), f.0, f.1, f.2, memory.len());
            match (&got, want) {
                (Ok(got), Some(want)) => {
                    assert_eq!(*got, want, "{}", what());
                    inside += 1;
                }
                (Err(_), None) => trapped += 1,
                (Ok(got), None) => panic!("an access outside the memory did not trap (it gave {got:#x}): {}", what()),
                (Err(e), Some(_)) => panic!("an access inside the memory trapped ({e:?}): {}", what()),
            }
            // The memory is the model's, all of it, now and then and at
            // the end; and its size is.
            if step % 97 == 0 || step == 399 {
                let actual = i.memory();
                assert_eq!(actual.len(), memory.len(), "{}", what());
                let mut bytes = vec![0u8; memory.len()];
                actual.read(0, &mut bytes).unwrap();
                if let Some(at) = (0..bytes.len()).find(|&at| bytes[at] != memory[at]) {
                    panic!("the memory is not the model's at {at:#x} ({:#x}, not {:#x}) after: {}", bytes[at], memory[at], what());
                }
            }
        }
    }
    (inside, trapped)
}

/// The model itself is checked: a model that calls the last byte outside,
/// or the first byte past the end inside, must be found out. (A fuzzer
/// that cannot fail finds nothing.)
#[test]
fn a_wrong_model_is_found_out() {
    for wrong in [-1i64, 1] {
        WRONG.with(|w| w.set(wrong));
        let way = ways()[0];
        let found = std::panic::catch_unwind(|| run(way, 0x5eed, 20));
        WRONG.with(|w| w.set(0));
        assert!(found.is_err(), "a model wrong by {wrong} byte was not noticed");
    }
}

thread_local! {
    /// How many bytes longer the model thinks the memory is, for the test
    /// above; 0 everywhere else.
    static WRONG: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
}

#[test]
fn random_accesses_at_every_edge_trap_or_stay_inside() {
    let cases = std::env::var("ZAP_FUZZ_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(40);
    let seed = std::env::var("ZAP_FUZZ_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(0x5eed_0f_2e05);
    for way in ways() {
        let (inside, trapped) = run(way, seed, cases);
        println!("{:42} {inside:7} inside, {trapped:7} trapped", way.name);
        // Both sides of the edge were met, many times.
        assert!(inside > cases * 20 && trapped > cases * 20, "{}: {inside} inside, {trapped} trapped", way.name);
    }
}

/// One step of a function that makes several accesses through one local.
#[derive(Clone, Copy, Debug)]
enum Step {
    /// A load of so many bytes at the local plus an offset.
    Load(u64, u64),
    /// A store of so many bytes of the value there.
    Store(u64, u64),
    /// The local moves by so much.
    Move(i32),
    /// Two paths that meet again.
    Label,
}

/// Several accesses through one local: where an access shows that the
/// memory reaches so far from the local, the compiler leaves a later
/// store's own check of its last byte out, and it keeps the local's
/// address. Each such function is a random run of loads, stores, moves
/// of the local and labels, called at the edge of the memory: the first
/// access outside must trap, with what the stores before it wrote in the
/// memory and nothing of the store that trapped.
#[test]
fn runs_of_accesses_through_one_local_trap_or_stay_inside() {
    let cases = std::env::var("ZAP_FUZZ_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(40u64);
    let seed = std::env::var("ZAP_FUZZ_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(0x5e_ed0f_2e05u64);
    for way in ways().into_iter().filter(|w| !w.shared) {
        let mut rng = Rng(seed | 1);
        let engine = Engine::new((way.config)()).unwrap();
        let (mut inside, mut trapped) = (0u64, 0u64);
        for case in 0..cases {
            let pages = 1 + rng.below(2);
            let mut text = format!("(module (memory {pages})\n");
            let mut functions = vec![];
            for n in 0..16 {
                let mut steps = vec![];
                for _ in 0..4 + rng.below(4) {
                    let bytes = rng.pick(&[1u64, 2, 4, 4, 8, 8]);
                    let off = match rng.below(8) {
                        0..=2 => 0,
                        3..=5 => rng.below(24),
                        6 => 240 + rng.below(32),
                        _ => 4080 + rng.below(32),
                    };
                    steps.push(match rng.below(10) {
                        0..=3 => Step::Load(bytes, off),
                        4..=7 => Step::Store(bytes, off),
                        8 => Step::Move(rng.below(25) as i32 - 8),
                        _ => Step::Label,
                    });
                }
                let mut body = String::from("(local.set $p (local.get $a))\n");
                for step in &steps {
                    let width = |n: u64| match n {
                        8 => String::new(),
                        n => format!("{}", n * 8),
                    };
                    body += &match *step {
                        Step::Load(8, off) => format!("(local.set $r (i64.xor (i64.rotl (local.get $r) (i64.const 7)) (i64.load offset={off} (local.get $p))))\n"),
                        Step::Load(n, off) => format!("(local.set $r (i64.xor (i64.rotl (local.get $r) (i64.const 7)) (i64.load{}_u offset={off} (local.get $p))))\n", width(n)),
                        Step::Store(n, off) => format!("(i64.store{} offset={off} (local.get $p) (local.get $x))\n", width(n)),
                        Step::Move(by) => format!("(local.set $p (i32.add (local.get $p) (i32.const {by})))\n"),
                        Step::Label => "(block (br_if 0 (i64.eqz (local.get $x))) (local.set $r (i64.add (local.get $r) (i64.const 1))))\n".to_string(),
                    };
                }
                // (In a loop every local used is kept in a register.)
                let body = if n % 2 == 0 { format!("(loop {body})") } else { body };
                text += &format!("(func (export \"f{n}\") (param $a i32) (param $x i64) (result i64) (local $p i32) (local $r i64)\n{body} (local.get $r))\n");
                functions.push(steps);
            }
            text += ")";
            let wasm = wat::parse_str(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
            let compiled = engine.compile(&wasm).unwrap_or_else(|e| panic!("{}: {e:?}\n{text}", way.name));
            let mut i = Linker::<()>::new().instantiate(&compiled, ()).unwrap();
            let mut memory = vec![0u8; (pages * PAGE) as usize];
            for step in 0..300 {
                let n = rng.below(functions.len() as u64) as usize;
                let steps = &functions[n];
                // At the end of the memory as one of its accesses sees it.
                let off = match steps[rng.below(steps.len() as u64) as usize] {
                    Step::Load(_, off) | Step::Store(_, off) => off,
                    _ => 0,
                };
                let a = match rng.below(6) {
                    0 => rng.below(memory.len() as u64),
                    _ => (memory.len() as u64 - off + rng.below(40)).wrapping_sub(28) as u32 as u64,
                };
                let x = if rng.below(8) == 0 { 0 } else { rng.next() | 1 };
                let got = i.call::<_, u64>(&format!("f{n}"), (a as u32, x));
                let (mut p, mut r, mut want) = (a as u32, 0u64, true);
                for s in steps {
                    let at = |n: u64, off: u64| {
                        let start = p as u64 + off;
                        (start + n <= memory.len() as u64).then_some(start as usize)
                    };
                    match *s {
                        Step::Load(n, off) => match at(n, off) {
                            Some(at) => r = r.rotate_left(7) ^ le(&memory[at..at + n as usize]),
                            None => want = false,
                        },
                        Step::Store(n, off) => match at(n, off) {
                            Some(at) => memory[at..at + n as usize].copy_from_slice(&x.to_le_bytes()[..n as usize]),
                            None => want = false,
                        },
                        Step::Move(by) => p = p.wrapping_add(by as u32),
                        Step::Label => r = r.wrapping_add((x != 0) as u64),
                    }
                    if !want {
                        break;
                    }
                }
                let what = || format!("{}, seed {seed}, module {case}, f{n}({a:#x}, {x:#x}), memory of {:#x} bytes\n  {steps:?}", way.name, memory.len());
                match (&got, want) {
                    (Ok(got), true) => {
                        assert_eq!(*got, r, "{}", what());
                        inside += 1;
                    }
                    (Err(_), false) => trapped += 1,
                    (Ok(got), false) => panic!("an access outside the memory did not trap (it gave {got:#x}): {}", what()),
                    (Err(e), true) => panic!("an access inside the memory trapped ({e:?}): {}", what()),
                }
                // The end of the memory is the model's after every call,
                // and all of it now and then.
                let from = if step % 53 == 0 || step == 299 { 0 } else { memory.len() - 8192 };
                let mut bytes = vec![0u8; memory.len() - from];
                i.memory().read(from as u64, &mut bytes).unwrap();
                if let Some(at) = (0..bytes.len()).find(|&at| bytes[at] != memory[from + at]) {
                    panic!("the memory is not the model's at {:#x} ({:#x}, not {:#x}) after: {}", from + at, bytes[at], memory[from + at], what());
                }
            }
        }
        println!("{:42} {inside:7} inside, {trapped:7} trapped", way.name);
        assert!(inside > cases * 20 && trapped > cases * 20, "{}: {inside} inside, {trapped} trapped", way.name);
    }
}

/// A module whose one function is `body` (with its locals), of type
/// (i32) -> (), with a memory of one page.
fn with_body(body: &[u8]) -> Vec<u8> {
    use wasm_encoder::*;
    let mut module = Module::new();
    let mut types = TypeSection::new();
    types.ty().function([ValType::I32], []);
    let mut functions = FunctionSection::new();
    functions.function(0);
    let mut memories = MemorySection::new();
    memories.memory(MemoryType { minimum: 1, maximum: Some(1), memory64: false, shared: false, page_size_log2: None });
    let mut exports = ExportSection::new();
    exports.export("f", ExportKind::Func, 0);
    let mut code = CodeSection::new();
    code.raw(body);
    module.section(&types).section(&functions).section(&memories).section(&exports).section(&code);
    module.finish()
}

/// An access may be written with a memory's number (multi-memory: bit 6 of
/// its flags) or, an atomic one, an ordering (bit 4). The console has one
/// memory and neither proposal, and the compiler reads an access's bytes
/// itself: so a module written so must be refused, not compiled with the
/// number read as the offset and the offset as a vector's lane.
#[test]
fn an_access_written_for_another_memory_or_with_an_ordering_is_refused() {
    let engine = Engine::new(Config { threads: 1, ..Default::default() }).unwrap();
    let v128_zero: Vec<u8> = [vec![0xfd, 0x0c], vec![0; 16]].concat();
    let body = |access: &[u8]| [&[0u8][..], access, &[0x0b]].concat();
    // As it is written without either: compiled, and runs.
    let plain = body(&[&[0x20, 0][..], &v128_zero, &[0xfd, 0x57, 0x03, 0x10, 0x00, 0x1a]].concat());
    let module = engine.compile(&with_body(&plain)).expect("the plain form");
    let mut i = Linker::<()>::new().instantiate(&module, ()).unwrap();
    i.call::<_, ()>("f", 0u32).unwrap();
    assert!(i.call::<_, ()>("f", 65536u32 - 16 - 7).is_err());
    let refused: [(&str, Vec<u8>); 4] = [
        // v128.load64_lane, memory 0 named, offset 16, lane 0.
        ("a lane load with a memory's number", [&[0x20, 0][..], &v128_zero, &[0xfd, 0x57, 0x43, 0x00, 0x10, 0x00, 0x1a]].concat()),
        // i32.load, memory 0 named, offset 16.
        ("a load with a memory's number", vec![0x20, 0, 0x28, 0x42, 0x00, 0x10, 0x1a]),
        // i32.store, memory 0 named.
        ("a store with a memory's number", vec![0x20, 0, 0x41, 0, 0x36, 0x42, 0x00, 0x10]),
        // i32.atomic.load with an ordering.
        ("an atomic load with an ordering", vec![0x20, 0, 0xfe, 0x10, 0x12, 0x00, 0x10, 0x1a]),
    ];
    for (what, access) in refused {
        assert!(engine.compile(&with_body(&body(&access))).is_err(), "{what} was compiled");
    }
}
