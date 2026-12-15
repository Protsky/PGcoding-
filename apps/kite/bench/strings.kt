// builds a string one piece at a time, then compares and measures pieces of it
fn main() {
    var s = ""
    var i = 0
    while i < 100000 {
        s = s + str(i % 10)
        i = i + 1
    }
    print len(s)
    var words: [str] = []
    i = 0
    while i < 100000 {
        push(words, "w" + str(i))
        i = i + 1
    }
    var less = 0
    i = 1
    while i < len(words) {
        if words[i - 1] < words[i] {
            less = less + 1
        }
        i = i + 1
    }
    print less
}
