//! CPU-bound kernels. Each takes a work count and returns a checksum that is
//! the same on every target, so one source measures Zap's code against the
//! host compiler's and checks its results at the same time.
#![no_std]
use core::hint::black_box;

#[cfg(target_arch = "wasm32")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    core::arch::wasm32::unreachable()
}

pub type Kernel = extern "C" fn(u32) -> u64;
/// Name, entry and the work count that takes a tenth of a second or so.
pub const KERNELS: &[(&str, Kernel, u32)] = &[
    ("mix", mix, 20_000_000),
    ("sieve", sieve, 8_000),
    ("sort", sort, 600),
    ("hash", hash, 24_000_000),
    ("crc", crc, 6_000),
    ("matmul", matmul, 40_000),
    ("nbody", nbody, 60_000),
    ("saxpy", saxpy, 80_000),
    ("vec", vec, 120_000),
    ("aabb", aabb, 20_000),
    ("interp", interp, 2_000_000),
    ("calls", calls, 300_000),
    ("blocks", blocks, 1_500_000),
];

/// The name of kernel `i` in this module's memory as `length << 32 | address`,
/// or zero past the last: the list reaches the runner without a second copy.
#[unsafe(no_mangle)]
pub extern "C" fn kernel_name(i: u32) -> u64 {
    KERNELS.get(i as usize).map_or(0, |k| (k.0.len() as u64) << 32 | k.0.as_ptr() as usize as u32 as u64)
}
#[unsafe(no_mangle)]
pub extern "C" fn kernel_work(i: u32) -> u32 {
    KERNELS.get(i as usize).map_or(0, |k| k.2)
}

fn lcg(x: &mut u32) -> u32 {
    *x = x.wrapping_mul(1664525).wrapping_add(1013904223);
    *x
}

/// Integer arithmetic held in a few values across a loop.
#[unsafe(no_mangle)]
pub extern "C" fn mix(n: u32) -> u64 {
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    let mut a = 1u32;
    let mut s = 0u64;
    for i in 0..n {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        a = a.wrapping_mul(1664525).wrapping_add(i ^ x as u32);
        s = s.wrapping_add(a.rotate_left(i & 31) as u64 ^ (x >> 32));
        if a & 7 == 0 {
            s ^= x
        }
    }
    s
}

/// Byte loads and stores with a stride.
#[unsafe(no_mangle)]
pub extern "C" fn sieve(n: u32) -> u64 {
    let mut flags = [0u8; 8192];
    let mut total = 0u64;
    for round in 0..n {
        flags.fill(1);
        let mut count = 0u32;
        for i in 2..flags.len() {
            if black_box(&flags)[i] != 0 {
                count += 1;
                let mut j = i * 2;
                while j < flags.len() {
                    flags[j] = 0;
                    j += i
                }
            }
        }
        total = total.wrapping_add((count ^ round) as u64);
    }
    total
}

/// Heap sort: data-dependent branches and word loads and stores.
#[unsafe(no_mangle)]
pub extern "C" fn sort(n: u32) -> u64 {
    let mut v = [0u32; 2048];
    let mut seed = 7u32;
    let mut sum = 0u64;
    fn sift(v: &mut [u32], mut root: usize, end: usize) {
        loop {
            let mut child = root * 2 + 1;
            if child >= end {
                break;
            }
            if child + 1 < end && v[child] < v[child + 1] {
                child += 1
            }
            if v[root] >= v[child] {
                break;
            }
            v.swap(root, child);
            root = child
        }
    }
    for _ in 0..n {
        for x in v.iter_mut() {
            *x = lcg(&mut seed)
        }
        let len = v.len();
        for i in (0..len / 2).rev() {
            sift(&mut v, i, len)
        }
        for end in (1..len).rev() {
            v.swap(0, end);
            sift(&mut v, 0, end)
        }
        sum = sum.wrapping_add(v[len / 3] as u64 ^ ((v[len - 1] as u64) << 20));
    }
    sum
}

/// Open addressing: hashing and probes that miss the cache's order.
#[unsafe(no_mangle)]
pub extern "C" fn hash(n: u32) -> u64 {
    const SIZE: usize = 1 << 14;
    let mut keys = [0u32; SIZE];
    let mut values = [0u32; SIZE];
    let mut seed = 99u32;
    let mut sum = 0u64;
    for i in 0..n {
        // A key space a third of the table: most lookups after the first hit.
        let key = (lcg(&mut seed) >> 8) % (SIZE as u32 / 3) + 1;
        let mut at = (key.wrapping_mul(0x9E37_79B1) >> 18) as usize;
        loop {
            if keys[at] == key {
                values[at] = values[at].wrapping_add(i);
                break;
            }
            if keys[at] == 0 {
                keys[at] = key;
                values[at] = i;
                break;
            }
            at = (at + 1) & (SIZE - 1)
        }
        sum = sum.wrapping_add(values[at] as u64);
    }
    sum
}

/// A table lookup per byte.
#[unsafe(no_mangle)]
pub extern "C" fn crc(n: u32) -> u64 {
    let mut table = [0u32; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 }
        }
        *t = c
    }
    let mut data = [0u8; 4096];
    let mut seed = 3u32;
    for b in data.iter_mut() {
        *b = (lcg(&mut seed) >> 24) as u8
    }
    let mut sum = 0u64;
    for round in 0..n {
        data[(round as usize) & 4095] ^= round as u8;
        let mut c = !0u32;
        for &b in black_box(&data).iter() {
            c = table[((c ^ b as u32) & 255) as usize] ^ (c >> 8)
        }
        sum = sum.wrapping_add(!c as u64);
    }
    sum
}

/// Double-precision arithmetic over two-dimensional arrays.
#[unsafe(no_mangle)]
pub extern "C" fn matmul(n: u32) -> u64 {
    const N: usize = 24;
    let mut a = [[0f64; N]; N];
    let mut b = [[0f64; N]; N];
    let mut c = [[0f64; N]; N];
    for i in 0..N {
        for j in 0..N {
            a[i][j] = ((i * 7 + j * 3) % 11) as f64 * 0.125 - 0.5;
            b[i][j] = ((i * 5 + j * 13) % 17) as f64 * 0.0625 - 0.5;
        }
    }
    let mut sum = 0u64;
    for round in 0..n {
        for i in 0..N {
            for j in 0..N {
                let mut s = 0.0;
                for k in 0..N {
                    s += a[i][k] * b[k][j]
                }
                c[i][j] = s
            }
        }
        let (i, j) = (round as usize % N, (round as usize / N) % N);
        a[i][j] = c[j][i] * 0.03125;
        sum = sum.wrapping_add(c[i][j].to_bits() >> 12);
    }
    sum
}

/// Single-precision arithmetic with many values alive at once.
#[unsafe(no_mangle)]
pub extern "C" fn nbody(n: u32) -> u64 {
    const N: usize = 24;
    let mut p = [[0f32; 3]; N];
    let mut v = [[0f32; 3]; N];
    let mut seed = 5u32;
    for body in p.iter_mut() {
        for x in body.iter_mut() {
            *x = (lcg(&mut seed) >> 16) as f32 * (1.0 / 4096.0) - 8.0
        }
    }
    for _ in 0..n {
        for i in 0..N {
            let [mut ax, mut ay, mut az] = [0f32; 3];
            for j in 0..N {
                let dx = p[j][0] - p[i][0];
                let dy = p[j][1] - p[i][1];
                let dz = p[j][2] - p[i][2];
                let d2 = dx * dx + dy * dy + dz * dz + 0.25;
                let w = 1.0 / (d2 * d2);
                ax += dx * w;
                ay += dy * w;
                az += dz * w;
            }
            v[i][0] += ax * 0.001;
            v[i][1] += ay * 0.001;
            v[i][2] += az * 0.001;
        }
        for i in 0..N {
            for k in 0..3 {
                p[i][k] += v[i][k] * 0.01
            }
        }
    }
    p.iter().flatten().fold(0u64, |s, x| s.wrapping_mul(31).wrapping_add(x.to_bits() as u64))
}

/// Loops the compiler turns into SIMD where the target has it.
#[unsafe(no_mangle)]
pub extern "C" fn saxpy(n: u32) -> u64 {
    let mut x = [0f32; 1024];
    let mut y = [0f32; 1024];
    for i in 0..1024 {
        x[i] = (i % 29) as f32 * 0.25 - 3.0;
        y[i] = (i % 31) as f32 * 0.125 - 2.0;
    }
    let mut sum = 0u64;
    for round in 0..n {
        let a = ((round & 15) as f32 - 7.5) * 0.001;
        let (x, y) = (black_box(&x), black_box(&mut y));
        for i in 0..1024 {
            y[i] = (y[i] + a * x[i]) * 0.999
        }
        let mut mask = 0u32;
        for v in y.iter() {
            mask = mask.wrapping_add(v.to_bits() >> 9)
        }
        sum = sum.wrapping_add(mask as u64);
    }
    sum
}

/// The square root as one instruction: `core` has no `f32::sqrt`.
#[inline(always)]
#[allow(unused_unsafe)]
fn sqrt(x: f32) -> f32 {
    #[cfg(target_arch = "wasm32")]
    return {
        use core::arch::wasm32::*;
        f32x4_extract_lane::<0>(f32x4_sqrt(f32x4_splat(x)))
    };
    #[cfg(target_arch = "x86_64")]
    return unsafe {
        use core::arch::x86_64::*;
        _mm_cvtss_f32(_mm_sqrt_ss(_mm_set_ss(x)))
    };
    #[cfg(target_arch = "aarch64")]
    return unsafe {
        use core::arch::aarch64::*;
        vget_lane_f32::<0>(vsqrt_f32(vdup_n_f32(x)))
    };
}
// (A comparison and a choice, as a game's own `min` and `max` compile.)
#[inline(always)]
fn least(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}
#[inline(always)]
fn most(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

/// A game's vector math: points turned by a quaternion, with a square
/// root, clamps and branches on float comparisons for each.
#[unsafe(no_mangle)]
pub extern "C" fn vec(n: u32) -> u64 {
    const N: usize = 256;
    let mut p = [[0f32; 3]; N];
    let mut seed = 11u32;
    for point in p.iter_mut() {
        for x in point.iter_mut() {
            *x = (lcg(&mut seed) >> 16) as f32 * (1.0 / 4096.0) - 8.0
        }
    }
    let mut q = [0f32, 0.0, 0.0, 1.0];
    let mut sum = 0u64;
    for round in 0..n {
        // Turn a little further about an axis that changes with the round.
        let d = [0.004 + (round & 3) as f32 * 0.001, 0.003, 0.002 - (round & 1) as f32 * 0.004, 1.0];
        let r = [
            q[3] * d[0] + q[0] * d[3] + q[1] * d[2] - q[2] * d[1],
            q[3] * d[1] - q[0] * d[2] + q[1] * d[3] + q[2] * d[0],
            q[3] * d[2] + q[0] * d[1] - q[1] * d[0] + q[2] * d[3],
            q[3] * d[3] - q[0] * d[0] - q[1] * d[1] - q[2] * d[2],
        ];
        let scale = 1.0 / sqrt(r[0] * r[0] + r[1] * r[1] + r[2] * r[2] + r[3] * r[3]);
        q = [r[0] * scale, r[1] * scale, r[2] * scale, r[3] * scale];
        let (qx, qy, qz, qw) = (q[0] * 0.01, q[1] * 0.01, q[2] * 0.01, q[3]);
        let mut hits = 0u32;
        let mut far = 0f32;
        for point in black_box(&mut p).iter_mut() {
            let [x, y, z] = *point;
            // v + w t + q × t, where t = 2 q × v.
            let tx = 2.0 * (qy * z - qz * y);
            let ty = 2.0 * (qz * x - qx * z);
            let tz = 2.0 * (qx * y - qy * x);
            let mut x = x + qw * tx + (qy * tz - qz * ty);
            let mut y = y + qw * ty + (qz * tx - qx * tz) - 0.002;
            let mut z = z + qw * tz + (qx * ty - qy * tx);
            if y < -9.0 {
                y = -18.0 - y;
                hits += 1
            }
            let length = sqrt(x * x + y * y + z * z);
            if length > 12.0 {
                let shrink = 12.0 / length;
                x *= shrink;
                y *= shrink;
                z *= shrink;
                hits += 2
            }
            x = most(-10.0, least(x, 10.0));
            z = most(-10.0, least(z, 10.0));
            far = most(far, x.abs() + z.abs());
            *point = [x, y, z];
        }
        sum = sum.wrapping_mul(31).wrapping_add((hits ^ far.to_bits()) as u64 + p[round as usize % N][1].to_bits() as u64);
    }
    sum
}

/// A broad phase: boxes move, bounce off the walls, and every pair is
/// tested for overlap, by float comparisons that decide branches.
#[unsafe(no_mangle)]
pub extern "C" fn aabb(n: u32) -> u64 {
    const N: usize = 96;
    let mut lo = [[0f32; 3]; N];
    let mut hi = [[0f32; 3]; N];
    let mut speed = [[0f32; 3]; N];
    let mut seed = 23u32;
    for i in 0..N {
        for k in 0..3 {
            lo[i][k] = (lcg(&mut seed) >> 16) as f32 * (1.0 / 2560.0) - 14.0;
            hi[i][k] = lo[i][k] + 0.5 + (lcg(&mut seed) >> 24) as f32 * (1.0 / 128.0);
            speed[i][k] = (lcg(&mut seed) >> 24) as f32 * (1.0 / 1024.0) - 0.125;
        }
    }
    let mut sum = 0u64;
    for _ in 0..n {
        for i in 0..N {
            for k in 0..3 {
                let (l, h) = (lo[i][k] + speed[i][k], hi[i][k] + speed[i][k]);
                if l < -16.0 || h > 16.0 {
                    speed[i][k] = -speed[i][k]
                } else {
                    lo[i][k] = l;
                    hi[i][k] = h
                }
            }
        }
        let (lo, hi) = (black_box(&lo), black_box(&hi));
        let mut pairs = 0u32;
        let mut mix = 0u32;
        for i in 0..N {
            for j in i + 1..N {
                if lo[i][0] > hi[j][0] || hi[i][0] < lo[j][0] {
                    continue;
                }
                if lo[i][1] > hi[j][1] || hi[i][1] < lo[j][1] {
                    continue;
                }
                if lo[i][2] > hi[j][2] || hi[i][2] < lo[j][2] {
                    continue;
                }
                pairs += 1;
                mix = mix.wrapping_mul(31).wrapping_add((i * N + j) as u32)
            }
        }
        sum = sum.wrapping_add((pairs as u64) << 32 | mix as u64);
    }
    sum
}

/// A bytecode interpreter: one `switch` per instruction.
#[unsafe(no_mangle)]
pub extern "C" fn interp(n: u32) -> u64 {
    // (operation, a, b): registers are r0..r7.
    const PROGRAM: [(u8, u8, u8); 24] = [
        (0, 1, 3), (1, 2, 1), (2, 3, 2), (3, 4, 3), (4, 5, 1), (5, 6, 5),
        (6, 7, 2), (7, 1, 7), (8, 2, 6), (9, 3, 9), (10, 4, 1), (11, 5, 4),
        (12, 6, 3), (13, 7, 6), (14, 1, 5), (15, 2, 11), (16, 3, 2), (17, 4, 7),
        (18, 5, 3), (19, 6, 1), (20, 7, 4), (21, 0, 1), (22, 0, 23), (23, 0, 0),
    ];
    let program = black_box(&PROGRAM);
    let mut r = [1u64, 2, 3, 5, 8, 13, 21, 34];
    r[0] = n as u64;
    let mut pc = 0usize;
    loop {
        let (op, a, b) = program[pc];
        let (a, b) = (a as usize & 7, b as usize);
        pc += 1;
        match op {
            0 => r[a] = r[a].wrapping_add(r[b & 7]),
            1 => r[a] = r[a].wrapping_sub(r[b & 7]),
            2 => r[a] = r[a].wrapping_mul(r[b & 7] | 1),
            3 => r[a] ^= r[b & 7],
            4 => r[a] |= r[b & 7] >> 3,
            5 => r[a] = r[a].rotate_left(b as u32),
            6 => r[a] = r[a].wrapping_add(b as u64),
            7 => r[a] &= !r[b & 7] | 0xffff,
            8 => r[a] = r[a].wrapping_shl(1) ^ r[b & 7],
            9 => r[a] = r[a].rotate_right(b as u32),
            10 => r[a] = r[a].wrapping_add(r[b & 7] >> 7),
            11 => r[a] = !r[a] ^ r[b & 7],
            12 => r[a] = r[a].wrapping_sub(r[b & 7] << 2),
            13 => r[a] = r[a].wrapping_mul(0x9E37_79B9) ^ r[b & 7],
            14 => r[a] = (r[a] >> 1) ^ r[b & 7],
            15 => r[a] = r[a].wrapping_add(b as u64 * 3),
            16 => r[a] = r[a].min(r[b & 7]).wrapping_add(r[a] >> 9),
            17 => r[a] = r[a].max(r[b & 7]) ^ (r[a] << 5),
            18 => r[a] = r[a].wrapping_add(r[b & 7] ^ pc as u64),
            19 => r[a] = r[a].swap_bytes() ^ r[b & 7],
            20 => r[a] = r[a].wrapping_add((r[b & 7] as u32).count_ones() as u64),
            21 => r[0] = r[0].wrapping_sub(b as u64),
            22 => {
                if r[0] == 0 {
                    pc = b
                } else {
                    pc = 0
                }
            }
            _ => break,
        }
    }
    r[1..].iter().fold(0, |s, x| s.wrapping_mul(1099511628211) ^ x)
}

#[inline(never)]
fn fib(n: u32) -> u32 {
    if n < 2 { n } else { fib(n - 1).wrapping_add(fib(n - 2)) }
}
#[inline(never)]
fn step_add(s: u64, i: u32) -> u64 {
    s.wrapping_add(i as u64)
}
#[inline(never)]
fn step_xor(s: u64, i: u32) -> u64 {
    s.rotate_left(7) ^ i as u64
}
#[inline(never)]
fn step_mul(s: u64, i: u32) -> u64 {
    s.wrapping_mul(i as u64 | 1)
}
#[inline(never)]
fn step_mix(s: u64, i: u32) -> u64 {
    (s >> 3).wrapping_add(s << 11) ^ i as u64
}

/// Direct, recursive and indirect calls to functions too small to matter.
#[unsafe(no_mangle)]
pub extern "C" fn calls(n: u32) -> u64 {
    let steps: [fn(u64, u32) -> u64; 4] = [step_add, step_xor, step_mul, step_mix];
    let steps = black_box(&steps);
    let mut s = 0u64;
    for i in 0..n {
        s = s.wrapping_add(fib(black_box(8 + (i & 3))) as u64);
        s = steps[(i & 3) as usize](s, i);
        s = step_xor(step_add(s, i), i >> 2);
    }
    s
}

/// Blocks copied and filled, of the sizes a game's `memcpy` and `memset`
/// have: `memory.copy` and `memory.fill`, which the runtime carries out.
#[unsafe(no_mangle)]
pub extern "C" fn blocks(n: u32) -> u64 {
    const HALF: usize = 1 << 15;
    let mut bytes = [0u8; 2 * HALF];
    for (i, b) in bytes.iter_mut().enumerate() {
        *b = (i ^ (i >> 8)) as u8
    }
    let mut seed = 7u32;
    let mut sum = 0u64;
    for _ in 0..n {
        let r = lcg(&mut seed) >> 8;
        let s = lcg(&mut seed) >> 8;
        // Sixteen bytes to two thousand, most of them a few hundred.
        let len = 16 + ((r & 2047) >> ((r >> 11) & 3)) as usize;
        let from = (r >> 13) as usize % (HALF - 2064);
        let to = s as usize % (HALF - 2064);
        let (low, high) = bytes.split_at_mut(HALF);
        high[to..to + len].copy_from_slice(&low[from..from + len]);
        // One byte to a hundred and twenty-eight, most of them a few.
        let short = 1 + ((s & 127) >> ((s >> 7) & 3)) as usize;
        let at = (s >> 9) as usize % (HALF - 128);
        low[at..at + short].fill(r as u8);
        sum = sum.wrapping_add(high[to + len / 2] as u64 ^ ((low[at] as u64) << 8)).rotate_left(1);
    }
    sum
}
