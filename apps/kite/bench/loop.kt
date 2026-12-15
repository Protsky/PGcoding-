fn main() {
    var s = 0
    var i = 0
    while i < 10000000 {
        s = s + i % 7
        i = i + 1
    }
    print s
}
