// AWFY Permute in idiomatic Rust: the array and the counter are passed as `&mut`.
fn swap(v: &mut [i64], i: usize, j: usize) {
    let t = v[i];
    v[i] = v[j];
    v[j] = t;
}

fn permute(v: &mut Vec<i64>, count: &mut i64, n: usize) {
    *count += 1;
    if n != 0 {
        let n1 = n - 1;
        permute(v, count, n1);
        let mut i = n1 as i64;
        while i >= 0 {
            swap(v, n1, i as usize);
            permute(v, count, n1);
            swap(v, n1, i as usize);
            i -= 1;
        }
    }
}

fn benchmark() -> i64 {
    let mut count = 0;
    let mut v = vec![0i64; 6];
    permute(&mut v, &mut count, 6);
    count
}

fn main() {
    let iters: i64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(1);
    let mut r = 0;
    for _ in 0..iters {
        r = benchmark();
        if r != 8660 {
            println!("wrong: {}", r);
            return;
        }
    }
    println!("{}", r);
}
