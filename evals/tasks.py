"""PG-Eval tasks.

Each task gives an agent a description and the exact signature to implement.
`tests` are hidden PG test blocks appended to the agent's solution; `reference`
is a solution written by hand that `evals/run.py --check-tasks` verifies
against the tests. Tasks are in the style of HumanEval/MBPP, rewritten for
PG's types (Option, Result, inout, enums, maps) so that a solution translated
from another language without adapting it does not compile.
"""

TASKS = [
    dict(id="sum_squares",
         prompt="Return the sum of the squares of the elements of `xs` (0 for an empty array).",
         signature="fn sum_squares(xs: [Int]) -> Int",
         reference="""fn sum_squares(xs: [Int]) -> Int {
    xs.fold(0, fn(acc, x) { acc + x * x })
}""",
         tests="""test "sum_squares" {
    assert(sum_squares([]) == 0)
    assert(sum_squares([3]) == 9)
    assert(sum_squares([1, -2, 3]) == 14)
}"""),
    dict(id="is_palindrome",
         prompt="Return true if `s` reads the same forwards and backwards, comparing ASCII letters case-insensitively and ignoring every character that is not an ASCII letter or digit.",
         signature="fn is_palindrome(s: Str) -> Bool",
         reference="""fn is_palindrome(s: Str) -> Bool {
    let cs = s.to_lower().chars().filter(fn(c) { c.is_alnum() })
    cs == cs.reversed()
}""",
         tests="""test "is_palindrome" {
    assert(is_palindrome(""))
    assert(is_palindrome("A man, a plan, a canal: Panama"))
    assert(!is_palindrome("abca"))
    assert(is_palindrome("No 'x' in Nixon"))
    assert(!is_palindrome("ab1"))
}"""),
    dict(id="fizzbuzz",
         prompt="Return the strings for 1..=n: \"Fizz\" for multiples of 3, \"Buzz\" for multiples of 5, \"FizzBuzz\" for both, otherwise the number.",
         signature="fn fizzbuzz(n: Int) -> [Str]",
         reference="""fn fizzbuzz(n: Int) -> [Str] {
    var out: [Str] = []
    for i in 1..n + 1 {
        if i % 15 == 0 { out.push("FizzBuzz") }
        else if i % 3 == 0 { out.push("Fizz") }
        else if i % 5 == 0 { out.push("Buzz") }
        else { out.push(i.to_str()) }
    }
    out
}""",
         tests="""test "fizzbuzz" {
    assert(fizzbuzz(0).len() == 0)
    assert(fizzbuzz(5) == ["1", "2", "Fizz", "4", "Buzz"])
    assert(fizzbuzz(15)[14] == "FizzBuzz")
}"""),
    dict(id="word_count",
         prompt="Count how many times each word occurs in `text`. Words are separated by one or more spaces; ignore empty words. Return a `Map` from word to count.",
         signature="fn word_count(text: Str) -> Map[Str, Int]",
         reference="""fn word_count(text: Str) -> Map[Str, Int] {
    var m: Map[Str, Int] = Map.new()
    for w in text.split(" ") {
        if w != "" { m.set(w, m.get_or(w, 0) + 1) }
    }
    m
}""",
         tests="""test "word_count" {
    let m = word_count("the cat  the dog the")
    assert(m.get_or("the", 0) == 3)
    assert(m.get_or("cat", 0) == 1)
    assert(m.len() == 3)
    assert(m.keys() == ["cat", "dog", "the"])
    assert(word_count("").len() == 0)
}"""),
    dict(id="rle",
         prompt="Run-length encode `s`: each maximal run of the same character becomes the character followed by the run length, e.g. \"aaab\" -> \"a3b1\".",
         signature="fn rle(s: Str) -> Str",
         reference="""fn rle(s: Str) -> Str {
    let cs = s.chars()
    var out = StrBuilder.new()
    var i = 0
    while i < cs.len() {
        var j = i
        while j < cs.len() && cs[j] == cs[i] { j += 1 }
        out.push(cs[i] + (j - i).to_str())
        i = j
    }
    out.to_str()
}""",
         tests="""test "rle" {
    assert(rle("") == "")
    assert(rle("aaab") == "a3b1")
    assert(rle("abc") == "a1b1c1")
    assert(rle("zzzzzzzzzzzz") == "z12")
}"""),
    dict(id="two_sum",
         prompt="Return the indices (i, j) with i < j of the first pair (smallest i, then smallest j) whose elements add up to `target`, or None if there is none.",
         signature="fn two_sum(xs: [Int], target: Int) -> Option[(Int, Int)]",
         reference="""fn two_sum(xs: [Int], target: Int) -> Option[(Int, Int)] {
    for i in 0..xs.len() {
        for j in i + 1..xs.len() {
            if xs[i] + xs[j] == target { return Some((i, j)) }
        }
    }
    None
}""",
         tests="""test "two_sum" {
    assert(two_sum([2, 7, 11, 15], 9) == Some((0, 1)))
    assert(two_sum([3, 2, 4], 6) == Some((1, 2)))
    assert(two_sum([1, 2], 7) == None)
    assert(two_sum([], 0) == None)
}"""),
    dict(id="parse_ints",
         prompt="Parse a comma-separated list of integers such as \"1, -2,3\" (spaces around numbers allowed). Return Err with a message containing the bad field if a field is not an integer. The empty string gives an empty list.",
         signature="fn parse_ints(s: Str) -> Result[[Int], Str]",
         reference="""fn parse_ints(s: Str) -> Result[[Int], Str] {
    if s.trim() == "" { return Ok([]) }
    var out: [Int] = []
    for f in s.split(",") {
        match f.trim().parse_int() {
            Some(n) => out.push(n),
            None => return Err("bad field: {f}"),
        }
    }
    Ok(out)
}""",
         tests="""test "parse_ints" {
    assert(parse_ints("1, -2,3") == Ok([1, -2, 3]))
    assert(parse_ints("") == Ok([]))
    assert(parse_ints("4") == Ok([4]))
    match parse_ints("1,x2,3") {
        Ok(_) => assert(false),
        Err(e) => assert(e.contains("x2")),
    }
}"""),
    dict(id="transpose",
         prompt="Transpose a rectangular matrix given as an array of rows. The empty matrix transposes to the empty matrix.",
         signature="fn transpose(m: [[Int]]) -> [[Int]]",
         reference="""fn transpose(m: [[Int]]) -> [[Int]] {
    if m.len() == 0 { return [] }
    var out: [[Int]] = []
    for j in 0..m[0].len() {
        var col: [Int] = []
        for i in 0..m.len() { col.push(m[i][j]) }
        out.push(col)
    }
    out
}""",
         tests="""test "transpose" {
    assert(transpose([]) == [])
    assert(transpose([[1, 2, 3], [4, 5, 6]]) == [[1, 4], [2, 5], [3, 6]])
    assert(transpose([[7]]) == [[7]])
}"""),
    dict(id="binary_search",
         prompt="`xs` is sorted in increasing order. Return Some(index) of `x` in `xs`, or None if it is absent. Use binary search.",
         signature="fn binary_search(xs: [Int], x: Int) -> Option[Int]",
         reference="""fn binary_search(xs: [Int], x: Int) -> Option[Int] {
    var lo = 0
    var hi = xs.len()
    while lo < hi {
        let mid = lo + (hi - lo) / 2
        if xs[mid] == x { return Some(mid) }
        if xs[mid] < x { lo = mid + 1 } else { hi = mid }
    }
    None
}""",
         tests="""test "binary_search" {
    let xs = [1, 3, 5, 7, 9, 11]
    assert(binary_search(xs, 7) == Some(3))
    assert(binary_search(xs, 1) == Some(0))
    assert(binary_search(xs, 11) == Some(5))
    assert(binary_search(xs, 4) == None)
    assert(binary_search([], 4) == None)
}"""),
    dict(id="shapes",
         prompt="Given `enum Shape { Circle(Float), Rect(Float, Float), Square(Float) }` (radius; width and height; side), define the enum exactly as given and implement `total_area`, the sum of the areas of all shapes. Use 3.141592653589793 for pi.",
         signature="fn total_area(shapes: [Shape]) -> Float",
         reference="""enum Shape { Circle(Float), Rect(Float, Float), Square(Float) }

fn total_area(shapes: [Shape]) -> Float {
    var t = 0.0
    for s in shapes {
        t += match s {
            Circle(r) => 3.141592653589793 * r * r,
            Rect(w, h) => w * h,
            Square(a) => a * a,
        }
    }
    t
}""",
         tests="""test "total_area" {
    assert(total_area([]) == 0.0)
    assert(total_area([Rect(2.0, 3.0), Square(2.0)]) == 10.0)
    let a = total_area([Circle(1.0)])
    assert(a > 3.14159 && a < 3.1416)
}"""),
    dict(id="balanced",
         prompt="Return true if the brackets ()[]{} in `s` are balanced and properly nested; other characters are ignored.",
         signature="fn balanced(s: Str) -> Bool",
         reference="""fn balanced(s: Str) -> Bool {
    var stack: [Str] = []
    for c in s.chars() {
        if c == "(" || c == "[" || c == "\\{" { stack.push(c) }
        else if c == ")" || c == "]" || c == "\\}" {
            let want = if c == ")" { "(" } else if c == "]" { "[" } else { "\\{" }
            match stack.pop() {
                Some(t) => if t != want { return false },
                None => return false,
            }
        }
    }
    stack.len() == 0
}""",
         tests="""test "balanced" {
    assert(balanced(""))
    assert(balanced("a(b[c]\\{d\\})e"))
    assert(!balanced("(]"))
    assert(!balanced("(("))
    assert(!balanced("())"))
    assert(balanced("\\{[()()]\\}"))
}"""),
    dict(id="primes",
         prompt="Return all prime numbers p with 2 <= p <= n, in increasing order.",
         signature="fn primes(n: Int) -> [Int]",
         reference="""fn primes(n: Int) -> [Int] {
    if n < 2 { return [] }
    var sieve = [true].repeat(n + 1)
    var out: [Int] = []
    for i in 2..n + 1 {
        if sieve[i] {
            out.push(i)
            var j = i * i
            while j <= n { sieve[j] = false
                j += i }
        }
    }
    out
}""",
         tests="""test "primes" {
    assert(primes(1) == [])
    assert(primes(2) == [2])
    assert(primes(30) == [2, 3, 5, 7, 11, 13, 17, 19, 23, 29])
    assert(primes(1000).len() == 168)
}"""),
    dict(id="merge_sorted",
         prompt="Merge two arrays sorted in increasing order into one sorted array (keep duplicates).",
         signature="fn merge_sorted(a: [Int], b: [Int]) -> [Int]",
         reference="""fn merge_sorted(a: [Int], b: [Int]) -> [Int] {
    var out: [Int] = []
    var i = 0
    var j = 0
    while i < a.len() && j < b.len() {
        if a[i] <= b[j] { out.push(a[i])
            i += 1 } else { out.push(b[j])
            j += 1 }
    }
    while i < a.len() { out.push(a[i])
        i += 1 }
    while j < b.len() { out.push(b[j])
        j += 1 }
    out
}""",
         tests="""test "merge_sorted" {
    assert(merge_sorted([], []) == [])
    assert(merge_sorted([1, 4, 9], [2, 4, 10, 11]) == [1, 2, 4, 4, 9, 10, 11])
    assert(merge_sorted([5], []) == [5])
}"""),
    dict(id="caesar",
         prompt="Shift every lowercase ASCII letter of `s` forward by `k` positions in the alphabet, wrapping around ('z' + 1 is 'a'); `k` may be negative or larger than 26. Other characters are unchanged.",
         signature="fn caesar(s: Str, k: Int) -> Str",
         reference="""fn caesar(s: Str, k: Int) -> Str {
    var out = StrBuilder.new()
    let a = "a".byte_at(0)
    for c in s.chars() {
        let b = c.byte_at(0)
        if c.len() == 1 && b >= a && b < a + 26 {
            let sh = ((b - a + k) % 26 + 26) % 26
            out.push(chr(a + sh))
        } else {
            out.push(c)
        }
    }
    out.to_str()
}""",
         tests="""test "caesar" {
    assert(caesar("abc", 1) == "bcd")
    assert(caesar("xyz", 3) == "abc")
    assert(caesar("hello, World!", 13) == "uryyb, Wbeyq!")
    assert(caesar("abc", -1) == "zab")
    assert(caesar("abc", 52) == "abc")
}"""),
    dict(id="unique",
         prompt="Return the elements of `xs` without duplicates, keeping the first occurrence of each, in their original order.",
         signature="fn unique(xs: [Int]) -> [Int]",
         reference="""fn unique(xs: [Int]) -> [Int] {
    var seen: Set[Int] = Set.new()
    var out: [Int] = []
    for x in xs {
        if seen.insert(x) { out.push(x) }
    }
    out
}""",
         tests="""test "unique" {
    assert(unique([]) == [])
    assert(unique([3, 1, 3, 2, 1]) == [3, 1, 2])
    assert(unique([5, 5, 5]) == [5])
}"""),
    dict(id="account",
         prompt="Define `struct Account { owner: Str, balance: Int }`. Implement `withdraw`, which subtracts `amount` from the account's balance in place and returns Ok(new balance); if `amount` is not positive or exceeds the balance it must return Err with a message and leave the account unchanged.",
         signature="fn withdraw(inout acc: Account, amount: Int) -> Result[Int, Str]",
         reference="""struct Account { owner: Str, balance: Int }

fn withdraw(inout acc: Account, amount: Int) -> Result[Int, Str] {
    if amount <= 0 { return Err("amount must be positive") }
    if amount > acc.balance { return Err("insufficient funds") }
    acc.balance -= amount
    Ok(acc.balance)
}""",
         tests="""test "withdraw" {
    var a = Account { owner: "ann", balance: 100 }
    assert(withdraw(&a, 30) == Ok(70))
    assert(a.balance == 70)
    assert(withdraw(&a, 71).is_err())
    assert(a.balance == 70)
    assert(withdraw(&a, 0).is_err())
    assert(withdraw(&a, 70) == Ok(0))
}"""),
    dict(id="running_max",
         prompt="Return the running maximum of `xs`: element i of the result is the maximum of xs[0..=i].",
         signature="fn running_max(xs: [Int]) -> [Int]",
         reference="""fn running_max(xs: [Int]) -> [Int] {
    var out: [Int] = []
    for x in xs {
        if out.len() == 0 || x > out[out.len() - 1] { out.push(x) } else { out.push(out[out.len() - 1]) }
    }
    out
}""",
         tests="""test "running_max" {
    assert(running_max([]) == [])
    assert(running_max([1, 3, 2, 5, 4]) == [1, 3, 3, 5, 5])
    assert(running_max([-3, -5]) == [-3, -3])
}"""),
    dict(id="to_roman",
         prompt="Convert `n` (1 <= n <= 3999) to a Roman numeral using subtractive notation (IV, IX, XL, XC, CD, CM).",
         signature="fn to_roman(n: Int) -> Str",
         reference="""fn to_roman(n: Int) -> Str {
    let vals = [1000, 900, 500, 400, 100, 90, 50, 40, 10, 9, 5, 4, 1]
    let syms = ["M", "CM", "D", "CD", "C", "XC", "L", "XL", "X", "IX", "V", "IV", "I"]
    var m = n
    var out = ""
    for i in 0..vals.len() {
        while m >= vals[i] {
            out = out + syms[i]
            m -= vals[i]
        }
    }
    out
}""",
         tests="""test "to_roman" {
    assert(to_roman(1) == "I")
    assert(to_roman(4) == "IV")
    assert(to_roman(1994) == "MCMXCIV")
    assert(to_roman(3999) == "MMMCMXCIX")
}"""),
    dict(id="group_by_len",
         prompt="Group the words by their length (in bytes): return a `Map` from length to the words of that length, in their original order.",
         signature="fn group_by_len(words: [Str]) -> Map[Int, [Str]]",
         reference="""fn group_by_len(words: [Str]) -> Map[Int, [Str]] {
    var m: Map[Int, [Str]] = Map.new()
    for w in words {
        var g = m.remove(w.len()).unwrap_or([])
        g.push(w)
        m.set(w.len(), g)
    }
    m
}""",
         tests="""test "group_by_len" {
    let m = group_by_len(["a", "bb", "c", "ddd", "ee"])
    assert(m.get_or(1, []) == ["a", "c"])
    assert(m.get_or(2, []) == ["bb", "ee"])
    assert(m.keys() == [1, 2, 3])
    assert(group_by_len([]).len() == 0)
}"""),
    dict(id="mean_std",
         prompt="Return the mean and the population standard deviation of `xs`, or None for an empty array.",
         signature="fn mean_std(xs: [Float]) -> Option[(Float, Float)]",
         reference="""fn mean_std(xs: [Float]) -> Option[(Float, Float)] {
    if xs.len() == 0 { return None }
    let n = xs.len().to_float()
    let mean = xs.fold(0.0, fn(a, x) { a + x }) / n
    let var_ = xs.fold(0.0, fn(a, x) { a + (x - mean) * (x - mean) }) / n
    Some((mean, var_.sqrt()))
}""",
         tests="""test "mean_std" {
    assert(mean_std([]) == None)
    assert(mean_std([2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0]) == Some((5.0, 2.0)))
    assert(mean_std([3.0]) == Some((3.0, 0.0)))
}"""),
]
