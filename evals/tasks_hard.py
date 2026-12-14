"""PG-Eval hard tasks: features that are specific to PG (traits and generics,
custom error enums with `?`, recursive enums, `impl` blocks with `inout self`,
refinement types, contracts that the verifier must prove, std.json).

A task may set `verify`: the name of a function whose `ensures` `pg verify`
must report as proved (a run-time check is not enough).
"""

TASKS = [
    dict(id="largest",
         prompt="Return the largest element of `xs` (any type that can be ordered), or None if `xs` is empty.",
         signature="fn largest[T: Ord](xs: [T]) -> Option[T]",
         reference="""fn largest[T: Ord](xs: [T]) -> Option[T] {
    if xs.len() == 0 { return None }
    var best = xs[0]
    for x in xs { if x > best { best = x } }
    Some(best)
}""",
         tests="""test "largest" {
    assert(largest([3, 9, 2]) == Some(9))
    assert(largest(["pear", "apple", "zoo"]) == Some("zoo"))
    let e: [Int] = []
    assert(largest(e) == None)
}"""),
    dict(id="shapes_trait",
         prompt="Define a trait `Shape` with a method `area(self) -> Float` and a method `name(self) -> Str`. Define `struct Circle { r: Float }` and `struct Rect { w: Float, h: Float }` that implement it (names \"circle\" and \"rect\"; use 3.141592653589793 for pi). Implement `describe`, which returns \"<name>: <area with 2 decimals>\" for each shape.",
         signature="fn describe(shapes: [dyn Shape]) -> [Str]",
         reference="""trait Shape {
    fn area(self) -> Float
    fn name(self) -> Str
}

struct Circle { r: Float }
struct Rect { w: Float, h: Float }

impl Shape for Circle {
    fn area(self) -> Float { 3.141592653589793 * self.r * self.r }
    fn name(self) -> Str { "circle" }
}

impl Shape for Rect {
    fn area(self) -> Float { self.w * self.h }
    fn name(self) -> Str { "rect" }
}

fn describe(shapes: [dyn Shape]) -> [Str] {
    shapes.map(fn(s) { "{s.name()}: {s.area().to_fixed(2)}" })
}""",
         tests="""test "describe" {
    let xs: [dyn Shape] = [Circle { r: 1.0 }, Rect { w: 2.0, h: 3.5 }]
    assert(describe(xs) == ["circle: 3.14", "rect: 7.00"])
}"""),
    dict(id="parse_config",
         prompt="Parse a configuration text made of lines `key=value` where value is an integer. Blank lines and lines starting with `#` are ignored; spaces around keys and values are trimmed. Define `enum ConfigError { MissingEquals(Int), BadNumber(Str) }`: a non-blank, non-comment line without `=` gives MissingEquals(line number, counting from 1); a value that is not an integer gives BadNumber(key). Return a `Map` from key to value.",
         signature="fn parse_config(text: Str) -> Result[Map[Str, Int], ConfigError]",
         reference="""enum ConfigError { MissingEquals(Int), BadNumber(Str) }

fn parse_line(line: Str) -> Result[(Str, Int), Str] {
    let parts = line.split("=")
    let key = parts[0].trim()
    match parts[1].trim().parse_int() {
        Some(n) => Ok((key, n)),
        None => Err(key),
    }
}

fn parse_config(text: Str) -> Result[Map[Str, Int], ConfigError] {
    var m: Map[Str, Int] = Map.new()
    var no = 0
    for line in text.lines() {
        no += 1
        let t = line.trim()
        if t == "" || t.starts_with("#") { continue }
        if !t.contains("=") { return Err(MissingEquals(no)) }
        match parse_line(t) {
            Ok((k, v)) => m.set(k, v),
            Err(k) => return Err(BadNumber(k)),
        }
    }
    Ok(m)
}""",
         tests="""test "parse_config" {
    match parse_config("# c\\na = 1\\n\\n b=22 \\n") {
        Ok(m) => {
            assert(m.get_or("a", 0) == 1)
            assert(m.get_or("b", 0) == 22)
            assert(m.len() == 2)
        }
        Err(_) => assert(false),
    }
    assert(parse_config("a=1\\nnope\\n") == Err(MissingEquals(2)))
    assert(parse_config("x = 1\\ny = two") == Err(BadNumber("y")))
}"""),
    dict(id="expr_eval",
         prompt="Given `enum Expr { Num(Int), Add(Expr, Expr), Mul(Expr, Expr), Neg(Expr) }` (define it exactly), implement `eval`, which computes the value, and `show_expr`, which writes the expression fully parenthesised: Num(1) is \"1\", Add(a, b) is \"(a + b)\", Mul is \"(a * b)\", Neg(a) is \"-a\".",
         signature="fn eval(e: Expr) -> Int\nfn show_expr(e: Expr) -> Str",
         reference="""enum Expr { Num(Int), Add(Expr, Expr), Mul(Expr, Expr), Neg(Expr) }

fn eval(e: Expr) -> Int {
    match e {
        Num(n) => n,
        Add(a, b) => eval(a) + eval(b),
        Mul(a, b) => eval(a) * eval(b),
        Neg(a) => -eval(a),
    }
}

fn show_expr(e: Expr) -> Str {
    match e {
        Num(n) => n.to_str(),
        Add(a, b) => "(" + show_expr(a) + " + " + show_expr(b) + ")",
        Mul(a, b) => "(" + show_expr(a) + " * " + show_expr(b) + ")",
        Neg(a) => "-" + show_expr(a),
    }
}""",
         tests="""test "expr" {
    let e = Add(Num(2), Mul(Num(3), Neg(Num(4))))
    assert(eval(e) == -10)
    assert(show_expr(e) == "(2 + (3 * -4))")
    assert(eval(Num(7)) == 7)
}"""),
    dict(id="bst",
         prompt="Given `enum Tree { Leaf, Node(Tree, Int, Tree) }` (define it exactly), implement `insert` (a binary search tree insert that ignores duplicates) and `inorder` (the values in increasing order).",
         signature="fn insert(t: Tree, x: Int) -> Tree\nfn inorder(t: Tree) -> [Int]",
         reference="""enum Tree { Leaf, Node(Tree, Int, Tree) }

fn insert(t: Tree, x: Int) -> Tree {
    match t {
        Leaf => Node(Leaf, x, Leaf),
        Node(l, v, r) => if x < v { Node(insert(l, x), v, r) } else if x > v { Node(l, v, insert(r, x)) } else { Node(l, v, r) },
    }
}

fn inorder(t: Tree) -> [Int] {
    match t {
        Leaf => [],
        Node(l, v, r) => inorder(l) + [v] + inorder(r),
    }
}""",
         tests="""test "bst" {
    var t = Leaf
    for x in [5, 2, 8, 2, 9, 1] { t = insert(t, x) }
    assert(inorder(t) == [1, 2, 5, 8, 9])
    assert(inorder(Leaf) == [])
}"""),
    dict(id="stack_generic",
         prompt="Define a generic `struct Stack[T] { items: [T] }` with an impl block providing `Stack[T].new()` (static, empty stack), `push(inout self, x: T)`, `pop(inout self) -> Option[T]`, `peek(self) -> Option[T]` and `size(self) -> Int`.",
         signature="struct Stack[T] { items: [T] }",
         reference="""struct Stack[T] { items: [T] }

impl Stack[T] {
    fn new() -> Stack[T] { Stack { items: [] } }
    fn push(inout self, x: T) { self.items.push(x) }
    fn pop(inout self) -> Option[T] { self.items.pop() }
    fn peek(self) -> Option[T] { self.items.last() }
    fn size(self) -> Int { self.items.len() }
}""",
         tests="""test "stack" {
    var s = Stack[Int].new()
    assert(s.size() == 0)
    assert(s.pop() == None)
    s.push(1)
    s.push(2)
    assert(s.peek() == Some(2))
    assert(s.pop() == Some(2))
    assert(s.size() == 1)
    var t = Stack[Str].new()
    t.push("a")
    assert(t.peek() == Some("a"))
}"""),
    dict(id="clamp_index",
         prompt="Implement `clamp_index`, which maps any `i` into the range 0..n-1 by clamping (values below 0 become 0, values >= n become n - 1). It must have the contract `requires n > 0` and `ensures 0 <= result && result < n`, and `pg verify` must prove the postcondition (not just check it at run time).",
         signature="fn clamp_index(i: Int, n: Int) -> Int",
         verify="clamp_index",
         reference="""fn clamp_index(i: Int, n: Int) -> Int
    requires n > 0
    ensures 0 <= result && result < n
{
    if i < 0 { 0 } else if i >= n { n - 1 } else { i }
}""",
         tests="""test "clamp_index" {
    assert(clamp_index(-5, 3) == 0)
    assert(clamp_index(1, 3) == 1)
    assert(clamp_index(7, 3) == 2)
}"""),
    dict(id="sum_to_n",
         prompt="Implement `sum_to`, the sum 0 + 1 + ... + n, with a loop (no closed formula). It must have the contract `requires 0 <= n && n <= 1000` and `ensures result >= 0`, and `pg verify` must prove the postcondition (add a loop invariant if needed).",
         signature="fn sum_to(n: Int) -> Int",
         verify="sum_to",
         reference="""fn sum_to(n: Int) -> Int
    requires 0 <= n && n <= 1000
    ensures result >= 0
{
    var s = 0
    var i = 0
    while i <= n
        invariant s >= 0 && i >= 0
    {
        s += i
        i += 1
    }
    s
}""",
         tests="""test "sum_to" {
    assert(sum_to(0) == 0)
    assert(sum_to(10) == 55)
    assert(sum_to(1000) == 500500)
}"""),
    dict(id="percent",
         prompt="Define the refinement type `type Percent = Int where self >= 0 && self <= 100` and implement `discount`, which returns the price after a discount of `p` percent, rounded down: discount(99, 50) is 49 (99 * 0.5 = 49.5).",
         signature="fn discount(price: Int, p: Percent) -> Int",
         reference="""type Percent = Int where self >= 0 && self <= 100

fn discount(price: Int, p: Percent) -> Int {
    price * (100 - p) / 100
}""",
         tests="""test "discount" {
    assert(discount(200, 10) == 180)
    assert(discount(99, 50) == 49)
    assert(discount(10, 0) == 10)
    assert(discount(10, 100) == 0)
}"""),
    dict(id="json_names",
         prompt="`text` is a JSON array of objects. Return the value of the string member \"name\" of every object that has one, in order; objects without a string \"name\" are skipped. If `text` is not valid JSON or not an array, return Err with any message. Use `import std.json`.",
         signature="fn names(text: Str) -> Result[[Str], Str]",
         reference="""import std.json

fn names(text: Str) -> Result[[Str], Str] {
    let j = json.parse(text)?
    let items = match j.as_array() {
        Some(xs) => xs,
        None => return Err("not an array"),
    }
    var out: [Str] = []
    for it in items {
        match it.get("name") {
            Some(v) => match v.as_str() {
                Some(s) => out.push(s),
                None => {}
            },
            None => {}
        }
    }
    Ok(out)
}""",
         tests="""test "names" {
    assert(names("[\\"x\\"]").unwrap() == [])
    assert(names("[\\{\\"name\\": \\"ann\\"\\}, \\{\\"age\\": 3\\}, \\{\\"name\\": 5\\}, \\{\\"name\\": \\"bo\\"\\}]") == Ok(["ann", "bo"]))
    assert(names("\\{").is_err())
    assert(names("3").is_err())
}"""),
    dict(id="matmul",
         prompt="Multiply two matrices given as arrays of rows. Return Err(\"dimension mismatch\") if the number of columns of `a` differs from the number of rows of `b` (an empty `a` has zero columns).",
         signature="fn matmul(a: [[Int]], b: [[Int]]) -> Result[[[Int]], Str]",
         reference="""fn matmul(a: [[Int]], b: [[Int]]) -> Result[[[Int]], Str] {
    let cols = if a.len() == 0 { 0 } else { a[0].len() }
    if cols != b.len() { return Err("dimension mismatch") }
    let m = if b.len() == 0 { 0 } else { b[0].len() }
    var out: [[Int]] = []
    for i in 0..a.len() {
        var row: [Int] = []
        for j in 0..m {
            var s = 0
            for k in 0..cols { s += a[i][k] * b[k][j] }
            row.push(s)
        }
        out.push(row)
    }
    Ok(out)
}""",
         tests="""test "matmul" {
    assert(matmul([[1, 2], [3, 4]], [[5, 6], [7, 8]]) == Ok([[19, 22], [43, 50]]))
    assert(matmul([[1, 2, 3]], [[1], [2], [3]]) == Ok([[14]]))
    assert(matmul([[1, 2]], [[1, 2]]) == Err("dimension mismatch"))
}"""),
    dict(id="tokenize",
         prompt="Given `enum Token { Num(Int), Op(Str), LParen, RParen }` (define it exactly), split an arithmetic expression into tokens. Numbers are runs of decimal digits; `+ - * /` are operators; spaces are skipped. Return Err with a message for any other character.",
         signature="fn tokenize(s: Str) -> Result[[Token], Str]",
         reference="""enum Token { Num(Int), Op(Str), LParen, RParen }

fn tokenize(s: Str) -> Result[[Token], Str] {
    let cs = s.chars()
    var out: [Token] = []
    var i = 0
    while i < cs.len() {
        let c = cs[i]
        if c.is_digit() {
            var j = i
            var n = 0
            while j < cs.len() && cs[j].is_digit() {
                n = n * 10 + cs[j].parse_int().unwrap()
                j += 1
            }
            out.push(Num(n))
            i = j
            continue
        }
        if c == " " {
        } else if c == "(" { out.push(LParen) }
        else if c == ")" { out.push(RParen) }
        else if c == "+" || c == "-" || c == "*" || c == "/" { out.push(Op(c)) }
        else { return Err("unexpected {c}") }
        i += 1
    }
    Ok(out)
}""",
         tests="""test "tokenize" {
    assert(tokenize("12+(3 * 45)") == Ok([Num(12), Op("+"), LParen, Num(3), Op("*"), Num(45), RParen]))
    assert(tokenize("") == Ok([]))
    assert(tokenize("1 % 2").is_err())
}"""),
    dict(id="insertion_sort",
         prompt="Sort `xs` in place in increasing order with insertion sort (do not call a library sort).",
         signature="fn insertion_sort(inout xs: [Int])",
         reference="""fn insertion_sort(inout xs: [Int]) {
    for i in 1..xs.len() {
        var j = i
        while j > 0 && xs[j - 1] > xs[j] {
            swap(&xs, j - 1, j)
            j -= 1
        }
    }
}""",
         tests="""test "insertion_sort" {
    var a = [5, 2, 9, 1, 5, 6]
    insertion_sort(&a)
    assert(a == [1, 2, 5, 5, 6, 9])
    var e: [Int] = []
    insertion_sort(&e)
    assert(e == [])
}"""),
    dict(id="group_anagrams",
         prompt="Group words that are anagrams of each other (same letters in any order). Groups appear in the order of their first word's first appearance; inside a group, words keep their original order.",
         signature="fn group_anagrams(words: [Str]) -> [[Str]]",
         reference="""fn group_anagrams(words: [Str]) -> [[Str]] {
    var index: HashMap[Str, Int] = HashMap.new()
    var groups: [[Str]] = []
    for w in words {
        let key = w.chars().sorted().join("")
        match index.get(key) {
            Some(i) => groups[i].push(w),
            None => {
                index.set(key, groups.len())
                groups.push([w])
            }
        }
    }
    groups
}""",
         tests="""test "group_anagrams" {
    assert(group_anagrams(["eat", "tea", "tan", "ate", "nat", "bat"]) == [["eat", "tea", "ate"], ["tan", "nat"], ["bat"]])
    assert(group_anagrams([]) == [])
}"""),
    dict(id="merge_intervals",
         prompt="Merge overlapping closed intervals (a, b) with a <= b. Intervals that touch ((1, 3) and (3, 5)) are merged. Return the merged intervals sorted by start.",
         signature="fn merge_intervals(xs: [(Int, Int)]) -> [(Int, Int)]",
         reference="""fn merge_intervals(xs: [(Int, Int)]) -> [(Int, Int)] {
    let s = xs.sorted()
    var out: [(Int, Int)] = []
    for iv in s {
        let (a, b) = iv
        if out.len() > 0 {
            let (pa, pb) = out[out.len() - 1]
            if a <= pb {
                out[out.len() - 1] = (pa, max(pb, b))
                continue
            }
        }
        out.push((a, b))
    }
    out
}""",
         tests="""test "merge_intervals" {
    assert(merge_intervals([(1, 3), (8, 10), (2, 6), (15, 18)]) == [(1, 6), (8, 10), (15, 18)])
    assert(merge_intervals([(1, 3), (3, 5)]) == [(1, 5)])
    assert(merge_intervals([]) == [])
}"""),
    dict(id="make_adder",
         prompt="Return a function that adds `k` to its argument; `compose` returns the function x -> g(f(x)).",
         signature="fn make_adder(k: Int) -> fn(Int) -> Int\nfn compose(f: fn(Int) -> Int, g: fn(Int) -> Int) -> fn(Int) -> Int",
         reference="""fn make_adder(k: Int) -> fn(Int) -> Int {
    fn(x) { x + k }
}

fn compose(f: fn(Int) -> Int, g: fn(Int) -> Int) -> fn(Int) -> Int {
    fn(x) { g(f(x)) }
}""",
         tests="""test "closures" {
    let add3 = make_adder(3)
    assert(add3(4) == 7)
    let h = compose(make_adder(1), fn(x) { x * 10 })
    assert(h(2) == 30)
}"""),
    dict(id="follow_links",
         prompt="`links` maps a page to the next page. Starting from `start`, follow exactly `steps` links and return the page reached, or None if a page on the way has no link.",
         signature="fn follow(links: HashMap[Str, Str], start: Str, steps: Int) -> Option[Str]",
         reference="""fn follow(links: HashMap[Str, Str], start: Str, steps: Int) -> Option[Str] {
    var cur = start
    for _ in 0..steps {
        cur = links.get(cur)?
    }
    Some(cur)
}""",
         tests="""test "follow" {
    var m: HashMap[Str, Str] = HashMap.new()
    m.set("a", "b")
    m.set("b", "c")
    assert(follow(m, "a", 0) == Some("a"))
    assert(follow(m, "a", 2) == Some("c"))
    assert(follow(m, "a", 3) == None)
}"""),
    dict(id="format_table",
         prompt="Format rows of (name, value) as lines \"<name padded with spaces on the right to the longest name> <value with 2 decimals, padded on the left to width 8>\", joined with \"\\n\" (no trailing newline).",
         signature="fn format_table(rows: [(Str, Float)]) -> Str",
         reference="""fn format_table(rows: [(Str, Float)]) -> Str {
    var w = 0
    for r in rows {
        let (n, _) = r
        w = max(w, n.len())
    }
    rows.map(fn(r) {
        let (n, v) = r
        n.pad_right(w) + " " + v.to_fixed(2).pad_left(8)
    }).join("\\n")
}""",
         tests="""test "format_table" {
    assert(format_table([("a", 1.5), ("bcd", 10.0)]) == "a       1.50\\nbcd    10.00")
    assert(format_table([]) == "")
}"""),
    dict(id="word_freq_top",
         prompt="Return the `k` most frequent words of `text` (words are separated by whitespace, compared case-insensitively and returned in lower case), most frequent first; ties are broken alphabetically.",
         signature="fn top_words(text: Str, k: Int) -> [Str]",
         reference="""fn top_words(text: Str, k: Int) -> [Str] {
    var counts: Map[Str, Int] = Map.new()
    for w in text.to_lower().words() { counts.set(w, counts.get_or(w, 0) + 1) }
    let pairs = counts.entries().map(fn(e) {
        let (w, c) = e
        (0 - c, w)
    }).sorted()
    pairs.take(k).map(fn(p) {
        let (_, w) = p
        w
    })
}""",
         tests="""test "top_words" {
    assert(top_words("b a B c a b", 2) == ["b", "a"])
    assert(top_words("x y z", 2) == ["x", "y"])
    assert(top_words("", 3) == [])
}"""),
    dict(id="safe_div_chain",
         prompt="Define `enum MathError { DivByZero, Negative(Int) }`. `safe_div(a, b)` returns a / b (truncating) or DivByZero; `safe_sqrt(x)` returns the integer square root (largest r with r*r <= x) or Negative(x) when x < 0. `compute(a, b)` returns safe_sqrt(safe_div(a, b)), propagating errors with `?`.",
         signature="fn safe_div(a: Int, b: Int) -> Result[Int, MathError]\nfn safe_sqrt(x: Int) -> Result[Int, MathError]\nfn compute(a: Int, b: Int) -> Result[Int, MathError]",
         reference="""enum MathError { DivByZero, Negative(Int) }

fn safe_div(a: Int, b: Int) -> Result[Int, MathError] {
    if b == 0 { Err(DivByZero) } else { Ok(a / b) }
}

fn safe_sqrt(x: Int) -> Result[Int, MathError] {
    if x < 0 { return Err(Negative(x)) }
    var r = 0
    while (r + 1) * (r + 1) <= x { r += 1 }
    Ok(r)
}

fn compute(a: Int, b: Int) -> Result[Int, MathError] {
    let q = safe_div(a, b)?
    safe_sqrt(q)
}""",
         tests="""test "compute" {
    assert(compute(50, 2) == Ok(5))
    assert(compute(1, 0) == Err(DivByZero))
    assert(compute(-9, 1) == Err(Negative(-9)))
    assert(safe_sqrt(15) == Ok(3))
}"""),
]
