fn fib(n: int) -> int {
    if n < 2 {
        return n
    }
    return fib(n - 1) + fib(n - 2)
}

fn main() {
    var i = 0
    var xs: [int] = []
    while i < 15 {
        push(xs, fib(i))
        i = i + 1
    }
    print xs
    print "fib(25) = " + str(fib(25))
}
