// AWFY Towers in idiomatic Rust: piles are `Option<Box<Disk>>` stacks; a move takes the
// top node off one pile and links it onto another.
struct Disk {
    size: i64,
    next: Option<Box<Disk>>,
}

struct Towers {
    piles: [Option<Box<Disk>>; 3],
    moves: i64,
}

impl Towers {
    fn push_disk(&mut self, mut d: Box<Disk>, pile: usize) {
        if let Some(top) = &self.piles[pile] {
            if d.size >= top.size {
                panic!("cannot put a big disk on a smaller one");
            }
        }
        d.next = self.piles[pile].take();
        self.piles[pile] = Some(d);
    }

    fn pop_disk(&mut self, pile: usize) -> Box<Disk> {
        let mut top = self.piles[pile].take().expect("attempting to remove a disk from an empty pile");
        self.piles[pile] = top.next.take();
        top
    }

    fn move_top(&mut self, from: usize, to: usize) {
        let d = self.pop_disk(from);
        self.push_disk(d, to);
        self.moves += 1;
    }

    fn move_disks(&mut self, disks: i64, from: usize, to: usize) {
        if disks == 1 {
            self.move_top(from, to);
        } else {
            let other = 3 - from - to;
            self.move_disks(disks - 1, from, other);
            self.move_top(from, to);
            self.move_disks(disks - 1, other, to);
        }
    }
}

fn benchmark() -> i64 {
    let mut t = Towers { piles: [None, None, None], moves: 0 };
    for i in (0..=12).rev() {
        t.push_disk(Box::new(Disk { size: i, next: None }), 0);
    }
    t.move_disks(13, 0, 1);
    t.moves
}

fn main() {
    let iters: i64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(1);
    let mut r = 0;
    for _ in 0..iters {
        r = benchmark();
        if r != 8191 {
            println!("wrong: {}", r);
            return;
        }
    }
    println!("{}", r);
}
