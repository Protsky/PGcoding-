// 5M elements with no arguments: an input the compiler cannot see
fn main() {
    let n = 5_000_000 + std::env::args().count() as i64 - 1;
    let xs: Vec<i64> = (0..n).collect();
    let mut total = 0i64;
    for r in 0..10 {
        total += xs.iter().map(|&x| x * 3 + r).filter(|y| y % 2 == 0).fold(0, |acc, y| acc + y);
    }
    println!("{}", total);
}
