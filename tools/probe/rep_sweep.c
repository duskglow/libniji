/* rep_sweep: ns per memcpy / memset call over sizes 512 B to 1 MiB (MEMCPY-CLASS-TABLE).
 * A timing tool, not a probe of behaviour. One process measures every size once for one threshold setting; a
 * driver (tools/probe/rep_sweep.sh) starts it once per threshold in interleaved rounds, so thresholds compare
 * on the same host within minutes. The threshold comes from the environment (niji.cpu.rep_movsb_threshold /
 * niji.cpu.rep_stosb_threshold), not from this program. Build static against libniji:
 *   gcc -std=gnu17 -O2 -fno-builtin -static -nostdlib -I <tree>/include <tree>/target/niji/niji-crt1.o \
 *       rep_sweep.c <tree>/target/niji/libc.a -lgcc -o rep_sweep
 * Usage: rep_sweep copy|set. Output lines: <mode> <place> <size> <ns per call> (best of 7 batches). Places: a0
 * (copy: source and destination both 64-byte aligned, 2 KiB apart modulo 4 KiB; set: destination aligned),
 * d600 (copy: destination 600 bytes after the source modulo 4 KiB; set: destination +7). */
#define _GNU_SOURCE
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <sys/mman.h>

typedef void *(*cp_t)(void *, const void *, size_t);
typedef void *(*st_t)(void *, int, size_t);
static cp_t volatile f_cp = memcpy;
static st_t volatile f_st = memset;

static double now(void) {
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec * 1e9 + t.tv_nsec;
}

int main(int argc, char **argv) {
    int copy = argc > 1 && argv[1][0] == 'c';
    size_t span = 4u << 20;
    char *a = mmap(0, span * 2 + 8192, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (a == MAP_FAILED) return 2;
    memset(a, 1, span * 2 + 8192);
    char *b = a + span + 4096;
    static const size_t sizes[] = {512, 768, 1024, 1536, 2048, 3072, 4096, 6144, 8192, 12288, 16384, 24576, 32768,
        49152, 65536, 98304, 131072, 196608, 262144, 393216, 524288, 786432, 1048576};
    for (int pl = 0; pl < 2; pl++) {
        for (unsigned i = 0; i < sizeof sizes / sizeof *sizes; i++) {
            size_t n = sizes[i];
            char *d, *s = a;
            if (copy) d = pl ? b + 600 : b + 2048;
            else d = pl ? b + 7 : b;
            long iters = (long)(((size_t)8 << 20) / n);
            if (iters < 4) iters = 4;
            double best = 1e30;
            for (int r = 0; r < 7; r++) {
                double t0 = now();
                for (long k = 0; k < iters; k++) {
                    if (copy) f_cp(d, s, n); else f_st(d, (int)(k & 0xff), n);
                    __asm__ volatile("" ::: "memory");
                }
                double t = (now() - t0) / iters;
                if (t < best) best = t;
            }
            printf("%s %s %zu %.2f\n", copy ? "copy" : "set", pl ? "d600" : "a0", n, best);
        }
    }
    return 0;
}
