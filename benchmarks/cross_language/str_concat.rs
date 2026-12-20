use std::hint::black_box;

fn main() {
    let limit = black_box(10_000usize);
    let mut i = 0usize;
    let mut s = String::new();
    while i < limit {
        s.push_str(black_box("a"));
        i += 1;
    }
    println!("{i} {}", black_box(s.len()));
}
