/* "burst": Private_Dirty (kB) before 8 threads and after they exit;
 * each thread holds a set in 25 classes, a 3000-block burst and 8 x 1 MiB, all alive at once,
 * frees everything and exits. "pairs N": user instructions per thread create+join, the thread
 * doing 25 classes x 4 malloc/free and one 1 MiB malloc/free; counted over all threads
 * (perf_event inherit). */
#define _GNU_SOURCE
#include <linux/perf_event.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/syscall.h>
#include <unistd.h>

static pthread_barrier_t bar;

static long dirty(void)
{
    FILE *f = fopen("/proc/self/smaps_rollup", "r");
    char line[256];
    long kb = -1;
    while (f && fgets(line, sizeof line, f))
        if (sscanf(line, "Private_Dirty: %ld", &kb) == 1)
            break;
    if (f)
        fclose(f);
    return kb;
}

static void *burst(void *arg)
{
    (void)arg;
    void *set[25 * 40], *b[3000], *img[8];
    for (int i = 0; i < 25 * 40; i++) {
        size_t n = 16 + (size_t)(i % 25) * 48;
        set[i] = malloc(n);
        memset(set[i], 1, n);
    }
    unsigned s = 12345;
    for (int i = 0; i < 3000; i++) {
        s = s * 1103515245u + 12345u;
        size_t n = 16 + (s >> 8) % 4080;
        b[i] = malloc(n);
        memset(b[i], 2, n);
    }
    for (int i = 0; i < 8; i++) {
        img[i] = malloc(1 << 20);
        memset(img[i], 3, 1 << 20);
    }
    pthread_barrier_wait(&bar);
    for (int i = 0; i < 3000; i++)
        free(b[i]);
    for (int i = 0; i < 8; i++)
        free(img[i]);
    for (int i = 0; i < 25 * 40; i++)
        free(set[i]);
    return NULL;
}

static void *small(void *arg)
{
    (void)arg;
    void *p[100];
    for (int i = 0; i < 100; i++) {
        p[i] = malloc(16 + (size_t)(i % 25) * 48);
        *(volatile char *)p[i] = 1;
    }
    for (int i = 0; i < 100; i++)
        free(p[i]);
    void *big = malloc(1 << 20);
    *(volatile char *)big = 1;
    free(big);
    return NULL;
}

int main(int argc, char **argv)
{
    if (argc > 1 && strcmp(argv[1], "burst") == 0) {
        free(malloc(16));
        long d0 = dirty();
        pthread_t t[8];
        pthread_barrier_init(&bar, NULL, 8);
        for (int i = 0; i < 8; i++)
            pthread_create(&t[i], NULL, burst, NULL);
        for (int i = 0; i < 8; i++)
            pthread_join(t[i], NULL);
        printf("private_dirty_kB\tbefore_threads\t%ld\tafter_exit\t%ld\n", d0, dirty());
        return 0;
    }
    long n = argc > 2 ? atol(argv[2]) : 1000;
    struct perf_event_attr a;
    memset(&a, 0, sizeof a);
    a.size = sizeof a;
    a.type = PERF_TYPE_HARDWARE;
    a.config = PERF_COUNT_HW_INSTRUCTIONS;
    a.disabled = 1;
    a.inherit = 1;
    a.exclude_kernel = 1;
    a.exclude_hv = 1;
    pthread_t t;
    pthread_create(&t, NULL, small, NULL); /* warm: first thread, first cache */
    pthread_join(t, NULL);
    int fd = (int)syscall(SYS_perf_event_open, &a, 0, -1, -1, 0UL);
    ioctl(fd, PERF_EVENT_IOC_ENABLE, 0);
    for (long i = 0; i < n; i++) {
        pthread_create(&t, NULL, small, NULL);
        pthread_join(t, NULL);
    }
    ioctl(fd, PERF_EVENT_IOC_DISABLE, 0);
    unsigned long long v = 0;
    if (fd < 0 || read(fd, &v, sizeof v) != (ssize_t)sizeof v)
        return 1;
    printf("thread_create_exit_pair_user_instr\t%.1f\n", (double)v / (double)n);
    return 0;
}
