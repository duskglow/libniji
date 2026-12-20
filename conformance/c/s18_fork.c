/* Spec §18.2 and §22.4: fork in a threaded process. atfork handlers run in order (prepare
 * newest first; parent and child oldest first); malloc works in the child while another
 * parent thread was allocating (the library's locks are taken around the fork); only the
 * calling thread exists in the child; _Fork runs no handlers, and its child of a threaded parent
 * uses a stream another thread held (D-22.38); vfork suspends the parent until
 * the child exits; clone runs a function on a new stack; a process-shared robust mutex whose
 * owner process dies reports EOWNERDEAD. */
#define _GNU_SOURCE
#include <errno.h>
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static char log_[32];
static int nlog;
static void p1(void) { log_[nlog++] = 'p'; }
static void p2(void) { log_[nlog++] = 'q'; }
static void a1(void) { log_[nlog++] = 'a'; }
static void a2(void) { log_[nlog++] = 'b'; }
static void c1(void) { log_[nlog++] = 'c'; }
static void c2(void) { log_[nlog++] = 'd'; }

static volatile int stop;
static void *allocator(void *arg)
{
    (void)arg;
    while (!stop) {
        void *p = malloc(100);
        free(p);
        void *q = malloc(5000);
        free(q);
    }
    return NULL;
}

/* The status of the only child: its exit code, or 100 + signal. */
static int reap(pid_t pid)
{
    int st = 0;
    if (syscall(SYS_wait4, pid, &st, 0, NULL) != pid)
        return -1;
    if ((st & 0x7f) == 0)
        return (st >> 8) & 0xff;
    return 100 + (st & 0x7f);
}

/* A parent thread holds the stream lock of `held` across a _Fork (D-22.38). */
extern char __libc_single_threaded;
static FILE *held;
static int locked_pipe[2], release_pipe[2];
static void *holder(void *arg)
{
    (void)arg;
    char c = 0;
    flockfile(held);
    if (write(locked_pipe[1], &c, 1) != 1 || read(release_pipe[0], &c, 1) != 1)
        abort();
    funlockfile(held);
    return NULL;
}

/* The _Fork child of a threaded parent (D-22.38): one thread, `__libc_single_threaded` reads 1
 * for the program, and a stream whose lock another parent thread held at the fork is usable
 * (the child frees locks whose holders are gone; the library's thread mode stays shared there).
 * 0 on success; 40 + n otherwise. The holder is released on every path, so exit's flush does
 * not wait for it. */
static int fork_child_uses_streams_a_gone_thread_held(void)
{
    held = fopen("/dev/null", "w");
    /* Unbuffered: every fputc takes the general path, which takes the stream lock. */
    if (held == NULL || setvbuf(held, NULL, _IONBF, 0) != 0 || fputc('a', held) != 'a')
        return 40;
    if (pipe(locked_pipe) != 0 || pipe(release_pipe) != 0)
        return 41;
    pthread_t t;
    char c = 0;
    if (pthread_create(&t, NULL, holder, NULL) != 0 || read(locked_pipe[0], &c, 1) != 1)
        return 42;
    pid_t pid = _Fork();
    if (pid == 0) {
        if (__libc_single_threaded != 1 || gettid() != getpid())
            _exit(1);
        if (fputc('b', held) != 'b' || ftrylockfile(held) != 0)
            _exit(2);
        funlockfile(held);
        _exit(0);
    }
    /* A hang guard, not a time limit: a child that waits for the gone holder never exits. */
    int r = 43;
    for (int i = 0; pid > 0 && i < 100000; i++) {
        int st = 0;
        if (syscall(SYS_wait4, pid, &st, WNOHANG, NULL) == pid) {
            r = (st & 0x7f) == 0 ? ((st >> 8) & 0xff) : 100 + (st & 0x7f);
            r = r == 0 ? 0 : 44 + (r < 3 ? r : 3);
            pid = 0;
            break;
        }
        struct timespec ts = {0, 1000000};
        nanosleep(&ts, NULL);
    }
    if (pid > 0) {
        kill(pid, SIGKILL);
        reap(pid);
    }
    if (write(release_pipe[1], &c, 1) != 1 || pthread_join(t, NULL) != 0)
        return 48;
    fclose(held);
    return r;
}

static int clone_fn(void *arg)
{
    *(volatile int *)arg = 7; /* CLONE_VM: the parent sees it */
    return 3;
}

/* Invoke 4-arg and 5-arg clone() with %rsp at `top` immediately below a PROT_NONE guard page so
 * an unconditional 7th-argument read at 8(%rsp) faults with SIGSEGV. */
__attribute__((noinline))
static int call_clone4_at_top(void *top, int (*fn)(void *), void *stack, int flags, void *arg)
{
    int ret;
    void *saved_rsp;
    __asm__ volatile(
        "movq %%rsp, %1\n\t"
        "movq %2, %%rsp\n\t"
        "xorl %%eax, %%eax\n\t"
        "call clone\n\t"
        "movq %1, %%rsp\n\t"
        : "=&a"(ret), "=&b"(saved_rsp), "+r"(top), "+D"(fn), "+S"(stack), "+d"(flags), "+c"(arg)
        :
        : "r8", "r9", "r10", "r11", "memory", "cc"
    );
    return ret;
}

__attribute__((noinline))
static int call_clone5_at_top(void *top, int (*fn)(void *), void *stack, int flags, void *arg, int *ptid)
{
    int ret;
    void *saved_rsp;
    register int *r8_ptid __asm__("r8") = ptid;
    __asm__ volatile(
        "movq %%rsp, %1\n\t"
        "movq %2, %%rsp\n\t"
        "xorl %%eax, %%eax\n\t"
        "call clone\n\t"
        "movq %1, %%rsp\n\t"
        : "=&a"(ret), "=&b"(saved_rsp), "+r"(top), "+D"(fn), "+S"(stack), "+d"(flags), "+c"(arg), "+r"(r8_ptid)
        :
        : "r9", "r10", "r11", "memory", "cc"
    );
    return ret;
}

int main(void)
{
    if (pthread_atfork(p1, a1, c1) != 0 || pthread_atfork(p2, a2, c2) != 0)
        return 1;
    pthread_t t;
    pthread_create(&t, NULL, allocator, NULL);
    for (int round = 0; round < 50; round++) {
        nlog = 0;
        pid_t pid = fork();
        if (pid < 0)
            return 2;
        if (pid == 0) {
            if (nlog != 4 || memcmp(log_, "qpcd", 4) != 0)
                _exit(10);
            for (int i = 0; i < 1000; i++) {
                void *p = malloc((size_t)(i % 300) + 1);
                if (p == NULL)
                    _exit(11);
                free(p);
            }
            /* Only this thread: its TID is the process ID. */
            if (gettid() != getpid())
                _exit(12);
            _exit(0);
        }
        if (nlog != 4 || memcmp(log_, "qpab", 4) != 0)
            return 3;
        int st = reap(pid);
        if (st != 0)
            return 20 + st % 20;
    }
    stop = 1;
    pthread_join(t, NULL);

    nlog = 0;
    pid_t pid = _Fork();
    if (pid == 0)
        _exit(nlog == 0 ? 0 : 1);
    if (nlog != 0 || reap(pid) != 0)
        return 4;
    int held_r = fork_child_uses_streams_a_gone_thread_held();
    if (held_r != 0)
        return held_r;

    volatile int shared = 0;
    pid = vfork();
    if (pid == 0) {
        shared = 1;
        _exit(5);
    }
    if (reap(pid) != 5 || shared != 1)
        return 5; /* the child shares the parent's memory (D-18.1) */

    static char stack[64 * 1024];
    volatile int seen = 0;
    pid_t c = clone(clone_fn, stack + sizeof stack, CLONE_VM | SIGCHLD, (void *)&seen);
    if (c <= 0 || reap(c) != 3 || seen != 7)
        return 6;

    /* Guard-page check (s18_2_c_0): clone() without CLONE_CHILD_SETTID/CLONE_CHILD_CLEARTID must
     * not read the seventh argument from the caller's stack (8(%rsp)). */
    size_t st_sz = 64 * 1024;
    char *st = mmap(NULL, st_sz + 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (st == MAP_FAILED || mprotect(st + st_sz, 4096, PROT_NONE) != 0)
        return 60;
    void *top = st + st_sz;
    seen = 0;
    c = call_clone4_at_top(top, clone_fn, stack + sizeof stack, CLONE_VM | SIGCHLD, (void *)&seen);
    if (c <= 0 || reap(c) != 3 || seen != 7)
        return 61;
    seen = 0;
    int ptid = 0;
    c = call_clone5_at_top(top, clone_fn, stack + sizeof stack, CLONE_VM | CLONE_PARENT_SETTID | SIGCHLD, (void *)&seen, &ptid);
    if (c <= 0 || reap(c) != 3 || seen != 7 || ptid != c)
        return 62;
    if (munmap(st, st_sz + 4096) != 0)
        return 63;
    seen = 0;
    volatile int ctid = 0;
    c = clone(clone_fn, stack + sizeof stack, CLONE_VM | CLONE_CHILD_SETTID | SIGCHLD, (void *)&seen, NULL, NULL, &ctid);
    if (c <= 0 || reap(c) != 3 || seen != 7 || ctid != c)
        return 64;

    /* A process-shared robust mutex whose owner process exits holding it. */
    pthread_mutex_t *m = mmap(NULL, sizeof *m, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
    if (m == MAP_FAILED)
        return 7;
    pthread_mutexattr_t ma;
    pthread_mutexattr_init(&ma);
    pthread_mutexattr_setpshared(&ma, PTHREAD_PROCESS_SHARED);
    pthread_mutexattr_setrobust(&ma, PTHREAD_MUTEX_ROBUST);
    pthread_mutex_init(m, &ma);
    pid = fork();
    if (pid == 0) {
        pthread_mutex_lock(m);
        _exit(0);
    }
    if (reap(pid) != 0)
        return 8;
    if (pthread_mutex_lock(m) != EOWNERDEAD || pthread_mutex_consistent(m) != 0 || pthread_mutex_unlock(m) != 0)
        return 9;
    return 0;
}
