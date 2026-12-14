/* Page-fault counts of the fault probes (page_faults.c, heap_meta_faults.c, heap_first_faults.c), read by
 * crates/core/tests/support/fault_count.rs. A count is every fault, minor and major: a page the page cache no
 * longer holds is read back by a major fault, which ru_minflt alone misses. The report also names the major
 * faults of the process and its waited-for children and, in the harness's warm-up run, lists the mappings, so the
 * harness can pin the files the probe maps and drop a run with a major fault. The counting helpers are inlined into
 * their callers: a function of its own would sit in the probe's .text, outside the hot group, and add a text window
 * (a fault) to the start-up count (D-X.49). */
#ifndef NIJI_FAULT_COUNT_H
#define NIJI_FAULT_COUNT_H
#include <elf.h>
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
    /* One integer conversion per call: libniji's printf writes such a format on its short path, and page_faults.c's
     * modes are traced for the start-up layout (tools/hottext/regen.sh), so a format of two conversions would add
     * the general renderer to every mode's traced set (WINDOW-BIN-BYTES). */
    fprintf(stderr, "faults %ld", n);
    fprintf(stderr, " major %ld\n", major);
    if (fault_count_maps_wanted())
        fault_count_maps();
}

/* The program's own ELF header (the linker defines the symbol when the headers are in a loaded segment). */
extern const Elf64_Ehdr __ehdr_start;

/* Maps every page of the program's loaded segments (text, read-only data, data, bss) and the 128 KiB of stack below
 * the caller, so a count taken after it holds only the pages the measured code maps or allocates (the heap's).
 * Otherwise whether a call's text, a constant or a global sits on a page already touched depends on the link
 * layout, and whether a frame reaches a new stack page on the stack's random offset and the size of the
 * environment. Each writable page outside RELRO is written with its own value, so a later store takes no
 * copy-on-write fault. Call it from main, in a single-threaded probe, before the first count. */
static __attribute__((noinline, unused)) void fault_count_populate(void) {
    volatile unsigned char stack[128 * 1024];
    for (unsigned long o = 0; o < sizeof stack; o += 4096)
        stack[o] = 0;
    const unsigned char *base = (const unsigned char *)&__ehdr_start;
    const Elf64_Phdr *ph = (const Elf64_Phdr *)(base + __ehdr_start.e_phoff);
    unsigned long bias = 0, relro_lo = 0, relro_hi = 0;
    for (unsigned i = 0; i < __ehdr_start.e_phnum; i++)
        if (ph[i].p_type == PT_LOAD && ph[i].p_offset == 0)
            bias = (unsigned long)base - ph[i].p_vaddr;
    for (unsigned i = 0; i < __ehdr_start.e_phnum; i++)
        if (ph[i].p_type == PT_GNU_RELRO) {
            relro_lo = bias + ph[i].p_vaddr;
            relro_hi = relro_lo + ph[i].p_memsz;
        }
    for (unsigned i = 0; i < __ehdr_start.e_phnum; i++) {
        if (ph[i].p_type != PT_LOAD)
            continue;
        unsigned long hi = bias + ph[i].p_vaddr + ph[i].p_memsz;
        for (unsigned long p = (bias + ph[i].p_vaddr) & ~4095UL; p < hi; p += 4096) {
            volatile unsigned char *q = (volatile unsigned char *)p;
            unsigned char v = *q;
            if ((ph[i].p_flags & PF_W) && (p + 4096 <= relro_lo || p >= relro_hi))
                *q = v;
        }
    }
}
#endif
