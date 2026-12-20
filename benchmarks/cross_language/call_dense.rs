use std::hint::black_box;
use std::time::Instant;

fn fib(n: i64) -> i64 {
    if n < 2 {
        return n;
    }
    fib(n - 1) + fib(n - 2)
}

fn main() {
    let t0 = Instant::now();
    let res = fib(black_box(28));
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    println!("{elapsed_ms:.3}");
    println!("{res}");
}
