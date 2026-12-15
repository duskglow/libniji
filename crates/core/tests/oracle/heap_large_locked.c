/* Locked instructions per large malloc/free pair in a single-threaded process libniji started
 * (D-22.38, MUTEX-2): the large path takes its plain forms, so a pair of 256 KiB or 1 MiB pays
 * none. Counted in user space around the loop only with the CPU's retired-locked-instruction
 * event (Intel: 0xd0 umask 0x21, lock loads; AMD: 0x25 umask 0x0f, locks), the difference of a
 * 3000- and a 1000-pair run. The event is first calibrated on a loop of exactly one
 * `lock add` per step: it must count 0.8..1.2 per step, or the program skips.
 * stdout: "<row> <locked per pair>" per row; "skip <why>" when the counter cannot be used. */
#define _GNU_SOURCE
#include <cpuid.h>
#include <linux/perf_event.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/syscall.h>
#include <unistd.h>

static void *volatile sink;
static int word;

static void run(int which, long n) {
    for (long i = 0; i < n; i++) {
        if (which == 0) {
            __asm__ volatile("lock addl $1, %0" : "+m"(word));
        } else {
            void *p = malloc(which == 1 ? 256u << 10 : 1u << 20);
            sink = p;
            free(p);
        }
    }
}

/* Events per step of row `which`. */
static double per_step(int fd, int which) {
    uint64_t c[2];
    long n[2] = {1000, 3000};
    run(which, 100); /* warm: the kept-block cache and the table */
    for (int k = 0; k < 2; k++) {
        ioctl(fd, PERF_EVENT_IOC_RESET, 0);
        ioctl(fd, PERF_EVENT_IOC_ENABLE, 0);
        run(which, n[k]);
        ioctl(fd, PERF_EVENT_IOC_DISABLE, 0);
        if (read(fd, &c[k], 8) != 8) return -1;
    }
    /* Signed: noise in the shorter run can exceed the longer one; unsigned would wrap to a huge rate. */
    return (double)((int64_t)c[1] - (int64_t)c[0]) / 2000.0;
}

int main(void) {
    unsigned a, b, c, d;
    if (!__get_cpuid(0, &a, &b, &c, &d)) {
        printf("skip no cpuid\n");
        return 0;
    }
    uint64_t config;
    if (b == 0x756e6547 && d == 0x49656e69 && c == 0x6c65746e) config = 0x21d0;      /* GenuineIntel */
    else if (b == 0x68747541 && d == 0x69746e65 && c == 0x444d4163) config = 0x0f25; /* AuthenticAMD */
    else {
        printf("skip no known locked-instruction event for this CPU vendor\n");
        return 0;
    }
    struct perf_event_attr at;
    memset(&at, 0, sizeof at);
    at.size = sizeof at;
    at.type = PERF_TYPE_RAW;
    at.config = config;
    at.disabled = 1;
    at.exclude_kernel = 1;
    at.exclude_hv = 1;
    int fd = (int)syscall(SYS_perf_event_open, &at, 0, -1, -1, 0);
    if (fd < 0) {
        printf("skip the locked-instruction event cannot be opened\n");
        return 0;
    }
    double cal = per_step(fd, 0);
    if (cal < 0.8 || cal > 1.2) {
        printf("skip the event counts %.2f per locked add, not 1\n", cal);
        return 0;
    }
    printf("calibration %.2f\n", cal);
    printf("malloc_free_256k %.2f\n", per_step(fd, 1));
    printf("malloc_free_1m %.2f\n", per_step(fd, 2));
    return 0;
}
