//! The same kernels as the host compiler builds them: `name count ns checksum`
//! per line, the best of five runs.
use std::time::Instant;

fn main() {
    let only: Vec<String> = std::env::args().skip(1).collect();
    for &(name, kernel, count) in zap_kernels::KERNELS {
        if !only.is_empty() && !only.iter().any(|n| n == name) {
            continue;
        }
        let mut best = u128::MAX;
        let mut sum = 0;
        for _ in 0..5 {
            let start = Instant::now();
            sum = kernel(std::hint::black_box(count));
            best = best.min(start.elapsed().as_nanos());
        }
        println!("{name} {count} {best} {sum}");
    }
}
