#include <cstdint>
#include <cstdio>
#include <unordered_map>
int main() {
    int64_t n = 1000000, seed = 42, hits = 0, sum = 0;
    std::unordered_map<int64_t, int64_t> m;
    for (int64_t i = 0; i < n; i++) {
        seed = (seed * 1103515245 + 12345) % 2147483648;
        m[seed % (n * 2)] = i;
    }
    for (int64_t i = 0; i < n * 2; i++) {
        auto it = m.find(i);
        if (it != m.end()) { hits++; sum += it->second % 1000; }
    }
    std::printf("%zu %lld %lld\n", m.size(), (long long)hits, (long long)sum);
}
