// `x = x + y` with a variable y: the fused append of the VM checks the sum like `+`
fn main() {
    var x = 9223372036854775800
    let step = 3
    var i = 0
    while i < 5 {
        x = x + step
        print x
        i = i + 1
    }
}
