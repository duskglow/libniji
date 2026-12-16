/* Cost side of a heap policy.
 * usage: churn small <live MiB> <iterations>: a live set of mixed 16..1024 B blocks, each iteration frees one
 *          at random, allocates a replacement and reads+writes 4 random live blocks (TLB-heavy).
 *        churn large <KiB> <iterations>: malloc a block, write every page, free it (the hot large path). */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static unsigned long long s = 88172645463325252ULL;
static unsigned long long rnd(void) { s ^= s << 13; s ^= s >> 7; s ^= s << 17; return s; }
int main(int argc, char **argv) {
    if (argc < 4) return 2;
    long it = atol(argv[3]);
    unsigned long long sum = 0;
    if (!strcmp(argv[1], "large")) {
        size_t sz = strtoul(argv[2], 0, 0) << 10;
        for (long i = 0; i < it; i++) {
            char *p = malloc(sz);
            for (size_t o = 0; o < sz; o += 4096) p[o] = (char)i;
            sum += (unsigned char)p[sz / 2];
            free(p);
        }
    } else {
        size_t live = strtoul(argv[2], 0, 0) << 20, n = live / 300;
        char **p = malloc(n * sizeof *p);
        size_t *z = malloc(n * sizeof *z);
        for (size_t i = 0; i < n; i++) { z[i] = 16 + rnd() % 1009; p[i] = malloc(z[i]); memset(p[i], 1, z[i]); }
        for (long i = 0; i < it; i++) {
            size_t k = rnd() % n;
            free(p[k]); z[k] = 16 + rnd() % 1009; p[k] = malloc(z[k]); p[k][0] = 1;
            for (int j = 0; j < 4; j++) { size_t q = rnd() % n; sum += (unsigned char)p[q][0]; p[q][z[q] - 1]++; }
        }
    }
    printf("sum %llu\n", sum);
    return 0;
}
