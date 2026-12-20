use std::hint::black_box;
use std::time::Instant;

fn run_loop(limit: i64) -> i64 {
    let mut i = 0i64;
    let mut acc = 0i64;
    while i < limit {
        acc += i % 7;
        i += 1;
    }
    acc
}

fn main() {
    let t0 = Instant::now();
    let res = run_loop(black_box(5_000_000));
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    println!("{elapsed_ms:.3}");
    println!("{res}");
}
