// AWFY Storage in idiomatic Rust: the tree is an enum of `Vec`s; `black_box` keeps the
// optimizer from discarding the unused tree, so the allocations really happen.
use std::hint::black_box;

struct Random {
    seed: i64,
}

impl Random {
    fn next(&mut self) -> i64 {
        self.seed = (self.seed * 1309 + 13849) & 65535;
        self.seed
    }
}

#[allow(dead_code)]
enum Tree {
    Leaf(Vec<i64>),
    Node(Vec<Tree>),
}

fn build(depth: i64, r: &mut Random, count: &mut i64) -> Tree {
    *count += 1;
    if depth == 1 {
        Tree::Leaf(vec![0; (r.next() % 10 + 1) as usize])
    } else {
        let mut kids = Vec::new();
        for _ in 0..4 {
            kids.push(build(depth - 1, r, count));
        }
        Tree::Node(kids)
    }
}

fn benchmark() -> i64 {
    let mut r = Random { seed: 74755 };
    let mut count = 0;
    let t = build(7, &mut r, &mut count);
    black_box(&t);
    count
}

fn main() {
    let iters: i64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(1);
    let mut r = 0;
    for _ in 0..iters {
        r = benchmark();
        if r != 5461 {
            println!("wrong: {}", r);
            return;
        }
    }
    println!("{}", r);
}
