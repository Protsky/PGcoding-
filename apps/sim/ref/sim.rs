// The safe Rust reference for sim (bounds-checked indexing, Vec as the stack): the same
// algorithms and floating-point operations in the same order as src/*.pg and ref/sim.c.
//   rustc -C opt-level=3 -o sim_rs ref/sim.rs
//   sim_rs bh N STEPS | heat N STEPS [r] | queue LAMBDA MU C CUSTOMERS [seed]
use std::collections::BinaryHeap;
use std::cmp::Reverse;
use std::time::Instant;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 * 1.1102230246251565e-16
    }
}

fn fnv(h: u64, v: f64) -> u64 {
    (h ^ v.to_bits()).wrapping_mul(0x100000001b3)
}

const EMPTY: i64 = -1;
const MAX_DEPTH: i64 = 40;

struct Bodies { x: Vec<f64>, y: Vec<f64>, vx: Vec<f64>, vy: Vec<f64>, ax: Vec<f64>, ay: Vec<f64>, m: Vec<f64> }

#[derive(Default)]
struct Tree {
    cx: Vec<f64>, cy: Vec<f64>, half: Vec<f64>, mass: Vec<f64>, mx: Vec<f64>, my: Vec<f64>,
    first: Vec<i64>, head: Vec<i64>, depth: Vec<i64>, next: Vec<i64>, stack: Vec<i64>,
}

impl Tree {
    fn add_node(&mut self, cx: f64, cy: f64, half: f64, depth: i64) -> i64 {
        self.cx.push(cx); self.cy.push(cy); self.half.push(half); self.mass.push(0.0);
        self.mx.push(0.0); self.my.push(0.0); self.first.push(EMPTY); self.head.push(EMPTY);
        self.depth.push(depth);
        self.cx.len() as i64 - 1
    }
    fn quadrant(&self, node: usize, x: f64, y: f64) -> i64 {
        let mut q = 0;
        if x >= self.cx[node] { q = 1; }
        if y >= self.cy[node] { q += 2; }
        q
    }
    fn split(&mut self, node: usize) {
        let h = self.half[node] * 0.5;
        let (cx, cy) = (self.cx[node], self.cy[node]);
        let d = self.depth[node] + 1;
        let f = self.add_node(cx - h, cy - h, h, d);
        self.add_node(cx + h, cy - h, h, d);
        self.add_node(cx - h, cy + h, h, d);
        self.add_node(cx + h, cy + h, h, d);
        self.first[node] = f;
    }
    fn insert(&mut self, b: &Bodies, i: usize) {
        let mut node = 0usize;
        loop {
            if self.first[node] != EMPTY {
                node = (self.first[node] + self.quadrant(node, b.x[i], b.y[i])) as usize;
            } else if self.head[node] == EMPTY || self.depth[node] >= MAX_DEPTH {
                self.next[i] = self.head[node];
                self.head[node] = i as i64;
                return;
            } else {
                let j = self.head[node] as usize;
                self.head[node] = EMPTY;
                self.split(node);
                let c = (self.first[node] + self.quadrant(node, b.x[j], b.y[j])) as usize;
                self.next[j] = EMPTY;
                self.head[c] = j as i64;
            }
        }
    }
    fn build(&mut self, b: &Bodies) {
        let n = b.x.len();
        self.cx.clear(); self.cy.clear(); self.half.clear(); self.mass.clear(); self.mx.clear();
        self.my.clear(); self.first.clear(); self.head.clear(); self.depth.clear();
        while self.next.len() < n { self.next.push(EMPTY); }
        let (mut lox, mut hix, mut loy, mut hiy) = (b.x[0], b.x[0], b.y[0], b.y[0]);
        for i in 1..n {
            let (x, y) = (b.x[i], b.y[i]);
            if x < lox { lox = x; }
            if x > hix { hix = x; }
            if y < loy { loy = y; }
            if y > hiy { hiy = y; }
        }
        let mut half = (hix - lox) * 0.5;
        if hiy - loy > hix - lox { half = (hiy - loy) * 0.5; }
        half = half * 1.0001 + 1e-9;
        self.add_node((lox + hix) * 0.5, (loy + hiy) * 0.5, half, 0);
        for i in 0..n { self.insert(b, i); }
        let mut k = self.cx.len() as i64 - 1;
        while k >= 0 {
            let ku = k as usize;
            let (mut m, mut sx, mut sy) = (0.0, 0.0, 0.0);
            let f = self.first[ku];
            if f == EMPTY {
                let mut j = self.head[ku];
                while j != EMPTY {
                    let ju = j as usize;
                    m += b.m[ju];
                    sx += b.m[ju] * b.x[ju];
                    sy += b.m[ju] * b.y[ju];
                    j = self.next[ju];
                }
            } else {
                for c in f as usize..f as usize + 4 {
                    m += self.mass[c];
                    sx += self.mass[c] * self.mx[c];
                    sy += self.mass[c] * self.my[c];
                }
            }
            self.mass[ku] = m;
            if m > 0.0 { self.mx[ku] = sx / m; self.my[ku] = sy / m; }
            k -= 1;
        }
    }
    fn accelerate(&mut self, b: &mut Bodies, theta: f64, eps: f64) {
        let n = b.x.len();
        let eps2 = eps * eps;
        let th2 = theta * theta;
        for i in 0..n {
            let (xi, yi) = (b.x[i], b.y[i]);
            let (mut ax, mut ay) = (0.0, 0.0);
            self.stack.clear();
            self.stack.push(0);
            while let Some(node) = self.stack.pop() {
                let node = node as usize;
                if self.mass[node] == 0.0 { continue; }
                let f = self.first[node];
                if f == EMPTY {
                    let mut j = self.head[node];
                    while j != EMPTY {
                        let ju = j as usize;
                        if ju != i {
                            let dx = b.x[ju] - xi;
                            let dy = b.y[ju] - yi;
                            let r2 = dx * dx + dy * dy + eps2;
                            let inv = b.m[ju] / (r2 * r2.sqrt());
                            ax += dx * inv;
                            ay += dy * inv;
                        }
                        j = self.next[ju];
                    }
                } else {
                    let dx = self.mx[node] - xi;
                    let dy = self.my[node] - yi;
                    let d2 = dx * dx + dy * dy;
                    let s = 2.0 * self.half[node];
                    if s * s < th2 * d2 {
                        let r2 = d2 + eps2;
                        let inv = self.mass[node] / (r2 * r2.sqrt());
                        ax += dx * inv;
                        ay += dy * inv;
                    } else {
                        self.stack.push(f + 3);
                        self.stack.push(f + 2);
                        self.stack.push(f + 1);
                        self.stack.push(f);
                    }
                }
            }
            b.ax[i] = ax;
            b.ay[i] = ay;
        }
    }
}

fn disc(n: usize, seed: u64) -> Bodies {
    let mut r = Rng(seed);
    let mut b = Bodies { x: vec![], y: vec![], vx: vec![], vy: vec![], ax: vec![], ay: vec![], m: vec![] };
    let m = 1.0 / n as f64;
    for _ in 0..n {
        let rad = r.unit().sqrt();
        // a direction from a point of the unit disc: + - * / and sqrt only
        let (ux, uy, s2) = loop {
            let ux = 2.0 * r.unit() - 1.0;
            let uy = 2.0 * r.unit() - 1.0;
            let s2 = ux * ux + uy * uy;
            if s2 <= 1.0 && s2 >= 1e-6 { break (ux, uy, s2); }
        };
        let (c, sn) = (ux / s2.sqrt(), uy / s2.sqrt());
        let (x, y) = (rad * c, rad * sn);
        let v = (rad + 0.05).sqrt();
        let jx = (r.unit() - 0.5) * 0.1;
        let jy = (r.unit() - 0.5) * 0.1;
        b.x.push(x); b.y.push(y);
        b.vx.push(-v * sn + jx);
        b.vy.push(v * c + jy);
        b.ax.push(0.0); b.ay.push(0.0); b.m.push(m);
    }
    b
}

fn momentum(b: &Bodies) -> (f64, f64) {
    let (mut px, mut py) = (0.0, 0.0);
    for i in 0..b.x.len() { px += b.m[i] * b.vx[i]; py += b.m[i] * b.vy[i]; }
    (px, py)
}

fn run_bh(n: usize, steps: usize, theta: f64, dt: f64, eps: f64, seed: u64) {
    let mut b = disc(n, seed);
    let (px0, py0) = momentum(&b);
    let t0 = Instant::now();
    let mut t = Tree::default();
    t.build(&b);
    t.accelerate(&mut b, theta, eps);
    let h = dt * 0.5;
    for _ in 0..steps {
        for i in 0..n {
            b.vx[i] += h * b.ax[i];
            b.vy[i] += h * b.ay[i];
            b.x[i] += dt * b.vx[i];
            b.y[i] += dt * b.vy[i];
        }
        t.build(&b);
        t.accelerate(&mut b, theta, eps);
        for i in 0..n {
            b.vx[i] += h * b.ax[i];
            b.vy[i] += h * b.ay[i];
        }
    }
    eprintln!("bh: {:.3} s", t0.elapsed().as_secs_f64());
    let (px, py) = momentum(&b);
    println!("nodes {}", t.cx.len());
    println!("momentum change {:.15} {:.15}", (px - px0).abs(), (py - py0).abs());
    let mut hh: u64 = 0xcbf29ce484222325;
    for i in 0..n { hh = fnv(hh, b.x[i]); hh = fnv(hh, b.y[i]); hh = fnv(hh, b.vx[i]); hh = fnv(hh, b.vy[i]); }
    println!("digest {}", hh as i64);
}

const PI: f64 = 3.141592653589793;

fn heat_initial(g: usize) -> Vec<f64> {
    let w = g + 2;
    let h = 1.0 / (g + 1) as f64;
    let mut u = vec![0.0; w * w];
    for i in 1..g + 1 {
        let sx = (PI * i as f64 * h).sin();
        for j in 1..g + 1 { u[i * w + j] = sx * (PI * j as f64 * h).sin(); }
    }
    u
}

fn sweep(g: usize, r: f64, src: &[f64], dst: &mut [f64]) {
    let w = g + 2;
    for i in 1..g + 1 {
        let row = i * w;
        for j in row + 1..row + g + 1 {
            let c = src[j];
            dst[j] = c + r * (src[j - 1] + src[j + 1] + src[j - w] + src[j + w] - 4.0 * c);
        }
    }
}

fn max_error(g: usize, u: &[f64], factor: f64) -> f64 {
    let s = heat_initial(g);
    let mut worst = 0.0;
    for k in 0..u.len() {
        let d = (u[k] - factor * s[k]).abs();
        if d > worst { worst = d; }
    }
    worst
}

fn run_heat(g: usize, steps: usize, r: f64) {
    let mut a = heat_initial(g);
    let mut b = a.clone();
    let t0 = Instant::now();
    let mut k = 0;
    while k + 1 < steps {
        sweep(g, r, &a, &mut b);
        sweep(g, r, &b, &mut a);
        k += 2;
    }
    if k < steps {
        sweep(g, r, &a, &mut b);
        std::mem::swap(&mut a, &mut b);
    }
    eprintln!("heat: {:.3} s", t0.elapsed().as_secs_f64());
    let mut sum = 0.0;
    let mut hh: u64 = 0xcbf29ce484222325;
    for v in &a { sum += v; hh = fnv(hh, *v); }
    let hs = 1.0 / (g + 1) as f64;
    let s = (PI * hs * 0.5).sin();
    let fd = (1.0 - 8.0 * r * s * s).powf(steps as f64);
    let fc = (-2.0 * PI * PI * steps as f64 * r * hs * hs).exp();
    println!("sum {:.12}", sum);
    println!("digest {}", hh as i64);
    println!("error vs the scheme's factor {:.15}", max_error(g, &a, fd));
    println!("error vs the continuous solution {:.9}", max_error(g, &a, fc));
}

#[derive(PartialEq, PartialOrd)]
struct F(f64);
impl Eq for F {}
impl Ord for F {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering { self.partial_cmp(o).unwrap() }
}

fn run_queue(lambda: f64, mu: f64, c: i64, customers: i64, seed: u64) {
    let warmup = customers / 20;
    let t0 = Instant::now();
    let mut r = Rng(seed);
    let mut expo = |rate: f64, r: &mut Rng| -(1.0 - r.unit()).ln() / rate;
    let mut busy: BinaryHeap<Reverse<F>> = BinaryHeap::new();
    let mut waiting: std::collections::VecDeque<f64> = std::collections::VecDeque::new();
    let mut free = c;
    let mut now = 0.0;
    let mut next_arrival = expo(lambda, &mut r);
    let (mut arrived, total, batch) = (0i64, customers + warmup, customers / 20);
    let (mut batch_sum, mut batch_n, mut sum, mut counted, mut started, mut max_queue) = (0.0, 0i64, 0.0, 0i64, 0i64, 0usize);
    let (mut busy_time, mut start_measure) = (0.0, 0.0);
    let mut batches: Vec<f64> = vec![];
    while started < total {
        let dep = match busy.peek() { Some(Reverse(F(t))) => arrived == total || *t <= next_arrival, None => false };
        let t_next = if dep { busy.peek().unwrap().0 .0 } else { next_arrival };
        if started >= warmup { busy_time += (c - free) as f64 * (t_next - now); }
        now = t_next;
        if dep {
            busy.pop();
            match waiting.pop_front() {
                Some(arrival) => {
                    if started >= warmup {
                        let w = now - arrival;
                        sum += w; counted += 1; batch_sum += w; batch_n += 1;
                        if batch_n == batch { batches.push(batch_sum / batch as f64); batch_sum = 0.0; batch_n = 0; }
                    }
                    started += 1;
                    if started == warmup { start_measure = now; }
                    busy.push(Reverse(F(now + expo(mu, &mut r))));
                }
                None => free += 1,
            }
        } else {
            arrived += 1;
            if arrived < total { next_arrival = now + expo(lambda, &mut r); }
            if free > 0 {
                free -= 1;
                if started >= warmup {
                    counted += 1; batch_n += 1;
                    if batch_n == batch { batches.push(batch_sum / batch as f64); batch_sum = 0.0; batch_n = 0; }
                }
                started += 1;
                if started == warmup { start_measure = now; }
                busy.push(Reverse(F(now + expo(mu, &mut r))));
            } else {
                waiting.push_back(now);
                if waiting.len() > max_queue { max_queue = waiting.len(); }
            }
        }
    }
    let mut m = 0.0;
    for b in &batches { m += b; }
    m /= batches.len() as f64;
    let mut v = 0.0;
    for b in &batches { v += (b - m) * (b - m); }
    let k = batches.len() as f64;
    let se = (v / (k - 1.0) / k).sqrt();
    let mean = sum / counted as f64;
    let util = busy_time / (now - start_measure) / c as f64;
    eprintln!("queue: {:.3} s", t0.elapsed().as_secs_f64());
    let a = lambda / mu;
    let (mut term, mut s) = (1.0, 0.0);
    for i in 0..c { s += term; term = term * a / (i + 1) as f64; }
    let cf = c as f64;
    let top = term * cf / (cf - a);
    let want = top / (s + top) / (cf * mu - lambda);
    let z = (mean - want) / se;
    println!("served {}, longest queue {}", counted, max_queue);
    println!("mean wait {:.6} (Erlang C {:.6}, standard error {:.6}, z {:.2})", mean, want, se, z);
    println!("utilisation {:.4} (expected {:.4})", util, lambda / mu / c as f64);
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let num = |i: usize, d: f64| a.get(i).map(|s| s.parse::<f64>().unwrap()).unwrap_or(d);
    match a.get(1).map(|s| s.as_str()) {
        Some("bh") => run_bh(num(2, 0.0) as usize, num(3, 0.0) as usize, num(4, 0.5), num(5, 0.001), num(6, 0.01), num(7, 1.0) as u64),
        Some("heat") => run_heat(num(2, 0.0) as usize, num(3, 0.0) as usize, num(4, 0.25)),
        Some("queue") => run_queue(num(2, 0.0), num(3, 0.0), num(4, 0.0) as i64, num(5, 0.0) as i64, num(6, 1.0) as u64),
        _ => { eprintln!("usage: sim_rs bh N STEPS | heat N STEPS | queue LAMBDA MU C CUSTOMERS"); std::process::exit(2) }
    }
}
