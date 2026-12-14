"""PG-Vericoding: tasks whose specification is given and must be proved.

Each task gives a function header with its contract. A solution passes when it keeps the
header exactly (signature, `requires`, `ensures`, `decreases`), passes the hidden tests,
and `pg verify` reports every obligation of the function as proved: its `ensures`, the
loop invariants the solution adds, its termination measure, and the `requires` of what
it calls. Helper functions and lemmas are allowed. Every reference below verifies with
the compiler of 2026-12-14 (the gaps in notes/FOR_COMPILER_SESSION.md section 11 were
avoided on purpose).
"""

TASKS = [
    {
        "id": 'abs_val',
        "prompt": 'Implement `abs_val`: the absolute value of `x`. Keep the header below exactly as given (signature and contract). Add whatever loop invariants (`invariant ...` after the loop header) or helper functions the proof needs: `pg verify` must report every obligation of `abs_val` as proved, none left to run time.',
        "signature": 'fn abs_val(x: Int) -> Int\n    requires x > -1000000000 && x < 1000000000\n    ensures result >= 0 && (result == x || result == 0 - x)',
        "spec": 'abs_val',
        "reference": 'fn abs_val(x: Int) -> Int\n    requires x > -1000000000 && x < 1000000000\n    ensures result >= 0 && (result == x || result == 0 - x)\n{\n    if x < 0 { 0 - x } else { x }\n}',
        "tests": 'test "abs_val" {\n    assert(abs_val(-3) == 3)\n    assert(abs_val(4) == 4)\n    assert(abs_val(0) == 0)\n}',
    },
    {
        "id": 'max3',
        "prompt": 'Implement `max3`: the largest of three integers. Keep the header below exactly as given (signature and contract). Add whatever loop invariants (`invariant ...` after the loop header) or helper functions the proof needs: `pg verify` must report every obligation of `max3` as proved, none left to run time.',
        "signature": 'fn max3(a: Int, b: Int, c: Int) -> Int\n    ensures result >= a && result >= b && result >= c\n    ensures result == a || result == b || result == c',
        "spec": 'max3',
        "reference": 'fn max3(a: Int, b: Int, c: Int) -> Int\n    ensures result >= a && result >= b && result >= c\n    ensures result == a || result == b || result == c\n{\n    var m = a\n    if b > m { m = b }\n    if c > m { m = c }\n    m\n}',
        "tests": 'test "max3" {\n    assert(max3(1, 5, 3) == 5)\n    assert(max3(7, 2, 7) == 7)\n    assert(max3(-1, -4, -2) == -1)\n}',
    },
    {
        "id": 'sum_to',
        "prompt": 'Implement `sum_to`: 0 + 1 + ... + n, computed with a loop. Keep the header below exactly as given (signature and contract). Add whatever loop invariants (`invariant ...` after the loop header) or helper functions the proof needs: `pg verify` must report every obligation of `sum_to` as proved, none left to run time.',
        "signature": 'fn sum_to(n: Int) -> Int\n    requires 0 <= n && n <= 10000\n    ensures 2 * result == n * (n + 1)',
        "spec": 'sum_to',
        "reference": 'fn sum_to(n: Int) -> Int\n    requires 0 <= n && n <= 10000\n    ensures 2 * result == n * (n + 1)\n{\n    var s = 0\n    for i in 0..n + 1 invariant 2 * s == i * (i - 1) {\n        s += i\n    }\n    s\n}',
        "tests": 'test "sum_to" {\n    assert(sum_to(0) == 0)\n    assert(sum_to(4) == 10)\n    assert(sum_to(100) == 5050)\n}',
    },
    {
        "id": 'div_floor',
        "prompt": 'Implement `div_floor`: `a / b` for non-negative `a` and positive `b`, computed by repeated subtraction (do not use `/` or `%`). Keep the header below exactly as given (signature and contract). Add whatever loop invariants (`invariant ...` after the loop header) or helper functions the proof needs: `pg verify` must report every obligation of `div_floor` as proved, none left to run time.',
        "signature": 'fn div_floor(a: Int, b: Int) -> Int\n    requires 0 <= a && a <= 1000000 && 1 <= b && b <= 1000\n    ensures result >= 0 && result * b <= a && a < (result + 1) * b',
        "spec": 'div_floor',
        "reference": 'fn div_floor(a: Int, b: Int) -> Int\n    requires 0 <= a && a <= 1000000 && 1 <= b && b <= 1000\n    ensures result >= 0 && result * b <= a && a < (result + 1) * b\n{\n    var q = 0\n    var r = a\n    while r >= b invariant q >= 0 && r >= 0 && q * b + r == a {\n        r -= b\n        q += 1\n    }\n    q\n}',
        "tests": 'test "div_floor" {\n    assert(div_floor(7, 2) == 3)\n    assert(div_floor(6, 3) == 2)\n    assert(div_floor(0, 5) == 0)\n    assert(div_floor(4, 9) == 0)\n}',
    },
    {
        "id": 'digits',
        "prompt": 'Implement `digits`: the number of decimal digits of `n` (1 for 0). Keep the header below exactly as given (signature and contract). Add whatever loop invariants (`invariant ...` after the loop header) or helper functions the proof needs: `pg verify` must report every obligation of `digits` as proved, none left to run time.',
        "signature": 'fn digits(n: Int) -> Int\n    requires n >= 0\n    ensures result >= 1',
        "spec": 'digits',
        "reference": 'fn digits(n: Int) -> Int\n    requires n >= 0\n    ensures result >= 1\n{\n    var d = 1\n    var m = n\n    while m >= 10 invariant d >= 1 {\n        m = m / 10\n        d += 1\n    }\n    d\n}',
        "tests": 'test "digits" {\n    assert(digits(0) == 1)\n    assert(digits(9) == 1)\n    assert(digits(10) == 2)\n    assert(digits(12345) == 5)\n}',
    },
    {
        "id": 'gcd',
        "prompt": "Implement `gcd`: the greatest common divisor of `a` and `b` (Euclid's algorithm). Keep the header below exactly as given (signature and contract). Add whatever loop invariants (`invariant ...` after the loop header) or helper functions the proof needs: `pg verify` must report every obligation of `gcd` as proved, none left to run time.",
        "signature": 'fn gcd(a: Int, b: Int) -> Int\n    requires a >= 1 && b >= 1\n    ensures result >= 1',
        "spec": 'gcd',
        "reference": 'fn gcd(a: Int, b: Int) -> Int\n    requires a >= 1 && b >= 1\n    ensures result >= 1\n{\n    var x = a\n    var y = b\n    while y > 0 invariant x >= 1 && y >= 0 {\n        let t = x % y\n        x = y\n        y = t\n    }\n    x\n}',
        "tests": 'test "gcd" {\n    assert(gcd(12, 18) == 6)\n    assert(gcd(7, 5) == 1)\n    assert(gcd(9, 9) == 9)\n}',
    },
    {
        "id": 'min_index',
        "prompt": 'Implement `min_index`: the index of the first smallest element. Keep the header below exactly as given (signature and contract). Add whatever loop invariants (`invariant ...` after the loop header) or helper functions the proof needs: `pg verify` must report every obligation of `min_index` as proved, none left to run time.',
        "signature": 'fn min_index(xs: [Int]) -> Int\n    requires xs.len() >= 1\n    ensures 0 <= result && result < xs.len()',
        "spec": 'min_index',
        "reference": 'fn min_index(xs: [Int]) -> Int\n    requires xs.len() >= 1\n    ensures 0 <= result && result < xs.len()\n{\n    var b = 0\n    for i in 1..xs.len() invariant 0 <= b && b < i {\n        if xs[i] < xs[b] { b = i }\n    }\n    b\n}',
        "tests": 'test "min_index" {\n    assert(min_index([3, 1, 2]) == 1)\n    assert(min_index([5]) == 0)\n    assert(min_index([2, 1, 1]) == 1)\n}',
    },
    {
        "id": 'lower_bound',
        "prompt": 'Implement `lower_bound`: for a sorted array, the first index whose element is `>= t` (`xs.len()` if none), by binary search. Keep the header below exactly as given (signature and contract). Add whatever loop invariants (`invariant ...` after the loop header) or helper functions the proof needs: `pg verify` must report every obligation of `lower_bound` as proved, none left to run time.',
        "signature": 'fn lower_bound(xs: [Int], t: Int) -> Int\n    ensures 0 <= result && result <= xs.len()',
        "spec": 'lower_bound',
        "reference": 'fn lower_bound(xs: [Int], t: Int) -> Int\n    ensures 0 <= result && result <= xs.len()\n{\n    var lo = 0\n    var hi = xs.len()\n    while lo < hi invariant 0 <= lo && lo <= hi && hi <= xs.len() {\n        let mid = lo + (hi - lo) / 2\n        if xs[mid] < t { lo = mid + 1 } else { hi = mid }\n    }\n    lo\n}',
        "tests": 'test "lower_bound" {\n    assert(lower_bound([1, 3, 5, 7], 4) == 2)\n    assert(lower_bound([1, 3, 5, 7], 0) == 0)\n    assert(lower_bound([1, 3, 5, 7], 9) == 4)\n    assert(lower_bound([], 1) == 0)\n}',
    },
    {
        "id": 'sum_nonneg',
        "prompt": 'Implement `sum_nonneg`: the sum of the elements. Keep the header below exactly as given (signature and contract). Add whatever loop invariants (`invariant ...` after the loop header) or helper functions the proof needs: `pg verify` must report every obligation of `sum_nonneg` as proved, none left to run time.',
        "signature": 'fn sum_nonneg(xs: [Int]) -> Int\n    requires forall i in 0..xs.len(): xs[i] >= 0 && xs[i] <= 1000\n    requires xs.len() <= 1000\n    ensures result >= 0 && result <= 1000 * xs.len()',
        "spec": 'sum_nonneg',
        "reference": 'fn sum_nonneg(xs: [Int]) -> Int\n    requires forall i in 0..xs.len(): xs[i] >= 0 && xs[i] <= 1000\n    requires xs.len() <= 1000\n    ensures result >= 0 && result <= 1000 * xs.len()\n{\n    var s = 0\n    for i in 0..xs.len() invariant s >= 0 && s <= 1000 * i {\n        s += xs[i]\n    }\n    s\n}',
        "tests": 'test "sum_nonneg" {\n    assert(sum_nonneg([]) == 0)\n    assert(sum_nonneg([1, 2, 3]) == 6)\n    assert(sum_nonneg([1000, 0]) == 1000)\n}',
    },
    {
        "id": 'count_ge',
        "prompt": 'Implement `count_ge`: how many elements are `>= t`. Keep the header below exactly as given (signature and contract). Add whatever loop invariants (`invariant ...` after the loop header) or helper functions the proof needs: `pg verify` must report every obligation of `count_ge` as proved, none left to run time.',
        "signature": 'fn count_ge(xs: [Int], t: Int) -> Int\n    ensures 0 <= result && result <= xs.len()',
        "spec": 'count_ge',
        "reference": 'fn count_ge(xs: [Int], t: Int) -> Int\n    ensures 0 <= result && result <= xs.len()\n{\n    var k = 0\n    for i in 0..xs.len() invariant 0 <= k && k <= i {\n        if xs[i] >= t { k += 1 }\n    }\n    k\n}',
        "tests": 'test "count_ge" {\n    assert(count_ge([1, 5, 3], 3) == 2)\n    assert(count_ge([], 0) == 0)\n    assert(count_ge([1, 2], 9) == 0)\n}',
    },
    {
        "id": 'find',
        "prompt": 'Implement `find`: the index of the first element equal to `key`, or -1. Keep the header below exactly as given (signature and contract). Add whatever loop invariants (`invariant ...` after the loop header) or helper functions the proof needs: `pg verify` must report every obligation of `find` as proved, none left to run time.',
        "signature": 'fn find(xs: [Int], key: Int) -> Int\n    ensures result == -1 || (0 <= result && result < xs.len() && xs[result] == key)',
        "spec": 'find',
        "reference": 'fn find(xs: [Int], key: Int) -> Int\n    ensures result == -1 || (0 <= result && result < xs.len() && xs[result] == key)\n{\n    var i = 0\n    while i < xs.len() {\n        if xs[i] == key { return i }\n        i += 1\n    }\n    -1\n}',
        "tests": 'test "find" {\n    assert(find([4, 2, 2], 2) == 1)\n    assert(find([4, 2], 9) == -1)\n    assert(find([], 1) == -1)\n}',
    },
    {
        "id": 'isqrt',
        "prompt": 'Implement `isqrt`: the integer square root of `n` (the largest `r` with `r * r <= n`), by counting up. Keep the header below exactly as given (signature and contract). Add whatever loop invariants (`invariant ...` after the loop header) or helper functions the proof needs: `pg verify` must report every obligation of `isqrt` as proved, none left to run time.',
        "signature": 'fn isqrt(n: Int) -> Int\n    requires 0 <= n && n <= 1000000\n    ensures result >= 0 && result * result <= n && (result + 1) * (result + 1) > n',
        "spec": 'isqrt',
        "reference": 'fn isqrt(n: Int) -> Int\n    requires 0 <= n && n <= 1000000\n    ensures result >= 0 && result * result <= n && (result + 1) * (result + 1) > n\n{\n    var r = 0\n    while (r + 1) * (r + 1) <= n invariant r >= 0 && r * r <= n {\n        r += 1\n    }\n    r\n}',
        "tests": 'test "isqrt" {\n    assert(isqrt(0) == 0)\n    assert(isqrt(15) == 3)\n    assert(isqrt(16) == 4)\n    assert(isqrt(1000000) == 1000)\n}',
    },
    {
        "id": 'pow2',
        "prompt": 'Implement `pow2`: 2 to the power `n`. Keep the header below exactly as given (signature and contract). Add whatever loop invariants (`invariant ...` after the loop header) or helper functions the proof needs: `pg verify` must report every obligation of `pow2` as proved, none left to run time.',
        "signature": 'fn pow2(n: Int) -> Int\n    requires 0 <= n && n <= 60\n    ensures result >= 1',
        "spec": 'pow2',
        "reference": 'fn pow2(n: Int) -> Int\n    requires 0 <= n && n <= 60\n    ensures result >= 1\n{\n    var r = 1\n    for i in 0..n invariant r >= 1 {\n        r = r * 2\n    }\n    r\n}',
        "tests": 'test "pow2" {\n    assert(pow2(0) == 1)\n    assert(pow2(10) == 1024)\n    assert(pow2(60) == 1152921504606846976)\n}',
    },
    {
        "id": 'tri',
        "prompt": 'Implement `tri`: 0 + 1 + ... + n, computed by recursion (no loop). Keep the header below exactly as given (signature and contract). Add whatever loop invariants (`invariant ...` after the loop header) or helper functions the proof needs: `pg verify` must report every obligation of `tri` as proved, none left to run time.',
        "signature": 'fn tri(n: Int) -> Int\n    requires n >= 0 && n <= 10000\n    ensures 2 * result == n * (n + 1)\n    decreases n',
        "spec": 'tri',
        "reference": 'fn tri(n: Int) -> Int\n    requires n >= 0 && n <= 10000\n    ensures 2 * result == n * (n + 1)\n    decreases n\n{\n    if n == 0 { 0 } else { n + tri(n - 1) }\n}',
        "tests": 'test "tri" {\n    assert(tri(0) == 0)\n    assert(tri(4) == 10)\n    assert(tri(100) == 5050)\n}',
    },
    {
        "id": 'sum_odd',
        "prompt": 'Implement `sum_odd`: the sum of the first `n` odd numbers (1 + 3 + 5 + ...), computed with a loop. Keep the header below exactly as given (signature and contract). Add whatever loop invariants (`invariant ...` after the loop header) or helper functions the proof needs: `pg verify` must report every obligation of `sum_odd` as proved, none left to run time.',
        "signature": 'fn sum_odd(n: Int) -> Int\n    requires n >= 0 && n <= 10000\n    ensures result == n * n',
        "spec": 'sum_odd',
        "reference": 'fn sum_odd(n: Int) -> Int\n    requires n >= 0 && n <= 10000\n    ensures result == n * n\n{\n    var s = 0\n    for i in 0..n invariant s == i * i {\n        s += 2 * i + 1\n    }\n    s\n}',
        "tests": 'test "sum_odd" {\n    assert(sum_odd(0) == 0)\n    assert(sum_odd(3) == 9)\n    assert(sum_odd(10) == 100)\n}',
    },
]
