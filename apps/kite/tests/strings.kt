fn main() {
    let a = "kite"
    let b = "é😀"
    print a + "-" + b
    print len(a)
    print len(b)
    print "tab\there"
    print "quote \" and backslash \\"
    print "a" < "b"
    print "abc" < "abd"
    print "b" >= "abc"
    print a == "ki" + "te"
    print str(0 - 42) + str(true)
    var s = ""
    var i = 0
    while i < 5 {
        s = s + str(i)
        i = i + 1
    }
    print s
    print ["x", "y\n"]
}
