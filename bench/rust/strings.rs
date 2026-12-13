use std::fmt::Write;
fn main() {
    let n = 300_000;
    let mut text = String::new();
    for i in 0..n {
        writeln!(text, "item{},{},name_{}", i, i * 7 % 1000, i % 97).unwrap();
    }
    let (mut total, mut long_names) = (0i64, 0);
    for line in text.lines() {
        let f: Vec<&str> = line.split(',').collect();
        total += f[1].parse::<i64>().unwrap_or(0);
        if f[2].len() > 6 {
            long_names += 1;
        }
    }
    println!("{} {} {}", text.len(), total, long_names);
}
