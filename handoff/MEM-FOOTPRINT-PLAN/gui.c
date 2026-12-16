/* A GUI-shaped process: T threads, each with a few long-lived blocks in many classes, a burst of
 * small/medium blocks and a few image-sized large blocks, then the burst is freed ("window closed").
 * usage: gui <threads> <linger seconds> [large KiB, default 1024]
 * Reports private dirty / anonymous from /proc/self/smaps_rollup at each phase. */
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

static long field(const char *name) {
    FILE *f = fopen("/proc/self/smaps_rollup", "r");
    char line[256]; long v = -1; size_t n = strlen(name);
    while (f && fgets(line, sizeof line, f))
        if (!strncmp(line, name, n) && line[n] == ':') { v = atol(line + n + 1); break; }
    if (f) fclose(f);
    return v;
}
static void show(const char *what) {
    printf("%-34s pdirty_kB %7ld  anon_kB %7ld  rss_kB %7ld\n", what, field("Private_Dirty"), field("Anonymous"), field("Rss"));
    fflush(stdout);
}
static pthread_barrier_t b;
static size_t large;
static void *worker(void *arg) {
    unsigned long long s = (unsigned long long)(size_t)arg * 7919 + 1;
    void *keep[30 * 8], *burst[3000], *big[8];
    int k = 0;
    for (size_t sz = 16; sz <= 65536; sz = sz * 3 / 2 + 16)       /* ~25 sizes, 8 live blocks each */
        for (int j = 0; j < 8; j++) { keep[k] = malloc(sz); memset(keep[k], 1, sz); k++; }
    for (int i = 0; i < 3000; i++) {
        s = s * 6364136223846793005ULL + 1; size_t sz = 16 + (s >> 33) % ((s >> 60) < 12 ? 512 : 8192);
        burst[i] = malloc(sz); memset(burst[i], 2, sz);
    }
    for (int i = 0; i < 8; i++) { big[i] = malloc(large); memset(big[i], 3, large); }
    pthread_barrier_wait(&b);                                       /* main: steady + burst */
    pthread_barrier_wait(&b);
    for (int i = 0; i < 3000; i++) free(burst[i]);
    for (int i = 0; i < 8; i++) free(big[i]);
    pthread_barrier_wait(&b);                                       /* main: after free */
    pthread_barrier_wait(&b);                                       /* main: after linger */
    for (int i = 0; i < k; i++) free(keep[i]);
    return 0;
}
int main(int argc, char **argv) {
    if (argc < 3) return 2;
    int t = atoi(argv[1]), linger = atoi(argv[2]);
    large = (argc > 3 ? strtoul(argv[3], 0, 0) : 1024) << 10;
    pthread_t th[64];
    if (t > 64) t = 64;
    show("start");
    pthread_barrier_init(&b, 0, t + 1);
    for (int i = 0; i < t; i++) pthread_create(&th[i], 0, worker, (void *)(size_t)(i + 1));
    pthread_barrier_wait(&b); show("all threads: live set + burst");
    pthread_barrier_wait(&b);
    pthread_barrier_wait(&b); show("burst freed (threads alive)");
    for (int i = 0; i < linger / 10; i++) { sleep(10); char w[64]; snprintf(w, sizeof w, "  linger %3ds", (i + 1) * 10); show(w); }
    pthread_barrier_wait(&b);
    for (int i = 0; i < t; i++) pthread_join(th[i], 0);
    show("threads exited");
    return 0;
}
