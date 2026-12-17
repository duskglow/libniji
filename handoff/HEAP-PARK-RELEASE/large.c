/* Counts for the large-block keeper and thread churn, run under base, head and glibc by shape.sh:
 *   large hot N    N x (malloc 1 MiB, write a byte, free): per pair, user and all instructions, minor faults
 *   large churn N  N x (pthread_create + join of a thread using 25 classes and a 1 MiB block): the same
 *   large burst    3 x 12 MiB written in full, all freed: Private_Dirty kB kept after the free
 * Counters are inherited by the created threads; one warm-up step stays out of the counts. */
#define _GNU_SOURCE
#include <linux/perf_event.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/resource.h>
#include <sys/syscall.h>
#include <unistd.h>

static int counter(int user_only)
{
    struct perf_event_attr a;
    memset(&a, 0, sizeof a);
    a.size = sizeof a;
    a.type = PERF_TYPE_HARDWARE;
    a.config = PERF_COUNT_HW_INSTRUCTIONS;
    a.disabled = 1;
    a.inherit = 1;
    a.exclude_hv = 1;
    a.exclude_kernel = (unsigned)user_only;
    return (int)syscall(SYS_perf_event_open, &a, 0, -1, -1, 0UL);
}

static void hot(void)
{
    char *p = malloc(1 << 20);
    if (p)
        *(volatile char *)p = 1;
    free(p);
}

static const unsigned sizes[25] = {16, 24, 32, 48, 64, 80, 96, 128, 160, 192, 256, 320, 384,
                                   512, 640, 768, 1024, 1280, 1536, 2048, 3072, 4096, 8192, 16384, 32768};

static void *body(void *arg)
{
    (void)arg;
    void *p[25];
    for (int i = 0; i < 25; i++)
        if ((p[i] = malloc(sizes[i])))
            *(volatile char *)p[i] = 1;
    hot();
    for (int i = 0; i < 25; i++)
        free(p[i]);
    return NULL;
}

static void churn(void)
{
    pthread_t t;
    if (pthread_create(&t, NULL, body, NULL) == 0)
        pthread_join(t, NULL);
}

static long dirty_kb(void)
{
    FILE *f = fopen("/proc/self/smaps_rollup", "r");
    char line[256];
    long kb = -1;
    while (f && fgets(line, sizeof line, f))
        if (sscanf(line, "Private_Dirty: %ld kB", &kb) == 1)
            break;
    if (f)
        fclose(f);
    return kb;
}

int main(int argc, char **argv)
{
    const char *mode = argc > 1 ? argv[1] : "hot";
    long n = argc > 2 ? atol(argv[2]) : 100000;
    if (strcmp(mode, "burst") == 0) {
        long before = dirty_kb();
        char *b[3];
        for (int i = 0; i < 3; i++)
            if ((b[i] = malloc(12 << 20)))
                memset(b[i], 0x5a, 12 << 20);
        for (int i = 0; i < 3; i++)
            free(b[i]);
        printf("burst\t%ld\n", dirty_kb() - before);
        return 0;
    }
    void (*step)(void) = strcmp(mode, "churn") == 0 ? churn : hot;
    step();
    int fd[2] = {counter(1), counter(0)};
    struct rusage r0, r1;
    getrusage(RUSAGE_SELF, &r0);
    for (int i = 0; i < 2; i++)
        ioctl(fd[i], PERF_EVENT_IOC_ENABLE, 0);
    for (long i = 0; i < n; i++)
        step();
    for (int i = 0; i < 2; i++)
        ioctl(fd[i], PERF_EVENT_IOC_DISABLE, 0);
    getrusage(RUSAGE_SELF, &r1);
    unsigned long long v[2] = {0, 0};
    for (int i = 0; i < 2; i++)
        if (fd[i] < 0 || read(fd[i], &v[i], sizeof v[i]) != (ssize_t)sizeof v[i])
            return 1;
    printf("%s\t%.1f\t%.1f\t%.3f\n", mode, (double)v[0] / (double)n, (double)v[1] / (double)n,
           (double)(r1.ru_minflt - r0.ru_minflt) / (double)n);
    return 0;
}
