/* rep_window: ns per memset / memcpy call at the sizes where the rep-string windows start and end (D-4.14).
 * A timing tool, not a probe of behaviour. One process measures every size once for one setting; the driver
 * (tools/probe/rep_window.sh) starts it once per setting in interleaved rounds. The setting comes from the
 * environment (glibc.cpu.x86_rep_stosb_threshold / x86_rep_movsb_threshold), not from this program. Build static
 * against libniji:
 *   gcc -std=gnu17 -O2 -fno-builtin -static -nostdlib -I <tree>/include <tree>/target/niji/niji-crt1.o \
 *       rep_window.c <tree>/target/niji/libc.a -lgcc -o rep_window
 * Usage: rep_window set|copy. Output lines: <mode> <place> <size> <ns per call> (best of 7 batches).
 * Places, set: a0 (64-byte aligned), a16 (16 mod 64: a malloc block), u7 (+7), all cache-hot (the same buffer
 * every call); c16 (16 mod 64, cold: see below). Copy: a0 (source and destination
 * agree modulo 64, the placement the rep movsb window takes; c0: the same, both cold, walking 64 MiB). */
#define _GNU_SOURCE
#include <stdint.h>
#include <stdio.h>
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

static const size_t set_sizes[] = {1024, 1280, 1536, 1792, 2048, 2304, 2560, 2816, 3072, 3328, 3584, 3840, 4096,
    6144, 8192, 16384, 24576, 32768, 34816, 36864, 40960, 49152, 65536, 98304, 131072, 196608, 262144, 327680,
    393216, 524288, 786432, 1048576, 2097152, 4194304, 8388608};
static const size_t copy_sizes[] = {2048, 3072, 3584, 4096, 4608, 5120, 5632, 6144, 7168, 8192, 12288, 16384};

int main(int argc, char **argv) {
    int copy = argc > 1 && argv[1][0] == 'c';
    size_t span = 16u << 20;
    char *a = mmap(0, span * 2 + 8192, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (a == MAP_FAILED) return 2;
    memset(a, 1, span * 2 + 8192);
    char *b = a + span + 4096;
    const size_t *sizes = copy ? copy_sizes : set_sizes;
    unsigned count = copy ? sizeof copy_sizes / sizeof *copy_sizes : sizeof set_sizes / sizeof *set_sizes;
    /* c16: a cold destination, 16 mod 64, each call at the next 64-byte boundary past the previous fill in a
     * 64 MiB region (larger than the last-level cache of the classes timed), wrapping. */
    size_t cold = 64u << 20;
    char *c = mmap(0, cold + (8u << 20) + 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (c == MAP_FAILED) return 2;
    memset(c, 1, cold + (8u << 20) + 4096);
    static const char *const set_places[] = {"a0", "a16", "u7", "c16"};
    static const unsigned set_off[] = {0, 16, 7, 16};
    /* c0 (copy): cold source and destination, both 64-byte aligned, walking the two halves of the 64 MiB region. */
    static const char *const copy_places[] = {"a0", "c0"};
    unsigned places = copy ? 2 : 4;
    for (unsigned pl = 0; pl < places; pl++) {
        for (unsigned i = 0; i < count; i++) {
            size_t n = sizes[i];
            char *d = copy ? b + 2048 : b + set_off[pl];
            const char *s = a;
            size_t step = (n + 63) & ~(size_t)63, pos = 0;
            long iters = (long)(((size_t)8 << 20) / n);
            if (iters < 4) iters = 4;
            double best = 1e30;
            for (int r = 0; r < 7; r++) {
                double t0 = now();
                for (long k = 0; k < iters; k++) {
                    if (copy && pl == 1) {
                        d = c + pos;
                        s = c + cold / 2 + pos;
                        pos = pos + step >= cold / 2 ? 0 : pos + step;
                    } else if (pl == 3) {
                        d = c + pos + set_off[pl];
                        pos = pos + step >= cold ? 0 : pos + step;
                    }
                    if (copy) f_cp(d, s, n); else f_st(d, (int)(k & 0xff), n);
                    __asm__ volatile("" ::: "memory");
                }
                double t = (now() - t0) / iters;
                if (t < best) best = t;
            }
            printf("%s %s %zu %.2f\n", copy ? "copy" : "set", copy ? copy_places[pl] : set_places[pl], n, best);
        }
    }
    return 0;
}
