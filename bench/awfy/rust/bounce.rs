// AWFY Bounce in idiomatic Rust: the balls are a `Vec<Ball>` stepped through `iter_mut`;
// the random generator is a small struct passed as `&mut`.
struct Random {
    seed: i64,
}

impl Random {
    fn next(&mut self) -> i64 {
        self.seed = (self.seed * 1309 + 13849) & 65535;
        self.seed
    }
}

struct Ball {
    x: i64,
    y: i64,
    xv: i64,
    yv: i64,
}

impl Ball {
    fn new(r: &mut Random) -> Ball {
        let x = r.next() % 500;
        let y = r.next() % 500;
        let xv = r.next() % 300 - 150;
        let yv = r.next() % 300 - 150;
        Ball { x, y, xv, yv }
    }

    fn bounce(&mut self) -> bool {
        let limit = 500;
        let mut bounced = false;
        self.x += self.xv;
        self.y += self.yv;
        if self.x > limit {
            self.x = limit;
            self.xv = -self.xv.abs();
            bounced = true;
        }
        if self.x < 0 {
            self.x = 0;
            self.xv = self.xv.abs();
            bounced = true;
        }
        if self.y > limit {
            self.y = limit;
            self.yv = -self.yv.abs();
            bounced = true;
        }
        if self.y < 0 {
            self.y = 0;
            self.yv = self.yv.abs();
            bounced = true;
        }
        bounced
    }
}

fn benchmark() -> i64 {
    let mut r = Random { seed: 74755 };
    let mut balls: Vec<Ball> = Vec::new();
    for _ in 0..100 {
        balls.push(Ball::new(&mut r));
    }
    let mut bounces = 0;
    for _ in 0..50 {
        for b in balls.iter_mut() {
            if b.bounce() {
                bounces += 1;
            }
        }
    }
    bounces
}

fn main() {
    let iters: i64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(1);
    let mut r = 0;
    for _ in 0..iters {
        r = benchmark();
        if r != 1331 {
            println!("wrong: {}", r);
            return;
        }
    }
    println!("{}", r);
}
