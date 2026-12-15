fn down(n: int) -> int {
    return down(n + 1) + 1
}

fn main() {
    print "start"
    print down(0)
}
