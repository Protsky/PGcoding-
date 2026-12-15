// found by the fuzzer (seed 4490): `a < b` on two str locals took the fused int compare
fn main() {
    let a = "apple"
    var b = "banana"
    if a < b {
        print "a first"
    }
    while b < a {
        print "never"
    }
    var i = 0
    while i < 3 {
        i = i + 1
        b = b + "!"
        if b < a {
            print "no"
        }
    }
    print b
}
