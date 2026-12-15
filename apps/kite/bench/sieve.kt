fn main() {
    let n = 2000000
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
    var count = 0
    i = 0
    while i <= n {
        if prime[i] {
            count = count + 1
        }
        i = i + 1
    }
    print count
}
