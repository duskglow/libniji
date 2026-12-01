/* The heap's address space at the steps of GitHub issue #21 (HEAP-ADDRESS-SPACE): prints
 * "<step> <VmSize KiB>" per step to stdout (no stdio, so only the steps allocate). With an
 * argument N, RLIMIT_AS is first set to the VmSize at start plus N KiB, and every step must
 * still succeed (exit 10..12 names the step that failed); "-" sets no limit. With two more
 * arguments CPU and AT, the process moves itself to CPU (another NUMA node's, the migration
 * case) at point AT: 1 after malloc1, 2 halfway through
 * alloc, 3 after alloc, 4 after refill (exit 5: the move failed, 6: not running there after it).
 * With the argument "sshd", no limit: the steps run under a filter shaped like OpenSSH's preauth
 * sandbox, installed after the first allocation as sshd installs it after start-up, then the
 * large-block steps (exit 7: the filter could not be installed; 13..16: a large step failed).
 * "sshd-first" installs the same filter before the first allocation (as a program that sandboxes
 * itself first thing in main). "sshd-threads" installs, before the first allocation, a filter that
 * narrows only `mmap`'s flags as OpenSSH's does and allows every other call, then creates a thread
 * that allocates (exit 17: pthread_create failed, 18: the thread's allocation failed). */
#define _GNU_SOURCE
#include <errno.h>
#include <pthread.h>
#include <fcntl.h>
#include <linux/audit.h>
#include <linux/filter.h>
#include <linux/seccomp.h>
#include <stddef.h>
#include <sched.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/prctl.h>
#include <sys/resource.h>
#include <sys/syscall.h>
#include <unistd.h>

#define N 200000
static void *blocks[N];
static char buf[8192];

static long vmsize(void) {
    int fd = open("/proc/self/status", O_RDONLY);
    ssize_t n = fd < 0 ? -1 : read(fd, buf, sizeof buf - 1);
    if (fd >= 0) close(fd);
    buf[n > 0 ? n : 0] = 0;
    char *p = strstr(buf, "VmSize:");
    return p ? strtol(p + 7, 0, 10) : -1;
}


/* The "sshd" mode (MALLOC-SECCOMP-SSHD, D-3.27): after a warm-up allocation, the process puts
 * itself under a seccomp filter shaped like OpenSSH's preauth sandbox (sshd-auth, OpenSSH 10.0p1
 * sandbox-seccomp-filter.c): `mmap` with a flag outside MAP_PRIVATE|MAP_ANONYMOUS|MAP_FIXED|
 * MAP_FIXED_NOREPLACE fails with EINVAL, with a protection beyond read/write kills; `madvise`
 * takes six advices and answers the rest with EINVAL; the open and stat calls fail with EACCES;
 * a short list of other calls is allowed and every call not listed kills the process (SIGSYS).
 * Futex operations are not narrowed (the program is single-threaded); the move to another CPU
 * (the migration case, "sshd CPU AT") is allowed its two calls. */
static int quiet;

#define LD_NR BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, nr))
#define LD_ARG(i, hi) BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, args[i]) + ((hi) ? 4 : 0))
#define JEQ(k, t, f) BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, (k), (t), (f))
#define AND(k) BPF_STMT(BPF_ALU | BPF_AND | BPF_K, (k))
#define RET(k) BPF_STMT(BPF_RET | BPF_K, (k))
#define ERRNO(e) RET(SECCOMP_RET_ERRNO | ((e) & SECCOMP_RET_DATA))
#ifdef SECCOMP_RET_KILL_PROCESS
#define KILL RET(SECCOMP_RET_KILL_PROCESS)
#else
#define KILL RET(SECCOMP_RET_KILL)
#endif
#define DENY(nr, e) JEQ(nr, 0, 1), ERRNO(e)
#define ALLOW(nr) JEQ(nr, 0, 1), RET(SECCOMP_RET_ALLOW)
#define MMAP_FLAGS (MAP_PRIVATE | MAP_ANONYMOUS | MAP_FIXED | MAP_FIXED_NOREPLACE)
#define RW (PROT_READ | PROT_WRITE)

static int sandbox(int strict) {
    struct sock_filter f[] = {
        BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, arch)),
        JEQ(AUDIT_ARCH_X86_64, 1, 0),
        KILL,
        LD_NR,
        DENY(__NR_open, EACCES), DENY(__NR_openat, EACCES), DENY(__NR_stat, EACCES),
        DENY(__NR_lstat, EACCES), DENY(__NR_fstat, EACCES), DENY(__NR_newfstatat, EACCES),
        DENY(__NR_statx, EACCES),
        /* mmap: flags inside the mask (both words) or EINVAL; read/write protection or kill. */
        JEQ(__NR_mmap, 0, 12),
        LD_ARG(3, 0), AND(~(unsigned)MMAP_FLAGS), JEQ(0, 1, 0), ERRNO(EINVAL),
        LD_ARG(3, 1), JEQ(0, 1, 0), ERRNO(EINVAL),
        LD_ARG(2, 0), AND(~(unsigned)RW), JEQ(0, 0, 1), RET(SECCOMP_RET_ALLOW), KILL,
        /* mprotect: read/write protection or kill. */
        JEQ(__NR_mprotect, 0, 5),
        LD_ARG(2, 0), AND(~(unsigned)RW), JEQ(0, 0, 1), RET(SECCOMP_RET_ALLOW), KILL,
        /* madvise: six advices, the rest EINVAL. */
        JEQ(__NR_madvise, 0, 9),
        LD_ARG(2, 0),
        JEQ(MADV_NORMAL, 6, 0), JEQ(MADV_FREE, 5, 0), JEQ(MADV_DONTNEED, 4, 0),
        JEQ(MADV_DONTFORK, 3, 0), JEQ(MADV_DONTDUMP, 2, 0), JEQ(MADV_WIPEONFORK, 1, 0),
        ERRNO(EINVAL), RET(SECCOMP_RET_ALLOW),
        ALLOW(__NR_brk), ALLOW(__NR_munmap), ALLOW(__NR_mremap), ALLOW(__NR_futex),
        ALLOW(__NR_read), ALLOW(__NR_write), ALLOW(__NR_writev), ALLOW(__NR_close),
        ALLOW(__NR_exit), ALLOW(__NR_exit_group), ALLOW(__NR_getpid), ALLOW(__NR_gettid),
        ALLOW(__NR_getrandom), ALLOW(__NR_clock_gettime), ALLOW(__NR_gettimeofday),
        ALLOW(__NR_rt_sigprocmask), ALLOW(__NR_getuid), ALLOW(__NR_geteuid),
        /* Not OpenSSH's: the migration case's own move (move_point). */
        ALLOW(__NR_sched_setaffinity), ALLOW(__NR_getcpu),
        /* "sshd-threads": every call not listed is allowed (only mmap's flags are narrowed). */
#ifdef SECCOMP_RET_KILL_PROCESS
        RET(strict ? SECCOMP_RET_KILL_PROCESS : SECCOMP_RET_ALLOW),
#else
        RET(strict ? SECCOMP_RET_KILL : SECCOMP_RET_ALLOW),
#endif
    };
    struct sock_fprog prog = {(unsigned short)(sizeof f / sizeof f[0]), f};
    if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0 || prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &prog) != 0)
        return -1;
    quiet = 1;
    return 0;
}

/* After the issue's steps, the large-block grow paths: a mapping of its own, one aligned past a
 * page (over-mapped and trimmed), a zeroed one, and a resize (mremap). Exit 13..16 names the
 * step that failed. */
static int large_steps(void) {
    char *big = malloc(1 << 20);
    if (!big) return 13;
    void *al = 0;
    if (posix_memalign(&al, 1 << 20, 1 << 20) != 0) return 14;
    char *z = calloc(1, 8 << 20);
    if (!z || z[(8 << 20) - 1] != 0) return 15;
    big[0] = 1;
    char *more = realloc(big, 4 << 20);
    if (!more || more[0] != 1) return 16;
    free(more);
    free(al);
    free(z);
    return 0;
}
/* "sshd-threads": a thread whose stack and allocator cache are mapped under the filter. */
static void *thread_body(void *arg) {
    char *p = malloc(200);
    if (!p) return arg;
    p[199] = 1;
    free(p);
    return 0;
}

static char thread_failed;

static int thread_steps(void) {
    pthread_t t;
    void *res = 0;
    if (pthread_create(&t, 0, thread_body, &thread_failed) != 0) return 17;
    if (pthread_join(t, &res) != 0 || res != 0) return 18;
    return 0;
}

static void step(const char *name) {
    if (quiet) return;
    char line[64];
    int len = snprintf(line, sizeof line, "%s %ld\n", name, vmsize());
    if (write(1, line, (size_t)len) != len) _exit(3);
}

static int move_cpu = -1, move_at = -1;

/* The migration case: move to move_cpu at point `at` (the kernel moves a thread that leaves its
 * own CPU's set before sched_setaffinity returns). */
static void move_point(int at) {
    if (at != move_at) return;
    cpu_set_t s;
    CPU_ZERO(&s);
    CPU_SET(move_cpu, &s);
    if (sched_setaffinity(0, sizeof s, &s) != 0) _exit(5);
    if (sched_getcpu() != move_cpu) _exit(6);
}

int main(int argc, char **argv) {
    int sshd = argc > 1 && strncmp(argv[1], "sshd", 4) == 0;
    int first = sshd && strcmp(argv[1], "sshd-first") == 0;
    int threads = sshd && strcmp(argv[1], "sshd-threads") == 0;
    if (argc > 1 && !sshd && strcmp(argv[1], "-") != 0) {
        rlim_t lim = ((rlim_t)vmsize() + (rlim_t)strtol(argv[1], 0, 10)) * 1024;
        struct rlimit rl = {lim, lim};
        if (setrlimit(RLIMIT_AS, &rl) != 0) return 4;
    }
    if (argc > 3) {
        move_cpu = (int)strtol(argv[2], 0, 10);
        move_at = (int)strtol(argv[3], 0, 10);
    }
    if ((first || threads) && sandbox(first) != 0) return 7;
    if (threads) {
        int r = thread_steps();
        if (r) return r;
    }
    step("start");
    void *one = malloc(16);
    if (!one) return 9;
    if (sshd && !first && !threads && sandbox(1) != 0) return 7;
    step("malloc1");
    move_point(1);
    for (int i = 0; i < N; i++) {
        if (i == N / 2) move_point(2);
        if (!(blocks[i] = malloc(96 + (size_t)(i % 64)))) return 10;
    }
    step("alloc");
    move_point(3);
    for (int i = 1; i < N; i += 2) free(blocks[i]);
    for (int i = 1; i < N; i += 2)
        if (!(blocks[i] = malloc(120))) return 11;
    step("refill");
    move_point(4);
    for (int i = 0; i < N; i++) free(blocks[i]);
    void **arr = 0;
    size_t cap = 0;
    for (size_t i = 0; i < N; i++) {
        if (i == cap) {
            cap = cap ? 2 * cap : 1;
            void **a = realloc(arr, cap * sizeof *arr);
            if (!a) return 12;
            arr = a;
        }
        arr[i] = one;
    }
    step("realloc");
    free(arr);
    if (sshd) {
        int r = large_steps();
        if (r) return r;
    }
    free(one);
    return 0;
}
