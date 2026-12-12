/* Asynchronous I/O through <aio.h> (§11.11, s11_11_c_0): a lio_listio batch with LIO_WAIT that writes and
 * skips (LIO_NOP), a second batch that reads the data back, aio_error and aio_return on each request,
 * aio_suspend on finished requests, aio_cancel on a finished request (AIO_ALLDONE), and a single aio_write,
 * aio_fsync and aio_read polled to completion. Each operation names its request by the header's constants,
 * so a constant with the wrong value turns a write into a read (or a no-op) and the data check fails.
 * Last, a handler that runs inside aio_suspend before it sleeps (D-11.13): the call's read of the
 * list faults once (the block's page is PROT_NONE), and the SIGSEGV handler restores the page and
 * raises SIGUSR1, whose handler (SA_RESTART) runs at that point; aio_suspend must fail with EINTR
 * at once, not sleep out its timeout. A point the test controls, not a timer racing the host.
 * Then a thread cancelled inside aio_suspend, asleep or before its sleep, acts on it; a handler
 * that interrupts the sleep, or lands on its system call instruction (ptrace), ends it with EINTR.
 * Built on libniji's <aio.h> (the header's own test); by hand the part before that last check also
 * passes built on the reference's. */
/* NIJI-HEADERS: yes */
#define _GNU_SOURCE
#include <aio.h>
#include <pthread.h>
#include <sched.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <signal.h>
#include <time.h>
#include <sys/mman.h>
#include <sys/ptrace.h>
#include <sys/syscall.h>
#include <sys/user.h>
#include <sys/wait.h>
#include <unistd.h>

static int fail(int code, const char *what)
{
    fprintf(stderr, "FAIL %d: %s (errno %d)\n", code, what, errno);
    return code;
}

static void setup(struct aiocb *cb, int fd, int op, void *buf, size_t n, off_t off)
{
    memset(cb, 0, sizeof *cb);
    cb->aio_fildes = fd;
    cb->aio_lio_opcode = op;
    cb->aio_buf = buf;
    cb->aio_nbytes = n;
    cb->aio_offset = off;
    cb->aio_sigevent.sigev_notify = SIGEV_NONE;
}

static volatile sig_atomic_t usr1_runs;
static void *guard_page;
static long guard_len;
static void on_usr1(int s)
{
    (void)s;
    usr1_runs++;
}
static void on_segv(int s)
{
    (void)s;
    mprotect(guard_page, (size_t)guard_len, PROT_READ | PROT_WRITE);
    raise(SIGUSR1);
}

static int finish(struct aiocb *cb, ssize_t want);

/* A handler that runs after aio_suspend began, before it sleeps: -1 EINTR, without the timeout. */
static int handler_before_sleep(void)
{
    int p[2];
    if (pipe(p) != 0)
        return fail(19, "pipe");
    guard_len = sysconf(_SC_PAGESIZE);
    guard_page = mmap(NULL, (size_t)guard_len, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (guard_page == MAP_FAILED)
        return fail(20, "mmap");
    static char byte;
    struct aiocb *cb = guard_page;
    setup(cb, p[0], 0, &byte, 1, 0);
    if (aio_read(cb) != 0)
        return fail(21, "aio_read of an empty pipe");
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_handler = on_usr1;
    sa.sa_flags = SA_RESTART;
    sigaction(SIGUSR1, &sa, NULL);
    sa.sa_handler = on_segv;
    sigaction(SIGSEGV, &sa, NULL);
    const struct aiocb *list[1] = { cb };
    struct timespec ts = { 10, 0 };
    if (mprotect(guard_page, (size_t)guard_len, PROT_NONE) != 0)
        return fail(22, "mprotect");
    errno = 0;
    int r = aio_suspend(list, 1, &ts);
    int e = errno;
    mprotect(guard_page, (size_t)guard_len, PROT_READ | PROT_WRITE);
    if (usr1_runs != 1)
        return fail(23, "the SIGUSR1 handler did not run once inside aio_suspend");
    if (r != -1 || e != EINTR) {
        fprintf(stderr, "FAIL 24: aio_suspend after a handler ran before its sleep: %d errno %d, want -1 EINTR\n", r, e);
        return 24;
    }
    if (write(p[1], "x", 1) != 1 || !finish(cb, 1))
        return fail(25, "the request after the interrupted aio_suspend");
    close(p[0]);
    close(p[1]);
    return 0;
}

/* Cancellation of a thread inside aio_suspend (a cancellation point, D-11.13): the thread ends
 * with PTHREAD_CANCELED and never returns from the call. (a) The request arrives while the
 * thread sleeps in the call (its system call, read from /proc/<tid>/syscall, is futex);
 * (b) it is made inside the call before the sleep, by the SIGSEGV handler of a fault in the
 * call's read of the list, installed with the raw system call (so no handler of the program is
 * counted and only the sleep's own test of the request can act on it). (c) A handler with
 * SA_RESTART that interrupts the sleep ends the call with EINTR (the kernel would restart it). */
static volatile int cancel_tid, cancel_returned, asleep_r, asleep_e;
static int cancel_fault, asleep_signal;

static void on_segv_cancel(int s)
{
    (void)s;
    mprotect(guard_page, (size_t)guard_len, PROT_READ | PROT_WRITE);
    pthread_cancel(pthread_self());
}

static void *suspender(void *arg)
{
    const struct aiocb *list[1] = { arg };
    struct timespec ts = { asleep_signal ? 2 : 3600, 0 };
    cancel_tid = (int)syscall(SYS_gettid);
    if (cancel_fault)
        mprotect(guard_page, (size_t)guard_len, PROT_NONE);
    errno = 0;
    asleep_r = aio_suspend(list, 1, cancel_fault ? NULL : &ts);
    asleep_e = errno;
    cancel_returned = 1;
    return NULL;
}

/* 1 once the thread is in the futex system call, 0 if it never is within the budget, -1 when
 * /proc cannot tell. */
static int sleeping_in_futex(int tid)
{
    char path[64], buf[32];
    snprintf(path, sizeof path, "/proc/self/task/%d/syscall", tid);
    for (long i = 0; i < 1000000; i++) {
        FILE *f = fopen(path, "r");
        if (f == NULL)
            return -1;
        size_t n = fread(buf, 1, sizeof buf - 1, f);
        fclose(f);
        buf[n] = 0;
        if (strncmp(buf, "202 ", 4) == 0)
            return 1;
        sched_yield();
    }
    return 0;
}

/* mode 0: cancel while asleep; 1: cancel before the sleep; 2: SA_RESTART handler while asleep. */
static int cancel_inside(int mode)
{
    int fault = mode == 1;
    int p[2];
    if (pipe(p) != 0)
        return fail(26, "pipe");
    struct aiocb own;
    struct aiocb *cb = fault ? guard_page : &own;
    static char byte;
    setup(cb, p[0], 0, &byte, 1, 0);
    if (aio_read(cb) != 0)
        return fail(27, "aio_read of an empty pipe");
    /* The kernel's action, as the system call takes it, with the restorer it holds for SIGUSR1. */
    struct { void *handler; unsigned long flags; void *restorer; unsigned long mask; } k;
    if (syscall(SYS_rt_sigaction, SIGUSR1, NULL, &k, 8) != 0)
        return fail(33, "rt_sigaction read");
    k.handler = (void *)on_segv_cancel;
    k.mask = 0;
    if (syscall(SYS_rt_sigaction, SIGSEGV, &k, NULL, 8) != 0)
        return fail(34, "rt_sigaction SIGSEGV");
    cancel_fault = fault;
    asleep_signal = mode == 2;
    cancel_tid = 0;
    cancel_returned = 0;
    pthread_t t;
    if (pthread_create(&t, NULL, suspender, cb) != 0)
        return fail(28, "pthread_create");
    if (!fault) {
        while (cancel_tid == 0)
            sched_yield();
        int s = sleeping_in_futex(cancel_tid);
        if (s == 0)
            return fail(29, "the thread never slept in aio_suspend");
        if (s < 0)
            fprintf(stderr, "s11_aio_listio: /proc/self/task/<tid>/syscall unreadable; acting without seeing the sleep\n");
        if (mode == 2)
            pthread_kill(t, SIGUSR1);
        else
            pthread_cancel(t);
    }
    void *res = NULL;
    if (pthread_join(t, &res) != 0)
        return fail(30, "pthread_join");
    if (mode == 2) {
        if (asleep_r != -1 || asleep_e != EINTR) {
            fprintf(stderr, "FAIL 35: aio_suspend asleep, SA_RESTART handler: %d errno %d, want -1 EINTR\n", asleep_r, asleep_e);
            return 35;
        }
    } else if (res != PTHREAD_CANCELED || cancel_returned) {
        fprintf(stderr, "FAIL 31: thread cancelled inside aio_suspend (%s): returned %d, result %p, want PTHREAD_CANCELED\n",
                fault ? "before its sleep" : "while it sleeps", cancel_returned, res);
        return 31;
    }
    if (write(p[1], "x", 1) != 1 || !finish(cb, 1))
        return fail(32, "the request after the cancelled aio_suspend");
    close(p[0]);
    close(p[1]);
    return 0;
}

/* Wait for one request with aio_suspend, then check its status and its count. */
static int finish(struct aiocb *cb, ssize_t want)
{
    const struct aiocb *list[1] = { cb };
    struct timespec ts = { 30, 0 };
    while (aio_error(cb) == EINPROGRESS)
        if (aio_suspend(list, 1, &ts) != 0 && errno != EINTR)
            return 0;
    return aio_error(cb) == 0 && aio_return(cb) == want;
}

/* (d) A signal that arrives with the thread standing on the sleep's system call instruction,
 * after the window's checks: a traced child is single-stepped through aio_suspend until it is
 * about to execute futex(FUTEX_WAIT_BITSET | FUTEX_PRIVATE_FLAG), and SIGUSR1 is delivered right
 * there. The call must fail with EINTR, not sleep out its 2 s timeout. Skipped (with the reason)
 * where the process may not trace its child. */
static int on_the_syscall(void)
{
    int p[2];
    if (pipe(p) != 0)
        return fail(36, "pipe");
    pid_t c = fork();
    if (c < 0)
        return fail(37, "fork");
    if (c == 0) {
        static char byte;
        struct aiocb cb;
        setup(&cb, p[0], 0, &byte, 1, 0);
        if (aio_read(&cb) != 0)
            _exit(38);
        const struct aiocb *list[1] = { &cb };
        struct timespec ts = { 2, 0 };
        if (ptrace(PTRACE_TRACEME, 0, NULL, NULL) != 0)
            _exit(77);
        raise(SIGSTOP);
        errno = 0;
        int r = aio_suspend(list, 1, &ts);
        _exit(r == -1 && errno == EINTR ? 0 : 35);
    }
    int st;
    if (waitpid(c, &st, 0) != c)
        return fail(39, "waitpid");
    if (WIFEXITED(st) && WEXITSTATUS(st) == 77) {
        fprintf(stderr, "s11_aio_listio: SKIP signal on the sleep's syscall: PTRACE_TRACEME refused (%s)\n", "ptrace not permitted here");
        return 0;
    }
    int delivered = 0;
    for (long i = 0; i < 10000000 && WIFSTOPPED(st); i++) {
        struct user_regs_struct r;
        if (ptrace(PTRACE_GETREGS, c, NULL, &r) != 0)
            return fail(40, "PTRACE_GETREGS");
        long insn = ptrace(PTRACE_PEEKTEXT, c, (void *)r.rip, NULL);
        int sig = 0;
        if ((insn & 0xffff) == 0x050f && r.rax == SYS_futex && r.rsi == 0x89) {
            sig = SIGUSR1;
            delivered = 1;
        }
        if (ptrace(delivered ? PTRACE_CONT : PTRACE_SINGLESTEP, c, NULL, (void *)(long)sig) != 0)
            return fail(41, "ptrace step");
        if (waitpid(c, &st, 0) != c)
            return fail(42, "waitpid");
        if (delivered && WIFSTOPPED(st)) {
            /* The SIGUSR1 stop the tracer sees when the kernel delivers it: pass it on. */
            ptrace(PTRACE_CONT, c, NULL, (void *)(long)WSTOPSIG(st));
            waitpid(c, &st, 0);
        }
        if (delivered)
            break;
    }
    close(p[0]);
    close(p[1]);
    if (!delivered) {
        kill(c, SIGKILL);
        waitpid(c, &st, 0);
        return fail(43, "the child never reached the sleep's system call");
    }
    if (!WIFEXITED(st) || WEXITSTATUS(st) != 0) {
        fprintf(stderr, "FAIL 44: a signal on the sleep's syscall instruction: child status %#x, want exit 0 (-1 EINTR)\n", st);
        return 44;
    }
    return 0;
}

int main(void)
{
    /* A memory file: aio_fsync on a disk file would wait for the file system's journal. */
    int fd = memfd_create("s11_aio_listio", 0);
    if (fd < 0)
        return fail(1, "memfd_create");

    if (LIO_READ == LIO_WRITE || LIO_READ == LIO_NOP || LIO_WRITE == LIO_NOP)
        return fail(2, "LIO_READ, LIO_WRITE and LIO_NOP are not distinct");
    if (AIO_CANCELED == AIO_NOTCANCELED || AIO_CANCELED == AIO_ALLDONE || AIO_NOTCANCELED == AIO_ALLDONE)
        return fail(3, "AIO_CANCELED, AIO_NOTCANCELED and AIO_ALLDONE are not distinct");
    if (LIO_WAIT == LIO_NOWAIT)
        return fail(4, "LIO_WAIT equals LIO_NOWAIT");

    /* Batch 1: two writes at different offsets and a no-op, waited for by lio_listio itself. */
    char a[] = "hello, ", b[] = "world";
    struct aiocb w1, w2, nop;
    setup(&w1, fd, LIO_WRITE, a, 7, 0);
    setup(&w2, fd, LIO_WRITE, b, 5, 7);
    setup(&nop, fd, LIO_NOP, NULL, 0, 0);
    struct aiocb *batch1[3] = { &w1, &nop, &w2 };
    if (lio_listio(LIO_WAIT, batch1, 3, NULL) != 0)
        return fail(5, "lio_listio LIO_WAIT write batch");
    if (aio_error(&w1) != 0 || aio_return(&w1) != 7)
        return fail(6, "first write's status");
    if (aio_error(&w2) != 0 || aio_return(&w2) != 5)
        return fail(7, "second write's status");

    /* The file holds what the writes put there (read synchronously). */
    char sync_buf[16] = { 0 };
    if (pread(fd, sync_buf, sizeof sync_buf, 0) != 12 || memcmp(sync_buf, "hello, world", 12) != 0)
        return fail(8, "the write batch did not write the data");

    /* Batch 2: read it back in two pieces. */
    char r1[8] = { 0 }, r2[8] = { 0 };
    struct aiocb rd1, rd2;
    setup(&rd1, fd, LIO_READ, r1, 5, 0);
    setup(&rd2, fd, LIO_READ, r2, 5, 7);
    struct aiocb *batch2[2] = { &rd1, &rd2 };
    if (lio_listio(LIO_WAIT, batch2, 2, NULL) != 0)
        return fail(9, "lio_listio LIO_WAIT read batch");

    /* Before their status is retrieved: aio_suspend on finished requests returns at once, and aio_cancel
     * of a finished one is AIO_ALLDONE. */
    const struct aiocb *done[2] = { &rd1, &rd2 };
    struct timespec zero = { 0, 0 };
    if (aio_suspend(done, 2, &zero) != 0)
        return fail(12, "aio_suspend on finished requests");
    if (aio_cancel(fd, &rd1) != AIO_ALLDONE)
        return fail(13, "aio_cancel of a finished request is not AIO_ALLDONE");

    if (aio_error(&rd1) != 0 || aio_return(&rd1) != 5 || memcmp(r1, "hello", 5) != 0)
        return fail(10, "first read");
    if (aio_error(&rd2) != 0 || aio_return(&rd2) != 5 || memcmp(r2, "world", 5) != 0)
        return fail(11, "second read");

    /* LIO_NOWAIT: the batch is queued and each request finishes on its own. */
    char c[] = "AIO";
    struct aiocb w3;
    setup(&w3, fd, LIO_WRITE, c, 3, 12);
    struct aiocb *batch3[1] = { &w3 };
    if (lio_listio(LIO_NOWAIT, batch3, 1, NULL) != 0)
        return fail(14, "lio_listio LIO_NOWAIT");
    if (!finish(&w3, 3))
        return fail(15, "LIO_NOWAIT write");

    /* Single requests: aio_write, aio_fsync (O_SYNC), aio_read, each polled to completion. */
    char d[] = "!";
    struct aiocb w4, fs, rd3;
    setup(&w4, fd, 0, d, 1, 15);
    if (aio_write(&w4) != 0 || !finish(&w4, 1))
        return fail(16, "aio_write");
    setup(&fs, fd, 0, NULL, 0, 0);
    if (aio_fsync(O_SYNC, &fs) != 0 || !finish(&fs, 0))
        return fail(17, "aio_fsync");
    char all[17] = { 0 };
    setup(&rd3, fd, 0, all, 16, 0);
    if (aio_read(&rd3) != 0 || !finish(&rd3, 16) || memcmp(all, "hello, worldAIO!", 16) != 0)
        return fail(18, "aio_read of the whole file");

    close(fd);
    int h = handler_before_sleep();
    if (h == 0)
        h = cancel_inside(0);
    if (h == 0)
        h = cancel_inside(1);
    if (h == 0)
        h = cancel_inside(2);
    if (h == 0)
        h = on_the_syscall();
    if (h != 0)
        return h;
    printf("s11_aio_listio: ok\n");
    return 0;
}
