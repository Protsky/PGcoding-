// a variable ends with its block; a block's variable can reuse an outer name
fn main() {
    let x = 1
    if true {
        let x = "inner"
        print x
    }
    print x
    var total = 0
    var i = 0
    while i < 3 {
        i = i + 1
        let sq = i * i
        var acc = 0
        acc = acc + sq
        total = total + acc
    }
    print total
    if x == 1 {
        let y = [x, x]
        print y
    } else {
        let y = "never"
        print y
    }
}
