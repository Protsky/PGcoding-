#include <stdio.h>
int main(void) {
    long n = 4000, inside = 0;
    for (long y = 0; y < n; y++) {
        double ci = 2.0 * (double)y / (double)n - 1.0;
        for (long x = 0; x < n; x++) {
            double cr = 2.0 * (double)x / (double)n - 1.5, zr = 0, zi = 0;
            int i = 0, escaped = 0;
            while (i < 50 && !escaped) {
                double tr = zr * zr - zi * zi + cr;
                zi = 2.0 * zr * zi + ci;
                zr = tr;
                if (zr * zr + zi * zi > 4.0) escaped = 1;
                i++;
            }
            if (!escaped) inside++;
        }
    }
    printf("%ld\n", inside);
}
