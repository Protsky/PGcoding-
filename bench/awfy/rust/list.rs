#![allow(dead_code)]
// AWFY List in idiomatic Rust: the lists are shared (tail returns a suffix of an
// argument and passes the same list in several places), so nodes are `Rc`.
use std::rc::Rc;

enum List {
    Nil,
    Cons(i64, Rc<List>),
}
use List::*;

fn make_list(n: i64) -> Rc<List> {
    if n == 0 { Rc::new(Nil) } else { Rc::new(Cons(n, make_list(n - 1))) }
}

fn length(l: &Rc<List>) -> i64 {
    let mut n = 0;
    let mut cur: &List = l;
    while let Cons(_, rest) = cur {
        n += 1;
        cur = rest;
    }
    n
}

fn next(l: &Rc<List>) -> Rc<List> {
    match &**l {
        Nil => l.clone(),
        Cons(_, rest) => rest.clone(),
    }
}

fn is_shorter_than(x: &List, y: &List) -> bool {
    let mut xt = x;
    let mut yt = y;
    while let Cons(_, yr) = yt {
        match xt {
            Nil => return true,
            Cons(_, xr) => xt = xr,
        }
        yt = yr;
    }
    false
}

fn tail(x: &Rc<List>, y: &Rc<List>, z: &Rc<List>) -> Rc<List> {
    if is_shorter_than(y, x) {
        tail(
            &tail(&next(x), y, z),
            &tail(&next(y), z, x),
            &tail(&next(z), x, y),
        )
    } else {
        z.clone()
    }
}

fn benchmark() -> i64 {
    length(&tail(&make_list(15), &make_list(10), &make_list(6)))
}

fn main() {
    let iters: i64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(1);
    let mut r = 0;
    for _ in 0..iters {
        r = benchmark();
        if r != 10 {
            println!("wrong: {}", r);
            return;
        }
    }
    println!("{}", r);
}
