/* Page-fault counts of the fault probes (page_faults.c, heap_meta_faults.c, heap_first_faults.c), read by
 * crates/core/tests/support/fault_count.rs. A count is every fault, minor and major: a page the page cache no
 * longer holds is read back by a major fault, which ru_minflt alone misses. The report also names the major
 * faults of the process and its waited-for children; the harness pins the probe's files in the page cache and
 * refuses a run with a major fault, since its count was shaped by the page cache, not by the program. */
#ifndef NIJI_FAULT_COUNT_H
#define NIJI_FAULT_COUNT_H
#include <stdio.h>
#include <sys/resource.h>

/* Every fault in `ru`. */
static long fault_count_of(const struct rusage *ru) {
    return ru->ru_minflt + ru->ru_majflt;
}

/* Every fault of this process so far: one getrusage, nothing else (regen.sh ends a phase mode's warm-up at the
 * first getrusage). */
static long fault_count(void) {
    struct rusage ru;
    return getrusage(RUSAGE_SELF, &ru) == 0 ? fault_count_of(&ru) : -1000000;
}

/* Prints "faults <n> major <m>" on stderr: `n` the measured count, `m` the major faults of this process and its
 * waited-for children (-1 if unknown). */
static void fault_count_report(long n) {
    struct rusage self, children;
    long major = getrusage(RUSAGE_SELF, &self) == 0 && getrusage(RUSAGE_CHILDREN, &children) == 0 ? self.ru_majflt + children.ru_majflt : -1;
    fprintf(stderr, "faults %ld major %ld\n", n, major);
}
#endif
