// arrays are shared references: a function that changes one changes the caller's
fn fill(xs: [int], n: int) {
    var i = 0
    while i < n {
        push(xs, i * i)
        i = i + 1
    }
}

fn sum(xs: [int]) -> int {
    var s = 0
    var i = 0
    while i < len(xs) {
        s = s + xs[i]
        i = i + 1
    }
    return s
}

fn main() {
    var xs: [int] = []
    fill(xs, 5)
    print xs
    print sum(xs)
    let ys = xs
    ys[0] = 100
    print xs[0]
    print pop(xs)
    print len(ys)
    var grid: [[int]] = []
    var r = 0
    while r < 3 {
        push(grid, [r, r + 1, r + 2])
        r = r + 1
    }
    grid[1][2] = 0 - 7
    print grid
    print len(grid[2])
    let names = ["ann", "bo"]
    push(names, "cy")
    print names
}
