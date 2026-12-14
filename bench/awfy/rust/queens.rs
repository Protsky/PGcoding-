// AWFY Queens in idiomatic Rust: the board is a struct of `Vec<bool>`s, mutated through
// `&mut self` while backtracking.
struct Board {
    rows: Vec<bool>,
    maxs: Vec<bool>,
    mins: Vec<bool>,
    queen: Vec<i64>,
}

impl Board {
    fn new() -> Board {
        Board { rows: vec![true; 8], maxs: vec![true; 16], mins: vec![true; 16], queen: vec![-1; 8] }
    }

    fn free(&self, r: usize, c: usize) -> bool {
        self.rows[r] && self.maxs[c + r] && self.mins[c + 7 - r]
    }

    fn set(&mut self, r: usize, c: usize, v: bool) {
        self.rows[r] = v;
        self.maxs[c + r] = v;
        self.mins[c + 7 - r] = v;
    }

    fn place(&mut self, c: usize) -> bool {
        for r in 0..8 {
            if self.free(r, c) {
                self.queen[r] = c as i64;
                self.set(r, c, false);
                if c == 7 {
                    return true;
                }
                if self.place(c + 1) {
                    return true;
                }
                self.set(r, c, true);
            }
        }
        false
    }
}

fn queens() -> bool {
    Board::new().place(0)
}

fn benchmark() -> bool {
    let mut ok = true;
    for _ in 0..10 {
        ok = ok && queens();
    }
    ok
}

fn main() {
    let iters: i64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(1);
    let mut r = false;
    for _ in 0..iters {
        r = benchmark();
        if !r {
            println!("wrong");
            return;
        }
    }
    println!("{}", r);
}
