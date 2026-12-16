/* Growth that stays: allocate a burst, free it, report private dirty after each phase.
 * usage: burst <where: main|thread|threadexit> <keep: 0 = free all, k = keep every k-th> <cycles> <nblocks> [trim]
 * Sizes from a fixed LCG: 70% 16..256 B, 25% 256 B..4 KiB, 4.8% 4..64 KiB, 0.2% 128 KiB..1 MiB.
 * Every block is written in full. Reads /proc/self/smaps_rollup only. */
#include <malloc.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static unsigned long long seed = 12345;
static unsigned rnd(void) { seed = seed * 6364136223846793005ULL + 1442695040888963407ULL; return (unsigned)(seed >> 33); }
static size_t pick(void) {
    unsigned r = rnd() % 1000;
    if (r < 700) return 16 + rnd() % 241;
    if (r < 950) return 256 + rnd() % 3841;
    if (r < 998) return 4096 + rnd() % 61441;
    return (128 << 10) + rnd() % (896 << 10);
}
static long field(const char *name) {
    FILE *f = fopen("/proc/self/smaps_rollup", "r");
    char line[256]; long v = -1; size_t n = strlen(name);
    while (f && fgets(line, sizeof line, f))
        if (!strncmp(line, name, n) && line[n] == ':') { v = atol(line + n + 1); break; }
    if (f) fclose(f);
    return v;
}
static void show(const char *what, int cycle) {
    printf("%-22s cycle %2d  pdirty_kB %7ld  rss_kB %7ld  anon_kB %7ld\n", what, cycle,
           field("Private_Dirty"), field("Rss"), field("Anonymous"));
    fflush(stdout);
}
static int keep, cycles, nblocks;
static void **live, **kept;
static size_t nkept;
static void burst(int cycle) {
    for (int i = 0; i < nblocks; i++) { size_t s = pick(); live[i] = malloc(s); memset(live[i], 0x5a, s); }
    show("after alloc", cycle);
    for (int i = 0; i < nblocks; i++) {
        if (keep && i % keep == 0) kept[nkept++] = live[i]; else free(live[i]);
    }
}
static pthread_mutex_t mu = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t cv = PTHREAD_COND_INITIALIZER;
static int phase, done;
static void *worker(void *arg) {
    int stay = *(int *)arg;
    for (int c = 0; c < cycles; c++) burst(c);
    pthread_mutex_lock(&mu); done = 1; pthread_cond_signal(&cv);
    while (stay && phase == 0) pthread_cond_wait(&cv, &mu);
    pthread_mutex_unlock(&mu);
    return 0;
}
int main(int argc, char **argv) {
    if (argc < 5) return 2;
    const char *where = argv[1];
    keep = atoi(argv[2]); cycles = atoi(argv[3]); nblocks = atoi(argv[4]);
    int trim = argc > 5;
    live = calloc(nblocks, sizeof *live); kept = calloc((size_t)nblocks * cycles, sizeof *kept);
    show("start", 0);
    if (!strcmp(where, "main")) {
        for (int c = 0; c < cycles; c++) { burst(c); show("after free", c); }
    } else {
        int stay = !strcmp(where, "thread");
        pthread_t t; pthread_create(&t, 0, worker, &stay);
        pthread_mutex_lock(&mu); while (!done) pthread_cond_wait(&cv, &mu); pthread_mutex_unlock(&mu);
        if (!stay) pthread_join(t, 0);
        show(stay ? "after free (live thr)" : "after free (thr gone)", cycles - 1);
        if (stay) { pthread_mutex_lock(&mu); phase = 1; pthread_cond_signal(&cv); pthread_mutex_unlock(&mu); pthread_join(t, 0); show("after thread exit", cycles - 1); }
    }
    if (trim) { malloc_trim(0); show("after malloc_trim", cycles - 1); }
    return 0;
}
