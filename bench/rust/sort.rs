fn main() {
    let n = 3_000_000;
    let mut xs: Vec<i64> = Vec::with_capacity(0);
    let mut seed: i64 = 7;
    for _ in 0..n {
        seed = (seed * 1103515245 + 12345) % 2147483648;
        xs.push(seed);
    }
    xs.sort();
    let mut check = 0;
    let mut i = 0;
    while i < n {
        check = (check + xs[i]) % 1000000007;
        i += 1000;
    }
    println!("{} {} {}", xs[0], xs[n - 1], check);
}
