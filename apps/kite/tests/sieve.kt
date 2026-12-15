fn sieve(n: int) -> [bool] {
    var prime: [bool] = []
    var i = 0
    while i <= n {
        push(prime, i >= 2)
        i = i + 1
    }
    var p = 2
    while p * p <= n {
        if prime[p] {
            var m = p * p
            while m <= n {
                prime[m] = false
                m = m + p
            }
        }
        p = p + 1
    }
    return prime
}

fn main() {
    let ps = sieve(10000)
    var count = 0
    var last = 0
    var i = 0
    while i < len(ps) {
        if ps[i] {
            count = count + 1
            last = i
        }
        i = i + 1
    }
    print count
    print last
}
