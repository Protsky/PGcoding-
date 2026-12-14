"""PG-Eval held-out tasks: written after the card was revised from the results of
the easy and hard sets, and never used to tune the card or the diagnostics.
Use them to measure whether a change to the card or the compiler generalises."""

TASKS = [
    dict(id="queue",
         prompt="Define a generic `struct Queue[T] { front: [T], back: [T] }` (a queue made of two stacks) with an impl block providing `Queue[T].new()`, `enqueue(inout self, x: T)`, `dequeue(inout self) -> Option[T]` (first in, first out) and `len(self) -> Int`.",
         signature="struct Queue[T] { front: [T], back: [T] }",
         reference="""struct Queue[T] { front: [T], back: [T] }

impl Queue[T] {
    fn new() -> Queue[T] { Queue { front: [], back: [] } }
    fn enqueue(inout self, x: T) { self.back.push(x) }
    fn dequeue(inout self) -> Option[T] {
        if self.front.len() == 0 {
            while let Some(x) = self.back.pop() { self.front.push(x) }
        }
        self.front.pop()
    }
    fn len(self) -> Int { self.front.len() + self.back.len() }
}""",
         tests="""test "queue" {
    var q = Queue[Int].new()
    q.enqueue(1)
    q.enqueue(2)
    assert(q.dequeue() == Some(1))
    q.enqueue(3)
    assert(q.len() == 2)
    assert(q.dequeue() == Some(2))
    assert(q.dequeue() == Some(3))
    assert(q.dequeue() == None)
}"""),
    dict(id="weighted",
         prompt="Define a trait `Weighted` with `weight(self) -> Int` and a method `heavy(self) -> Bool` with a default body that returns `weight() > 100`. Define `struct Box { kg: Int }` (weight = kg) and `struct Crate { boxes: [Box] }` (weight = sum of its boxes plus 10) implementing it, and the generic `total_weight`.",
         signature="fn total_weight[T: Weighted](xs: [T]) -> Int",
         reference="""trait Weighted {
    fn weight(self) -> Int
    fn heavy(self) -> Bool { self.weight() > 100 }
}

struct Box { kg: Int }
struct Crate { boxes: [Box] }

impl Weighted for Box { fn weight(self) -> Int { self.kg } }

impl Weighted for Crate {
    fn weight(self) -> Int { total_weight(self.boxes) + 10 }
}

fn total_weight[T: Weighted](xs: [T]) -> Int {
    xs.fold(0, fn(acc, x) { acc + x.weight() })
}""",
         tests="""test "weighted" {
    assert(total_weight([Box { kg: 3 }, Box { kg: 4 }]) == 7)
    let c = Crate { boxes: [Box { kg: 50 }, Box { kg: 45 }] }
    assert(c.weight() == 105)
    assert(c.heavy())
    assert(!Box { kg: 100 }.heavy())
    assert(total_weight([c]) == 105)
}"""),
    dict(id="parse_time",
         prompt="Parse a time \"HH:MM\" into minutes since midnight. Define `enum TimeError { Format, Range(Int) }`: anything that is not two integer fields separated by one `:` is Format; an hour outside 0..23 gives Range(hour), a minute outside 0..59 gives Range(minute) (hour checked first).",
         signature="fn parse_time(s: Str) -> Result[Int, TimeError]",
         reference="""enum TimeError { Format, Range(Int) }

fn field(s: Str) -> Result[Int, TimeError] {
    match s.parse_int() {
        Some(n) => Ok(n),
        None => Err(Format),
    }
}

fn parse_time(s: Str) -> Result[Int, TimeError] {
    let parts = s.split(":")
    if parts.len() != 2 { return Err(Format) }
    let h = field(parts[0])?
    let m = field(parts[1])?
    if h < 0 || h > 23 { return Err(Range(h)) }
    if m < 0 || m > 59 { return Err(Range(m)) }
    Ok(h * 60 + m)
}""",
         tests="""test "parse_time" {
    assert(parse_time("07:30") == Ok(450))
    assert(parse_time("23:59") == Ok(1439))
    assert(parse_time("24:00") == Err(Range(24)))
    assert(parse_time("10:75") == Err(Range(75)))
    assert(parse_time("10-30") == Err(Format))
    assert(parse_time("a:10") == Err(Format))
    assert(parse_time("1:2:3") == Err(Format))
}"""),
    dict(id="json_active",
         prompt="`text` is a JSON array of objects. Count the objects whose member \"active\" is the boolean true. Return Err with any message if the text is not valid JSON or not an array. Use `import std.json`.",
         signature="fn count_active(text: Str) -> Result[Int, Str]",
         reference="""import std.json

fn count_active(text: Str) -> Result[Int, Str] {
    match json.parse(text)? {
        json.Array(items) => {
            var n = 0
            for it in items {
                if let Some(json.Boolean(true)) = it.get("active") { n += 1 }
            }
            Ok(n)
        }
        _ => Err("not an array"),
    }
}""",
         tests="""test "count_active" {
    assert(count_active("[\\{\\"active\\": true\\}, \\{\\"active\\": false\\}, \\{\\"active\\": 1\\}, \\{\\}, \\{\\"active\\": true\\}]") == Ok(2))
    assert(count_active("[]") == Ok(0))
    assert(count_active("\\{\\}").is_err())
    assert(count_active("[").is_err())
}"""),
    dict(id="abs_diff",
         prompt="Implement `abs_diff`, the absolute difference |a - b|, with the contract `requires -1000000000 <= a && a <= 1000000000 && -1000000000 <= b && b <= 1000000000` and `ensures result >= 0`; `pg verify` must prove the postcondition.",
         signature="fn abs_diff(a: Int, b: Int) -> Int",
         verify="abs_diff",
         reference="""fn abs_diff(a: Int, b: Int) -> Int
    requires -1000000000 <= a && a <= 1000000000 && -1000000000 <= b && b <= 1000000000
    ensures result >= 0
{
    if a > b { a - b } else { b - a }
}""",
         tests="""test "abs_diff" {
    assert(abs_diff(3, 10) == 7)
    assert(abs_diff(-5, -9) == 4)
    assert(abs_diff(0, 0) == 0)
}"""),
    dict(id="count_pos",
         prompt="Count the strictly positive elements of `xs` with a loop over indices. The function must have `ensures 0 <= result && result <= xs.len()` and `pg verify` must prove it (use a loop invariant).",
         signature="fn count_pos(xs: [Int]) -> Int",
         verify="count_pos",
         reference="""fn count_pos(xs: [Int]) -> Int
    ensures 0 <= result && result <= xs.len()
{
    var n = 0
    var i = 0
    while i < xs.len()
        invariant 0 <= n && n <= i && i <= xs.len()
    {
        if xs[i] > 0 { n += 1 }
        i += 1
    }
    n
}""",
         tests="""test "count_pos" {
    assert(count_pos([]) == 0)
    assert(count_pos([1, -2, 3, 0]) == 2)
}"""),
    dict(id="linked_list",
         prompt="Given `enum List { Nil, Cons(Int, List) }` (define it exactly), implement `from_array` (keeps the order: [1, 2] is Cons(1, Cons(2, Nil))), `sum` and `reverse`.",
         signature="fn from_array(xs: [Int]) -> List\nfn sum(l: List) -> Int\nfn reverse(l: List) -> List",
         reference="""enum List { Nil, Cons(Int, List) }

fn from_array(xs: [Int]) -> List {
    var l = Nil
    var i = xs.len() - 1
    while i >= 0 {
        l = Cons(xs[i], l)
        i -= 1
    }
    l
}

fn sum(l: List) -> Int {
    match l {
        Nil => 0,
        Cons(x, rest) => x + sum(rest),
    }
}

fn reverse(l: List) -> List {
    var out = Nil
    var cur = l
    while let Cons(x, rest) = cur {
        out = Cons(x, out)
        cur = rest
    }
    out
}""",
         tests="""test "list" {
    let l = from_array([1, 2, 3])
    assert(l == Cons(1, Cons(2, Cons(3, Nil))))
    assert(sum(l) == 6)
    assert(reverse(l) == from_array([3, 2, 1]))
    assert(from_array([]) == Nil)
}"""),
    dict(id="second_word_len",
         prompt="Return the length (in bytes) of the second whitespace-separated word of `s`, or None if there is no second word.",
         signature="fn second_word_len(s: Str) -> Option[Int]",
         reference="""fn second_word_len(s: Str) -> Option[Int] {
    let ws = s.words()
    if ws.len() < 2 { None } else { Some(ws[1].len()) }
}""",
         tests="""test "second_word_len" {
    assert(second_word_len("hello  big world") == Some(3))
    assert(second_word_len("one") == None)
    assert(second_word_len("") == None)
}"""),
    dict(id="most_common_char",
         prompt="Return the character (as a one-character string) that occurs most often in `s`; on a tie, the one that occurs first in `s`. None for the empty string.",
         signature="fn most_common_char(s: Str) -> Option[Str]",
         reference="""fn most_common_char(s: Str) -> Option[Str] {
    var counts: HashMap[Str, Int] = HashMap.new()
    for c in s.chars() { counts.update(c, 0, fn(n) { n + 1 }) }
    var best: Option[Str] = None
    var best_n = 0
    for c in s.chars() {
        let n = counts.get_or(c, 0)
        if n > best_n {
            best = Some(c)
            best_n = n
        }
    }
    best
}""",
         tests="""test "most_common_char" {
    assert(most_common_char("abracadabra") == Some("a"))
    assert(most_common_char("xyzzy") == Some("y"))
    assert(most_common_char("ba") == Some("b"))
    assert(most_common_char("") == None)
}"""),
    dict(id="counter_bump",
         prompt="Define `struct Counter { counts: [Int] }`. `bump` adds 1 to counts[i], growing the array with zeros first when `i` is past its end (i >= 0).",
         signature="fn bump(inout c: Counter, i: Int)",
         reference="""struct Counter { counts: [Int] }

fn bump(inout c: Counter, i: Int) {
    while c.counts.len() <= i { c.counts.push(0) }
    c.counts[i] += 1
}""",
         tests="""test "bump" {
    var c = Counter { counts: [] }
    bump(&c, 2)
    bump(&c, 0)
    bump(&c, 2)
    assert(c.counts == [1, 0, 2])
}"""),
    dict(id="apply_n",
         prompt="Apply `f` to `x` exactly `n` times (n >= 0) and return the result.",
         signature="fn apply_n(f: fn(Int) -> Int, n: Int, x: Int) -> Int",
         reference="""fn apply_n(f: fn(Int) -> Int, n: Int, x: Int) -> Int {
    var v = x
    for _ in 0..n { v = f(v) }
    v
}""",
         tests="""test "apply_n" {
    assert(apply_n(fn(v) { v * 2 }, 10, 1) == 1024)
    assert(apply_n(fn(v) { v + 3 }, 0, 5) == 5)
}"""),
    dict(id="common",
         prompt="Return the values that occur in both `a` and `b`, without duplicates, in increasing order.",
         signature="fn common(a: [Int], b: [Int]) -> [Int]",
         reference="""fn common(a: [Int], b: [Int]) -> [Int] {
    Set.from(a).intersection(Set.from(b)).to_array().sorted()
}""",
         tests="""test "common" {
    assert(common([5, 1, 3, 3, 9], [3, 9, 9, 2, 5]) == [3, 5, 9])
    assert(common([], [1]) == [])
}"""),
    dict(id="wrap",
         prompt="Greedy word wrap: split `text` into words (separated by whitespace) and pack them into lines of at most `width` bytes, words separated by one space. A word longer than `width` gets a line of its own. Return the lines.",
         signature="fn wrap(text: Str, width: Int) -> [Str]",
         reference="""fn wrap(text: Str, width: Int) -> [Str] {
    var out: [Str] = []
    var cur = ""
    for w in text.words() {
        if cur == "" { cur = w }
        else if cur.len() + 1 + w.len() <= width { cur = cur + " " + w }
        else {
            out.push(cur)
            cur = w
        }
    }
    if cur != "" { out.push(cur) }
    out
}""",
         tests="""test "wrap" {
    assert(wrap("the quick brown fox jumps", 10) == ["the quick", "brown fox", "jumps"])
    assert(wrap("extraordinary a", 5) == ["extraordinary", "a"])
    assert(wrap("", 5) == [])
}"""),
    dict(id="sort_people",
         prompt="Sort (name, age) pairs by age, oldest first; people of the same age by name in increasing order.",
         signature="fn sort_people(xs: [(Str, Int)]) -> [(Str, Int)]",
         reference="""fn sort_people(xs: [(Str, Int)]) -> [(Str, Int)] {
    xs.sort_by(fn(a, b) {
        let (na, aa) = a
        let (nb, ab) = b
        if aa != ab { ab - aa } else { na.cmp(nb) }
    })
}""",
         tests="""test "sort_people" {
    assert(sort_people([("bob", 30), ("al", 40), ("cy", 30)]) == [("al", 40), ("bob", 30), ("cy", 30)])
    assert(sort_people([]) == [])
}"""),
    dict(id="histogram",
         prompt="Return a text histogram: for each (label, count) one line \"<label>: <count stars>\", lines joined with \"\\n\". Labels are padded on the right with spaces to the longest label.",
         signature="fn histogram(rows: [(Str, Int)]) -> Str",
         reference="""fn histogram(rows: [(Str, Int)]) -> Str {
    var w = 0
    for r in rows {
        let (l, _) = r
        w = max(w, l.len())
    }
    rows.map(fn(r) {
        let (l, n) = r
        l.pad_right(w) + ": " + "*".repeat(n)
    }).join("\\n")
}""",
         tests="""test "histogram" {
    assert(histogram([("a", 3), ("bcd", 1)]) == "a  : ***\\nbcd: *")
    assert(histogram([]) == "")
}"""),
]
