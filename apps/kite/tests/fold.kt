// the optimizer folds constants but keeps a division by zero for run time
fn main() {
    print 2 * 3 + 1
    print "a" + "b" + str(12)
    print len("héllo")
    print 9223372036854775807 - 1 + 1
    if 1 > 2 {
        print "never"
    } else {
        print "folded branch"
    }
    while false {
        print "never"
    }
    print true || 1 / 0 == 0
    print 10 / (5 - 5)
    print "not reached"
}
