//! Interval bounds for `Float` values in the verifier.
//!
//! An [`Iv`] says that a value is a number in `[lo, hi]` (bounds are doubles, possibly
//! infinite) or, if `nan` is set, possibly NaN. Every bound is computed so that it
//! contains the **exact real** result of the operation on any operands in the input
//! intervals, not only its rounded IEEE result: the rounding error of each bound is found
//! exactly (TwoSum for `+`/`-`, a fused multiply-add for `*`, `/` and `sqrt`) and the bound
//! moves one step outward when it is not exact. A rounded result lies between the
//! roundings of the real bounds, which are themselves inside `[lo, hi]`, so the intervals
//! stay sound when the C compiler contracts `a * b + c` into a fused multiply-add and when
//! it does not. `-0.0` and `0.0` compare equal and are not told apart.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Iv {
    pub lo: f64,
    pub hi: f64,
    pub nan: bool,
}

/// Below this magnitude a product or quotient may have underflowed, which makes the
/// fused-multiply-add error term inexact: such bounds are widened without it.
const TINY: f64 = 1e-290;

impl Iv {
    pub const TOP: Iv = Iv {
        lo: f64::NEG_INFINITY,
        hi: f64::INFINITY,
        nan: true,
    };

    pub fn konst(x: f64) -> Iv {
        if x.is_nan() {
            Iv {
                lo: f64::INFINITY,
                hi: f64::NEG_INFINITY,
                nan: true,
            }
        } else {
            Iv {
                lo: x,
                hi: x,
                nan: false,
            }
        }
    }

    pub fn range(lo: f64, hi: f64, nan: bool) -> Iv {
        Iv { lo, hi, nan }
    }

    /// No number is possible (the value is NaN, or the state is contradictory).
    pub fn no_number(&self) -> bool {
        self.lo > self.hi
    }

    fn has_inf(&self) -> bool {
        !self.no_number() && (self.lo == f64::NEG_INFINITY || self.hi == f64::INFINITY)
    }

    fn has_zero(&self) -> bool {
        !self.no_number() && self.lo <= 0.0 && self.hi >= 0.0
    }

    /// Both hold.
    pub fn meet(&self, o: &Iv) -> Iv {
        Iv {
            lo: self.lo.max(o.lo),
            hi: self.hi.min(o.hi),
            nan: self.nan && o.nan,
        }
    }

    pub fn hull(&self, o: &Iv) -> Iv {
        if self.no_number() {
            return Iv {
                nan: self.nan || o.nan,
                ..*o
            };
        }
        if o.no_number() {
            return Iv {
                nan: self.nan || o.nan,
                ..*self
            };
        }
        Iv {
            lo: self.lo.min(o.lo),
            hi: self.hi.max(o.hi),
            nan: self.nan || o.nan,
        }
    }

    pub fn neg(&self) -> Iv {
        Iv {
            lo: -self.hi,
            hi: -self.lo,
            nan: self.nan,
        }
    }

    pub fn add(&self, o: &Iv) -> Iv {
        let nan = self.nan
            || o.nan
            || (self.has_inf() && o.has_inf() && {
                (self.hi == f64::INFINITY && o.lo == f64::NEG_INFINITY)
                    || (self.lo == f64::NEG_INFINITY && o.hi == f64::INFINITY)
            });
        if self.no_number() || o.no_number() {
            return Iv {
                nan,
                ..Iv::konst(f64::NAN)
            };
        }
        let lo = sum_bound(self.lo, o.lo, false);
        let hi = sum_bound(self.hi, o.hi, true);
        match (lo, hi) {
            (Some(lo), Some(hi)) => Iv { lo, hi, nan },
            _ => Iv::TOP,
        }
    }

    pub fn sub(&self, o: &Iv) -> Iv {
        self.add(&o.neg())
    }

    pub fn mul(&self, o: &Iv) -> Iv {
        let nan = self.nan
            || o.nan
            || (self.has_zero() && o.has_inf())
            || (o.has_zero() && self.has_inf());
        if self.no_number() || o.no_number() {
            return Iv {
                nan,
                ..Iv::konst(f64::NAN)
            };
        }
        corners(self, o, nan, prod_bounds)
    }

    /// `x * x` for one value `x`: never negative, and NaN only if `x` is.
    pub fn sqr(&self) -> Iv {
        if self.no_number() {
            return *self;
        }
        let m = self.mul(self);
        if self.lo >= 0.0 || self.hi <= 0.0 {
            return Iv { nan: self.nan, ..m };
        }
        Iv {
            lo: 0.0,
            hi: m.hi,
            nan: self.nan,
        }
    }

    pub fn div(&self, o: &Iv) -> Iv {
        if o.has_zero() {
            return Iv::TOP;
        }
        let nan = self.nan || o.nan || (self.has_inf() && o.has_inf());
        if self.no_number() || o.no_number() {
            return Iv {
                nan,
                ..Iv::konst(f64::NAN)
            };
        }
        corners(self, o, nan, quot_bounds)
    }

    pub fn sqrt(&self) -> Iv {
        let nan = self.nan || (!self.no_number() && self.lo < 0.0);
        if self.no_number() || self.hi < 0.0 {
            return Iv {
                nan: true,
                ..Iv::konst(f64::NAN)
            };
        }
        let (lo, _) = sqrt_bounds(self.lo.max(0.0));
        let (_, hi) = sqrt_bounds(self.hi);
        Iv { lo, hi, nan }
    }

    pub fn abs(&self) -> Iv {
        if self.no_number() {
            return *self;
        }
        let (lo, hi) = if self.lo >= 0.0 {
            (self.lo, self.hi)
        } else if self.hi <= 0.0 {
            (-self.hi, -self.lo)
        } else {
            (0.0, (-self.lo).max(self.hi))
        };
        Iv {
            lo,
            hi,
            nan: self.nan,
        }
    }

    /// A monotone function that is exact on doubles (floor, ceil, round, trunc).
    pub fn monotone(&self, f: fn(f64) -> f64) -> Iv {
        if self.no_number() {
            return *self;
        }
        Iv {
            lo: f(self.lo),
            hi: f(self.hi),
            nan: self.nan,
        }
    }

    /// A function whose results lie in `[lo, hi]` for every argument it does not turn
    /// into NaN; `nan_if_inf`: an infinite argument gives NaN (sin, cos).
    pub fn bounded(&self, lo: f64, hi: f64, nan_if_inf: bool) -> Iv {
        Iv {
            lo,
            hi,
            nan: self.nan || (nan_if_inf && self.has_inf()),
        }
    }

    /// The interval of `self` given that `self op o` evaluated to `holds`.
    pub fn constrain(&self, op: Cmp, o: &Iv, holds: bool) -> Iv {
        if !holds {
            // false: the opposite comparison holds, or one side is NaN
            if o.nan && !matches!(op, Cmp::Ne) {
                return *self;
            }
            let neg = match op {
                Cmp::Lt => Cmp::Ge,
                Cmp::Le => Cmp::Gt,
                Cmp::Gt => Cmp::Le,
                Cmp::Ge => Cmp::Lt,
                Cmp::Eq => return *self,
                Cmp::Ne => Cmp::Eq,
            };
            let r = self.constrain(neg, o, true);
            return Iv {
                nan: self.nan && op != Cmp::Ne,
                ..r
            };
        }
        if op == Cmp::Ne {
            return *self;
        }
        let (mut lo, mut hi) = (self.lo, self.hi);
        if o.no_number() {
            // a comparison with NaN is false: this state cannot happen
            return Iv {
                lo: f64::INFINITY,
                hi: f64::NEG_INFINITY,
                nan: false,
            };
        }
        match op {
            Cmp::Lt => hi = hi.min(o.hi.next_down()),
            Cmp::Le => hi = hi.min(o.hi),
            Cmp::Gt => lo = lo.max(o.lo.next_up()),
            Cmp::Ge => lo = lo.max(o.lo),
            Cmp::Eq => {
                lo = lo.max(o.lo);
                hi = hi.min(o.hi);
            }
            Cmp::Ne => unreachable!(),
        }
        Iv { lo, hi, nan: false }
    }

    /// Whether `self op o` is always true or always false.
    pub fn decide(&self, op: Cmp, o: &Iv) -> Option<bool> {
        let (a, b) = (self, o);
        if a.no_number() || b.no_number() {
            // only NaN on one side: every comparison but `!=` is false
            return Some(op == Cmp::Ne);
        }
        let numeric = !a.nan && !b.nan;
        let r = match op {
            Cmp::Lt => {
                if numeric && a.hi < b.lo {
                    Some(true)
                } else if a.lo >= b.hi {
                    Some(false)
                } else {
                    None
                }
            }
            Cmp::Le => {
                if numeric && a.hi <= b.lo {
                    Some(true)
                } else if a.lo > b.hi {
                    Some(false)
                } else {
                    None
                }
            }
            Cmp::Gt => return b.decide(Cmp::Lt, a),
            Cmp::Ge => return b.decide(Cmp::Le, a),
            Cmp::Eq => {
                if numeric && a.lo == a.hi && b.lo == b.hi && a.lo == b.lo {
                    Some(true)
                } else if a.hi < b.lo || b.hi < a.lo {
                    Some(false)
                } else {
                    None
                }
            }
            Cmp::Ne => return a.decide(Cmp::Eq, b).map(|x| !x),
        };
        r
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cmp {
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    Ne,
}

impl Cmp {
    /// `a op b` as `b flip(op) a`
    pub fn flip(self) -> Cmp {
        match self {
            Cmp::Lt => Cmp::Gt,
            Cmp::Le => Cmp::Ge,
            Cmp::Gt => Cmp::Lt,
            Cmp::Ge => Cmp::Le,
            c => c,
        }
    }
}

/// A bound for a computed `c` whose real value differs from it with sign `err` (`None`:
/// unknown): the bound itself if it is on the right side, else one step outward.
fn outward(c: f64, err: Option<f64>, upper: bool) -> f64 {
    if c == f64::INFINITY {
        // overflow: the real value is at least the largest double
        return if upper { c } else { f64::MAX };
    }
    if c == f64::NEG_INFINITY {
        return if upper { -f64::MAX } else { c };
    }
    match err {
        Some(e) if e == 0.0 => c,
        Some(e) if (e > 0.0) == upper => {
            if upper {
                c.next_up()
            } else {
                c.next_down()
            }
        }
        Some(_) => c,
        None => {
            if upper {
                c.next_up()
            } else {
                c.next_down()
            }
        }
    }
}

/// A bound of `a + b` (a lower bound if `!upper`); `None` for `inf - inf`.
fn sum_bound(a: f64, b: f64, upper: bool) -> Option<f64> {
    let s = a + b;
    if s.is_nan() {
        return None;
    }
    if a.is_infinite() || b.is_infinite() {
        return Some(s); // exact
    }
    if s.is_infinite() {
        return Some(outward(s, None, upper));
    }
    // TwoSum: the exact error of the rounded sum
    let bb = s - a;
    let err = (a - (s - bb)) + (b - bb);
    Some(outward(s, Some(err), upper))
}

/// Lower and upper bounds of the products near the corner `a * b`. At `0 * inf` (NaN,
/// which `nan` covers) the nearby products with a finite factor are 0.
fn prod_bounds(a: f64, b: f64) -> Option<(f64, f64)> {
    let p = a * b;
    if p.is_nan() {
        return Some((0.0, 0.0));
    }
    if a.is_infinite() || b.is_infinite() || a == 0.0 || b == 0.0 {
        return Some((p, p)); // exact
    }
    if p.is_infinite() || p.abs() < TINY {
        return Some((outward(p, None, false), outward(p, None, true)));
    }
    let err = a.mul_add(b, -p);
    Some((outward(p, Some(err), false), outward(p, Some(err), true)))
}

/// Lower and upper bounds of the quotients near the corner `a / b` (`b != 0`). Near
/// `inf / inf` (NaN, which `nan` covers) a finite numerator gives 0 and a finite
/// denominator gives an infinity, of the sign of the quotient.
fn quot_bounds(a: f64, b: f64) -> Option<(f64, f64)> {
    let q = a / b;
    if q.is_nan() {
        return Some(if (a > 0.0) == (b > 0.0) {
            (0.0, f64::INFINITY)
        } else {
            (f64::NEG_INFINITY, 0.0)
        });
    }
    if a.is_infinite() || b.is_infinite() || a == 0.0 {
        return Some((q, q)); // exact
    }
    if q.is_infinite() || q.abs() < TINY {
        return Some((outward(q, None, false), outward(q, None, true)));
    }
    // a = q * b + r exactly, so a / b - q = r / b
    let r = (-q).mul_add(b, a);
    let err = if b > 0.0 { r } else { -r };
    Some((outward(q, Some(err), false), outward(q, Some(err), true)))
}

fn sqrt_bounds(x: f64) -> (f64, f64) {
    let s = x.sqrt();
    if x == 0.0 || x.is_infinite() {
        return (s, s);
    }
    let r = (-s).mul_add(s, x);
    (outward(s, Some(r), false), outward(s, Some(r), true))
}

/// The hull of a bilinear operation over the four corners (corners that are NaN, such as
/// `0 * inf`, are covered by `nan`).
fn corners(a: &Iv, b: &Iv, nan: bool, f: fn(f64, f64) -> Option<(f64, f64)>) -> Iv {
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for x in [a.lo, a.hi] {
        for y in [b.lo, b.hi] {
            if let Some((l, h)) = f(x, y) {
                lo = lo.min(l);
                hi = hi.max(h);
            }
        }
    }
    Iv { lo, hi, nan }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contains(iv: &Iv, x: f64) -> bool {
        if x.is_nan() {
            iv.nan
        } else {
            !iv.no_number() && iv.lo <= x && x <= iv.hi
        }
    }

    /// Every decision about a result interval agrees with an actual result.
    fn decisions_agree(iv: &Iv, r: f64, against: &[f64]) {
        for &z in against {
            for op in [Cmp::Lt, Cmp::Le, Cmp::Gt, Cmp::Ge, Cmp::Eq, Cmp::Ne] {
                let truth = match op {
                    Cmp::Lt => r < z,
                    Cmp::Le => r <= z,
                    Cmp::Gt => r > z,
                    Cmp::Ge => r >= z,
                    Cmp::Eq => r == z,
                    Cmp::Ne => r != z,
                };
                if let Some(d) = iv.decide(op, &Iv::konst(z)) {
                    assert_eq!(d, truth, "{:?} {:?} {}: actual {}", iv, op, z, r);
                }
            }
        }
    }

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
            z ^ (z >> 31)
        }
        fn float(&mut self) -> f64 {
            match self.next() % 10 {
                0 | 1 => [
                    0.0,
                    -0.0,
                    f64::INFINITY,
                    f64::NEG_INFINITY,
                    f64::MAX,
                    f64::MIN_POSITIVE,
                    5e-324,
                    1.0,
                ][(self.next() % 8) as usize],
                2 => f64::from_bits(self.next()),
                3..=4 => (self.next() % 2001) as f64 / 8.0 - 125.0,
                _ => {
                    let m = (self.next() >> 11) as f64 / (1u64 << 53) as f64;
                    let e = (self.next() % 80) as i32 - 40;
                    let s = if self.next() % 2 == 0 { 1.0 } else { -1.0 };
                    s * m * 10f64.powi(e)
                }
            }
        }
        fn interval(&mut self) -> (Iv, Vec<f64>) {
            let (mut a, mut b) = (self.float(), self.float());
            while a.is_nan() {
                a = self.float();
            }
            while b.is_nan() {
                b = self.float();
            }
            if a > b {
                std::mem::swap(&mut a, &mut b);
            }
            if self.next() % 8 == 0 {
                // degenerate and infinite intervals
                let inf = f64::INFINITY;
                (a, b) = [
                    (0.0, 0.0),
                    (-inf, inf),
                    (inf, inf),
                    (-inf, -inf),
                    (0.0, inf),
                    (-inf, 0.0),
                    (1.0, inf),
                    (-0.0, -0.0),
                ][(self.next() % 8) as usize];
            }
            let nan = self.next() % 4 == 0;
            let mut samples = vec![a, b];
            for _ in 0..6 {
                let t = (self.next() >> 11) as f64 / (1u64 << 53) as f64;
                let x = a + (b - a) * t;
                if x >= a && x <= b {
                    samples.push(x);
                }
            }
            // finite values inside infinite intervals
            for x in [
                0.0,
                -0.0,
                1.0,
                -1.0,
                1e300,
                -1e300,
                f64::MAX,
                -f64::MAX,
                1e-300,
                -1e-300,
            ] {
                if x >= a && x <= b {
                    samples.push(x);
                }
            }
            if nan {
                samples.push(f64::NAN);
            }
            (Iv { lo: a, hi: b, nan }, samples)
        }
    }

    /// Every result computed from operands inside the intervals, with or without a fused
    /// multiply-add, lies inside the computed interval.
    #[test]
    fn interval_operations_are_sound() {
        let mut r = Rng(12345);
        for _ in 0..40000 {
            let (a, xs) = r.interval();
            let (b, ys) = r.interval();
            let (c, zs) = r.interval();
            let (add, sub, mul, div) = (a.add(&b), a.sub(&b), a.mul(&b), a.div(&b));
            let fma = a.mul(&b).add(&c);
            let z0 = zs[0];
            for &x in &xs {
                assert!(contains(&a.sqrt(), x.sqrt()), "sqrt {:?} {}", a, x);
                assert!(contains(&a.abs(), x.abs()));
                assert!(contains(&a.neg(), -x));
                assert!(contains(&a.sqr(), x * x), "sqr {:?} {}", a, x);
                for &y in &ys {
                    assert!(contains(&add, x + y), "{:?} + {:?}: {} + {}", a, b, x, y);
                    assert!(contains(&sub, x - y), "{:?} - {:?}: {} - {}", a, b, x, y);
                    assert!(contains(&mul, x * y), "{:?} * {:?}: {} * {}", a, b, x, y);
                    assert!(contains(&div, x / y), "{:?} / {:?}: {} / {}", a, b, x, y);
                    let probes = [0.0, -1.0, 1.0, z0, f64::INFINITY];
                    decisions_agree(&add, x + y, &probes);
                    decisions_agree(&sub, x - y, &probes);
                    decisions_agree(&mul, x * y, &probes);
                    decisions_agree(&div, x / y, &probes);
                    for &z in &zs {
                        assert!(contains(&fma, x.mul_add(y, z)), "fma {} {} {}", x, y, z);
                        assert!(contains(&fma, x * y + z), "mul add {} {} {}", x, y, z);
                    }
                    for op in [Cmp::Lt, Cmp::Le, Cmp::Gt, Cmp::Ge, Cmp::Eq, Cmp::Ne] {
                        let truth = match op {
                            Cmp::Lt => x < y,
                            Cmp::Le => x <= y,
                            Cmp::Gt => x > y,
                            Cmp::Ge => x >= y,
                            Cmp::Eq => x == y,
                            Cmp::Ne => x != y,
                        };
                        if let Some(d) = a.decide(op, &b) {
                            assert_eq!(d, truth, "{:?} {:?} {:?}: {} {}", a, op, b, x, y);
                        }
                        let k = a.constrain(op, &b, truth);
                        assert!(
                            contains(&k, x),
                            "constrain {:?} {:?} {:?} {}: {} {}",
                            a,
                            op,
                            b,
                            truth,
                            x,
                            y
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn common_facts() {
        let nonneg = Iv::range(0.0, f64::INFINITY, false);
        let any = Iv::TOP;
        let finite = Iv::range(-f64::MAX, f64::MAX, false);
        assert_eq!(finite.mul(&finite).decide(Cmp::Ge, &Iv::konst(0.0)), None);
        let sq = Iv::range(-1e10, 1e10, false);
        let _ = sq;
        assert_eq!(nonneg.sqrt().decide(Cmp::Ge, &Iv::konst(0.0)), Some(true));
        assert_eq!(any.abs().decide(Cmp::Ge, &Iv::konst(0.0)), None); // NaN
        assert_eq!(finite.abs().decide(Cmp::Ge, &Iv::konst(0.0)), Some(true));
        assert_eq!(
            nonneg.add(&nonneg).decide(Cmp::Ge, &Iv::konst(0.0)),
            Some(true)
        );
        let unit = Iv::range(0.0, 1.0, false);
        assert_eq!(unit.mul(&unit).decide(Cmp::Le, &Iv::konst(1.0)), Some(true));
        assert_eq!(
            Iv::konst(0.1)
                .add(&Iv::konst(0.2))
                .decide(Cmp::Gt, &Iv::konst(0.3)),
            None
        );
    }
}
