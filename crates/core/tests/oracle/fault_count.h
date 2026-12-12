/* Page-fault counts of the fault probes (page_faults.c, heap_meta_faults.c, heap_first_faults.c), read by
 * crates/core/tests/support/fault_count.rs. A count is every fault, minor and major: a page the page cache no
 * longer holds is read back by a major fault, which ru_minflt alone misses. The report also names the major
 * faults of the process and its waited-for children and, in the harness's warm-up run, lists the mappings, so the
 * harness can pin the files the probe maps and drop a run with a major fault. The counting helpers are inlined into
 * their callers: a function of its own would sit in the probe's .text, outside the hot group, and add a text window
 * (a fault) to the start-up count (D-X.49). */
#ifndef NIJI_FAULT_COUNT_H
#define NIJI_FAULT_COUNT_H
#include <stdio.h>
#include <sys/resource.h>

/* Every fault in `ru`. */
static inline __attribute__((always_inline)) long fault_count_of(const struct rusage *ru) {
    return ru->ru_minflt + ru->ru_majflt;
}

/* Every fault of this process so far: one getrusage, nothing else (regen.sh ends a phase mode's warm-up at the
 * first getrusage). */
static inline __attribute__((always_inline)) long fault_count(void) {
    struct rusage ru;
    return getrusage(RUSAGE_SELF, &ru) == 0 ? fault_count_of(&ru) : -1000000;
}

static inline __attribute__((always_inline)) long fault_count_sys(long nr, long a, long b, long c) {
    long r;
    __asm__ volatile("syscall" : "=a"(r) : "a"(nr), "D"(a), "S"(b), "d"(c) : "rcx", "r11", "memory");
    return r;
}

extern char **environ;

/* Whether the environment holds NIJI_MAPS=1 (the harness's warm-up run). Compares with immediates: a counted or
 * traced run reads no new data and calls nothing. */
static inline __attribute__((always_inline)) int fault_count_maps_wanted(void) {
    for (char **e = environ; *e != NULL; e++) {
        const char *s = *e;
        if (s[0] == 'N' && s[1] == 'I' && s[2] == 'J' && s[3] == 'I' && s[4] == '_' && s[5] == 'M' && s[6] == 'A' &&
            s[7] == 'P' && s[8] == 'S' && s[9] == '=' && s[10] == '1' && s[11] == '\0')
            return 1;
    }
    return 0;
}

/* Copies /proc/self/maps to stderr. Only a warm-up run calls it, after its count; system calls of its own add no
 * library function to the probe. */
static __attribute__((noinline, unused)) void fault_count_maps(void) {
    char buf[4096];
    long fd = fault_count_sys(2 /* open */, (long)"/proc/self/maps", 0 /* O_RDONLY */, 0);
    if (fd < 0)
        return;
    long n;
    while ((n = fault_count_sys(0 /* read */, fd, (long)buf, sizeof buf)) > 0 && fault_count_sys(1 /* write */, 2, (long)buf, n) == n)
        ;
    fault_count_sys(3 /* close */, fd, 0, 0);
}

/* Prints "faults <n> major <m>" on stderr, `n` the measured count, `m` the major faults of this process and its
 * waited-for children (-1 if unknown), then, asked by NIJI_MAPS=1, this process's mappings. */
static inline __attribute__((always_inline)) void fault_count_report(long n) {
    struct rusage ru;
    long major = getrusage(RUSAGE_SELF, &ru) == 0 ? ru.ru_majflt : -1;
    if (major >= 0)
        major = getrusage(RUSAGE_CHILDREN, &ru) == 0 ? major + ru.ru_majflt : -1;
    fprintf(stderr, "faults %ld major %ld\n", n, major);
    if (fault_count_maps_wanted())
        fault_count_maps();
}

/* Moves the stack pointer down to one fixed offset in its page (the frame address 2 KiB into a page). The
 * randomized layout puts the initial stack at any 16-byte offset, so a counted path's frames reach a new stack
 * page in some runs and not in others; from a fixed offset they touch the same stack pages every run. Use it first
 * in main, before the first count. */
#define FAULT_COUNT_FIX_STACK()                                                                                    \
    do {                                                                                                           \
        unsigned long fault_count_fp_ = (unsigned long)__builtin_frame_address(0);                                \
        char *volatile fault_count_pad_ = __builtin_alloca((fault_count_fp_ - 2048) & 4095);                      \
        (void)fault_count_pad_;                                                                                    \
    } while (0)
#endif
