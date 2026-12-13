fn fib(n: i64) -> i64 {
    if n < 2 { n } else { fib(n - 1) + fib(n - 2) }
}
fn main() {
    // 35 with no arguments: an input the compiler cannot see
    let n = 35 + std::env::args().count() as i64 - 1;
    println!("{}", fib(n));
}
