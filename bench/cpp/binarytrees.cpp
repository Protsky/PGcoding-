#include <cstdio>
#include <memory>
struct Node {
    std::unique_ptr<Node> l, r;
};
static std::unique_ptr<Node> make(int d) {
    auto n = std::make_unique<Node>();
    if (d > 0) {
        n->l = make(d - 1);
        n->r = make(d - 1);
    }
    return n;
}
static long check(const Node &t) { return t.l ? 1 + check(*t.l) + check(*t.r) : 1; }
int main() {
    int max_depth = 18;
    std::printf("stretch %ld\n", check(*make(max_depth + 1)));
    auto long_lived = make(max_depth);
    for (int d = 4; d <= max_depth; d += 2) {
        long iters = 1L << (max_depth - d + 4), total = 0;
        for (long i = 0; i < iters; i++) total += check(*make(d));
        std::printf("%ld trees of depth %d check %ld\n", iters, d, total);
    }
    std::printf("long lived %ld\n", check(*long_lived));
}
