// AWFY Sieve in idiomatic Rust: the flags are a `Vec<bool>` passed as `&mut [bool]`.
fn sieve(flags: &mut [bool], size: usize) -> i64 {
    let mut count = 0;
    for i in 2..=size {
        if flags[i - 1] {
            count += 1;
            let mut k = i + i;
            while k <= size {
                flags[k - 1] = false;
                k += i;
            }
        }
    }
    count
}

fn benchmark() -> i64 {
    let mut flags = vec![true; 5000];
    sieve(&mut flags, 5000)
}

fn main() {
    let iters: i64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(1);
    let mut r = 0;
    for _ in 0..iters {
        r = benchmark();
        if r != 669 {
            println!("wrong: {}", r);
            return;
        }
    }
    println!("{}", r);
}
