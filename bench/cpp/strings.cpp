#include <cstdio>
#include <string>
#include <string_view>
int main() {
    long n = 300000;
    std::string text;
    for (long i = 0; i < n; i++)
        text += "item" + std::to_string(i) + "," + std::to_string(i * 7 % 1000) + ",name_" + std::to_string(i % 97) + "\n";
    long total = 0, long_names = 0;
    std::string_view all(text);
    size_t p = 0;
    while (p < all.size()) {
        size_t end = all.find('\n', p);
        std::string_view line = all.substr(p, end - p);
        size_t c1 = line.find(','), c2 = line.find(',', c1 + 1);
        total += std::stol(std::string(line.substr(c1 + 1, c2 - c1 - 1)));
        if (line.size() - c2 - 1 > 6) long_names++;
        p = end + 1;
    }
    std::printf("%zu %ld %ld\n", text.size(), total, long_names);
}
