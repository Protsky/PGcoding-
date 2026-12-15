fn classify(n: int) -> str {
    if n < 0 {
        return "negative"
    } else if n == 0 {
        return "zero"
    } else if n % 2 == 0 {
        return "even"
    }
    return "odd"
}

fn first_square_over(limit: int) -> int {
    var i = 0
    while true {
        i = i + 1
        if i * i > limit {
            return i
        }
    }
    return 0
}

fn main() {
    print classify(0 - 3) + " " + classify(0) + " " + classify(4) + " " + classify(7)
    print first_square_over(50)
    // break and continue in nested loops leave only the inner loop
    var out: [int] = []
    var i = 0
    while i < 4 {
        i = i + 1
        var j = 0
        while j < 4 {
            j = j + 1
            if j == 2 {
                continue
            }
            if j > i {
                break
            }
            push(out, i * 10 + j)
        }
    }
    print out
    // && and || do not evaluate their right side when the left decides
    let xs: [int] = []
    print len(xs) > 0 && xs[0] == 1
    print len(xs) == 0 || xs[0] == 1
    print !(1 > 2) && true
    print 0 - 7 / 2
    print (0 - 7) / 2
    print (0 - 7) % 2
}
