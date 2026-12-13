// A node without children stands for Node(Leaf, Leaf), as in the C and C++ versions.
struct Node {
    kids: Option<(Box<Node>, Box<Node>)>,
}
fn make(d: u32) -> Box<Node> {
    Box::new(Node {
        kids: if d == 0 { None } else { Some((make(d - 1), make(d - 1))) },
    })
}
fn check(t: &Node) -> i64 {
    match &t.kids {
        None => 1,
        Some((l, r)) => 1 + check(l) + check(r),
    }
}
fn main() {
    let max_depth = 18;
    println!("stretch {}", check(&make(max_depth + 1)));
    let long_lived = make(max_depth);
    let mut d = 4;
    while d <= max_depth {
        let iters = 1i64 << (max_depth - d + 4);
        let total: i64 = (0..iters).map(|_| check(&make(d))).sum();
        println!("{} trees of depth {} check {}", iters, d, total);
        d += 2;
    }
    println!("long lived {}", check(&long_lived));
}
