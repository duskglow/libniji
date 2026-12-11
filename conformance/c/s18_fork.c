/* Spec §18.2 and §22.4: fork in a threaded process. atfork handlers run in order (prepare
 * newest first; parent and child oldest first); malloc works in the child while another
 * parent thread was allocating (the library's locks are taken around the fork); only the
 * calling thread exists in the child; _Fork runs no handlers; the child of a threaded parent
 * still takes stream locks (D-22.38); vfork suspends the parent until
 * the child exits; clone runs a function on a new stack; a process-shared robust mutex whose
 * owner process dies reports EOWNERDEAD. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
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

/* Whether `pid` sleeps (`/proc/<pid>/stat` state S): -1 unreadable. */
static int sleeping(pid_t pid)
{
    char path[64], buf[256];
    snprintf(path, sizeof path, "/proc/%d/stat", (int)pid);
    int fd = open(path, O_RDONLY);
    if (fd < 0)
        return -1;
    ssize_t n = read(fd, buf, sizeof buf - 1);
    close(fd);
    if (n <= 0)
        return -1;
    buf[n] = 0;
    char *p = strrchr(buf, ')');
    return p != NULL && p[1] == ' ' && p[2] == 'S';
}

/* The child of a threaded parent has one thread and `__libc_single_threaded` reads 1 there,
 * but the library keeps the thread mode shared (D-22.38): a stream lock a parent thread held
 * at the fork is still taken, so the child's fputc waits for it instead of writing a stream
 * that thread may have left mid-update. 0 when it waits; 40 + n otherwise. */
static int fork_child_keeps_stream_locks(void)
{
    held = fopen("/dev/null", "w");
    /* Unbuffered: every fputc takes the general path, which locks unless the mode is alone. */
    if (held == NULL || setvbuf(held, NULL, _IONBF, 0) != 0 || fputc('a', held) != 'a')
        return 40;
    int ready[2];
    if (pipe(locked_pipe) != 0 || pipe(release_pipe) != 0 || pipe(ready) != 0)
        return 41;
    pthread_t t;
    char c = 0;
    if (pthread_create(&t, NULL, holder, NULL) != 0 || read(locked_pipe[0], &c, 1) != 1)
        return 42;
    pid_t pid = _Fork();
    if (pid == 0) {
        if (__libc_single_threaded != 1 || gettid() != getpid())
            _exit(1);
        if (write(ready[1], &c, 1) != 1)
            _exit(2);
        fputc('b', held); /* waits for good: the lock's holder does not exist here */
        _exit(3);
    }
    if (pid < 0 || read(ready[0], &c, 1) != 1)
        return 43;
    /* A hang guard, not a time limit: the child proves the semantics by sleeping in the
     * lock; a child that writes instead exits, and its status is the failure. */
    int r = 44;
    for (int i = 0; i < 100000; i++) {
        int st = 0;
        if (syscall(SYS_wait4, pid, &st, WNOHANG, NULL) == pid)
            return 45 + (((st & 0x7f) == 0) ? ((st >> 8) & 0xff) : 0);
        int s = sleeping(pid);
        if (s < 0) {
            fputs("s18_fork: /proc/<pid>/stat unreadable; fork-child stream lock not checked\n", stderr);
            r = 0;
            break;
        }
        if (s == 1) {
            r = 0;
            break;
        }
        struct timespec ts = {0, 1000000};
        nanosleep(&ts, NULL);
    }
    kill(pid, SIGKILL);
    reap(pid);
    if (write(release_pipe[1], &c, 1) != 1 || pthread_join(t, NULL) != 0)
        return 49;
    fclose(held);
    return r;
}

static int clone_fn(void *arg)
{
    *(volatile int *)arg = 7; /* CLONE_VM: the parent sees it */
    return 3;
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
    int held_r = fork_child_keeps_stream_locks();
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
