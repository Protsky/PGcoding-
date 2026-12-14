#include <cstdint>
#include <cstdio>
#include <numeric>
#include <vector>
// 5M elements with no arguments: an input the compiler cannot see
int main(int argc, char **) {
    int64_t n = 5000000 + argc - 1;
    std::vector<int64_t> xs(n);
    std::iota(xs.begin(), xs.end(), 0);
    int64_t total = 0;
    for (int64_t r = 0; r < 10; r++) {
        total += std::accumulate(xs.begin(), xs.end(), int64_t{0}, [r](int64_t acc, int64_t x) {
            int64_t y = x * 3 + r;
            return y % 2 == 0 ? acc + y : acc;
        });
    }
    std::printf("%lld\n", (long long)total);
}
