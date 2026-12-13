use std::collections::HashMap;
fn main() {
    let n: i64 = 1_000_000;
    let mut m: HashMap<i64, i64> = HashMap::new();
    let mut seed: i64 = 42;
    for i in 0..n {
        seed = (seed * 1103515245 + 12345) % 2147483648;
        m.insert(seed % (n * 2), i);
    }
    let (mut hits, mut sum) = (0, 0);
    for i in 0..n * 2 {
        if let Some(v) = m.get(&i) {
            hits += 1;
            sum += v % 1000;
        }
    }
    println!("{} {} {}", m.len(), hits, sum);
}
