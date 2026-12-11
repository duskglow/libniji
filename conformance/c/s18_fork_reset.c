/* Spec §18.2: the child of fork has only the calling thread, so none of the library's helper
 * threads or queued requests is inherited, and the library state they own starts afresh in the
 * child (D-18.6, D-18.8). In a process that used a SIGEV_THREAD timer, aio, getaddrinfo_a and mq_notify,
 * and whose other thread holds a stream's lock at fork, the child: gets a timer notification,
 * completes an aio request and a getaddrinfo_a request, gets a queue notification, and locks the stream. A child forked
 * before any of them was used can use them for the first time (and so can its own child).
 * A child forked while another thread is inside system() starts with SIGINT and SIGQUIT ignored
 * and can run system(), which ignores SIGINT while its shell runs and then restores the child's
 * action; one forked while another thread holds syslog's lock can closelog(). A child forked while
 * a SIGEV_THREAD notification occupies a caller-supplied stack gets a notification on that stack;
 * one of a process whose thread has ended reuses that thread's memory for its first thread
 * (no spec clause: D-18.6).
 * A hang in a child is reported by its alarm (exit by SIGALRM), not by the runner's limit. */
#define _GNU_SOURCE
#include <aio.h>
#include <errno.h>
#include <fcntl.h>
#include <mqueue.h>
#include <netdb.h>
#include <pthread.h>
#include <semaphore.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <sys/syscall.h>
#include <syslog.h>
#include <time.h>
#include <unistd.h>

static sem_t fired, held, release;
static FILE *stream;
static int aio_fd = -1;
static timer_t parent_timer;

static void on_timer(union sigval v)
{
    (void)v;
    sem_post(&fired);
}

static int wait_sem(sem_t *s)
{
    while (sem_wait(s) != 0)
        if (errno != EINTR)
            return -1;
    return 0;
}

/* One SIGEV_THREAD notification. keep: leave the timer in place (armed, a long period), so a
 * later fork happens with the timer and its notification machinery alive. */
static int use_timer(int keep)
{
    timer_t t;
    struct sigevent ev;
    memset(&ev, 0, sizeof ev);
    ev.sigev_notify = SIGEV_THREAD;
    ev.sigev_notify_function = on_timer;
    if (timer_create(CLOCK_MONOTONIC, &ev, &t) != 0)
        return 1;
    struct itimerspec its;
    memset(&its, 0, sizeof its);
    its.it_value.tv_nsec = 1000000;
    if (keep)
        its.it_interval.tv_sec = 3600;
    if (timer_settime(t, 0, &its, NULL) != 0)
        return 2;
    if (wait_sem(&fired) != 0)
        return 3;
    if (keep) {
        parent_timer = t;
        return 0;
    }
    return timer_delete(t) != 0 ? 4 : 0;
}

static int use_aio(void)
{
    static char buf[16] = "0123456789abcdef";
    struct aiocb cb;
    memset(&cb, 0, sizeof cb);
    cb.aio_fildes = aio_fd;
    cb.aio_buf = buf;
    cb.aio_nbytes = sizeof buf;
    cb.aio_sigevent.sigev_notify = SIGEV_NONE;
    if (aio_write(&cb) != 0)
        return 11;
    const struct aiocb *l[1] = {&cb};
    while (aio_error(&cb) == EINPROGRESS)
        if (aio_suspend(l, 1, NULL) != 0 && errno != EINTR)
            return 12;
    if (aio_error(&cb) != 0 || aio_return(&cb) != (ssize_t)sizeof buf)
        return 13;
    return 0;
}

static int use_gai(void)
{
    struct addrinfo hints;
    memset(&hints, 0, sizeof hints);
    hints.ai_family = AF_INET;
    hints.ai_flags = AI_NUMERICHOST;
    struct gaicb g;
    memset(&g, 0, sizeof g);
    g.ar_name = "127.0.0.1";
    g.ar_request = &hints;
    struct gaicb *l[1] = {&g};
    if (getaddrinfo_a(GAI_WAIT, l, 1, NULL) != 0)
        return 21;
    if (gai_error(&g) != 0 || g.ar_result == NULL)
        return 22;
    freeaddrinfo(g.ar_result);
    return 0;
}

/* One SIGEV_THREAD message-queue notification (its service thread and socket are the state a child
 * starts afresh). A system without message queues skips it, saying why. */
static int use_mq(void)
{
    char name[48];
    static int n;
    snprintf(name, sizeof name, "/s18_fork_reset.%ld.%d", (long)getpid(), n++);
    struct mq_attr at;
    memset(&at, 0, sizeof at);
    at.mq_maxmsg = 1;
    at.mq_msgsize = 8;
    mqd_t q = mq_open(name, O_CREAT | O_EXCL | O_RDWR, 0600, &at);
    if (q == (mqd_t)-1) {
        if (errno == ENOSYS || errno == EACCES || errno == ENOENT || errno == EPERM) {
            fprintf(stderr, "s18_fork_reset: message queues unavailable (errno %d): mq step skipped\n", errno);
            return 0;
        }
        return 61;
    }
    mq_unlink(name);
    struct sigevent ev;
    memset(&ev, 0, sizeof ev);
    ev.sigev_notify = SIGEV_THREAD;
    ev.sigev_notify_function = on_timer;
    int r = 0;
    if (mq_notify(q, &ev) != 0)
        r = 62;
    else if (mq_send(q, "x", 1, 0) != 0)
        r = 63;
    else if (wait_sem(&fired) != 0)
        r = 64;
    mq_close(q);
    return r;
}

static int use_all(void)
{
    int r = use_timer(0);
    if (r == 0)
        r = use_aio();
    if (r == 0)
        r = use_gai();
    if (r == 0)
        r = use_mq();
    return r;
}

static int reap(pid_t pid)
{
    int st = 0;
    if (syscall(SYS_wait4, pid, &st, 0, NULL) != pid)
        return -1;
    if ((st & 0x7f) == 0)
        return (st >> 8) & 0xff;
    return 100 + (st & 0x7f);
}

static int shell_pipe[2] = {-1, -1};

/* Inside system() until a line arrives on the pipe: system ignores SIGINT meanwhile. */
static void *in_system(void *arg)
{
    (void)arg;
    char cmd[64];
    snprintf(cmd, sizeof cmd, "read x <&%d", shell_pipe[0]);
    return (void *)(long)system(cmd);
}

static volatile sig_atomic_t interrupted;

static void on_int(int sig)
{
    (void)sig;
    interrupted = 1;
}

/* A child forked while another thread is inside system(): SIGINT and SIGQUIT are ignored there,
 * as fork copied them (POSIX fork). The parent's call is not counted there, so the child's own
 * system() ignores SIGINT while its shell runs (the shell's kill -INT $PPID is not delivered) and
 * then restores the child's handler, and leaves SIGQUIT's action as it found it. */
static int spawn_phase(void)
{
    struct sigaction sa, quit;
    if (pipe(shell_pipe) != 0)
        return 71;
    pthread_t th;
    if (pthread_create(&th, NULL, in_system, NULL) != 0)
        return 72;
    do
        if (sigaction(SIGINT, NULL, &sa) != 0 || sigaction(SIGQUIT, NULL, &quit) != 0)
            return 73;
    while (sa.sa_handler != SIG_IGN || quit.sa_handler != SIG_IGN);
    pid_t pid = fork();
    if (pid == 0) {
        alarm(30);
        struct sigaction quit_after;
        if (sigaction(SIGINT, NULL, &sa) != 0 || sigaction(SIGQUIT, NULL, &quit) != 0)
            _exit(74);
        if (sa.sa_handler != SIG_IGN || quit.sa_handler != SIG_IGN)
            _exit(70);
        memset(&sa, 0, sizeof sa);
        sa.sa_handler = on_int;
        sigemptyset(&sa.sa_mask);
        if (sigaction(SIGINT, &sa, NULL) != 0)
            _exit(74);
        int st = system("kill -INT $PPID; exit 3");
        if (st == -1 || (st & 0x7f) != 0 || ((st >> 8) & 0xff) != 3)
            _exit(75);
        if (interrupted)
            _exit(79);
        if (sigaction(SIGINT, NULL, &sa) != 0 || sa.sa_handler != on_int)
            _exit(77);
        if (sigaction(SIGQUIT, NULL, &quit_after) != 0 || quit_after.sa_handler != quit.sa_handler)
            _exit(78);
        _exit(0);
    }
    int r = reap(pid);
    void *st;
    if (write(shell_pipe[1], "go\n", 3) != 3 || pthread_join(th, &st) != 0 || (long)st != 0)
        return 76;
    return r;
}

static pid_t logger_tid;

/* Holds syslog's lock while its LOG_PERROR copy blocks on a full standard error pipe. */
static void *in_syslog(void *arg)
{
    (void)arg;
    logger_tid = (pid_t)syscall(SYS_gettid);
    openlog("s18_fork_reset", LOG_PERROR, LOG_USER);
    syslog(LOG_DEBUG, "fork reset test record");
    return NULL;
}

/* Whether thread tid is in a write or writev on standard error. */
static int writing_stderr(pid_t tid)
{
    char path[64], text[64];
    snprintf(path, sizeof path, "/proc/self/task/%ld/syscall", (long)tid);
    int fd = open(path, O_RDONLY);
    if (fd < 0)
        return 0;
    ssize_t n = read(fd, text, sizeof text - 1);
    close(fd);
    if (n <= 0)
        return 0;
    text[n] = 0;
    long nr = -1;
    unsigned long a0 = 0;
    if (sscanf(text, "%ld %lx", &nr, &a0) != 2)
        return 0;
    return (nr == SYS_write || nr == SYS_writev) && a0 == 2;
}

/* A child forked while another thread holds syslog's lock can close the log. */
static int syslog_phase(void)
{
    int p[2], saved = dup(2);
    if (saved < 0 || pipe(p) != 0 || dup2(p[1], 2) != 2)
        return 81;
    int fl = fcntl(p[1], F_GETFL);
    fcntl(2, F_SETFL, fl | O_NONBLOCK);
    char fill[4096];
    memset(fill, '.', sizeof fill);
    while (write(2, fill, sizeof fill) > 0)
        ;
    fcntl(2, F_SETFL, fl);
    pthread_t th;
    if (pthread_create(&th, NULL, in_syslog, NULL) != 0)
        return 82;
    while (__atomic_load_n(&logger_tid, __ATOMIC_ACQUIRE) == 0 || !writing_stderr(logger_tid))
        ;
    pid_t pid = fork();
    if (pid == 0) {
        alarm(30);
        dup2(saved, 2);
        closelog();
        _exit(0);
    }
    int r = reap(pid);
    dup2(saved, 2);
    close(p[1]);
    while (read(p[0], fill, sizeof fill) > 0)
        ;
    if (pthread_join(th, NULL) != 0)
        return 83;
    close(p[0]);
    closelog();
    return r;
}

static sem_t on_stack, leave_stack;
static _Alignas(4096) char user_stack[256 << 10];

/* The parent's notification: stays on the caller-supplied stack until released. */
static void stay_on_stack(union sigval v)
{
    (void)v;
    sem_post(&on_stack);
    wait_sem(&leave_stack);
}

/* A one-shot SIGEV_THREAD timer whose notification runs fn with attributes attr. */
static int arm_on_stack(pthread_attr_t *attr, void (*fn)(union sigval), timer_t *t)
{
    struct sigevent ev;
    memset(&ev, 0, sizeof ev);
    ev.sigev_notify = SIGEV_THREAD;
    ev.sigev_notify_function = fn;
    ev.sigev_notify_attributes = attr;
    if (timer_create(CLOCK_MONOTONIC, &ev, t) != 0)
        return 1;
    struct itimerspec its;
    memset(&its, 0, sizeof its);
    its.it_value.tv_nsec = 1000000;
    return timer_settime(*t, 0, &its, NULL) != 0 ? 2 : 0;
}

/* A child forked while the parent's notification occupies a caller-supplied stack: that thread
 * does not exist in the child, so the child's own notification on the same stack runs. */
static int stacks_phase(void)
{
    pthread_attr_t attr;
    timer_t t;
    if (sem_init(&on_stack, 0, 0) != 0 || sem_init(&leave_stack, 0, 0) != 0 || pthread_attr_init(&attr) != 0
        || pthread_attr_setstack(&attr, user_stack, sizeof user_stack) != 0)
        return 91;
    if (arm_on_stack(&attr, stay_on_stack, &t) != 0 || wait_sem(&on_stack) != 0)
        return 92;
    pid_t pid = fork();
    if (pid == 0) {
        alarm(30);
        timer_t c;
        if (arm_on_stack(&attr, on_timer, &c) != 0)
            _exit(93);
        _exit(wait_sem(&fired) != 0 ? 94 : 0);
    }
    int r = reap(pid);
    sem_post(&leave_stack);
    if (timer_delete(t) != 0)
        return 95;
    return r;
}

static void *nothing(void *arg)
{
    return arg;
}

static long vm_size_kib(void)
{
    FILE *f = fopen("/proc/self/status", "r");
    char line[128];
    long v = -1;
    while (f != NULL && fgets(line, sizeof line, f) != NULL)
        if (strncmp(line, "VmSize:", 7) == 0)
            v = strtol(line + 7, NULL, 10);
    if (f != NULL)
        fclose(f);
    return v;
}

/* A child of a process whose thread has ended reuses that thread's memory, which fork copied, for
 * its own first thread: its address space does not grow by a whole stack. */
static int threads_phase(void)
{
    pthread_t th;
    pthread_attr_t attr;
    size_t stack;
    if (pthread_create(&th, NULL, nothing, NULL) != 0 || pthread_join(th, NULL) != 0)
        return 101;
    if (pthread_getattr_default_np(&attr) != 0 || pthread_attr_getstacksize(&attr, &stack) != 0)
        return 102;
    pid_t pid = fork();
    if (pid == 0) {
        alarm(30);
        long before = vm_size_kib();
        if (before < 0 || pthread_create(&th, NULL, nothing, NULL) != 0 || pthread_join(th, NULL) != 0)
            _exit(103);
        long after = vm_size_kib();
        _exit(after < 0 ? 104 : (after - before) * 1024 >= (long)stack ? 105 : 0);
    }
    return reap(pid);
}

static void *holder(void *arg)
{
    (void)arg;
    flockfile(stream);
    sem_post(&held);
    wait_sem(&release);
    funlockfile(stream);
    return NULL;
}

int main(void)
{
    if (sem_init(&fired, 0, 0) != 0 || sem_init(&held, 0, 0) != 0 || sem_init(&release, 0, 0) != 0)
        return 1;
    stream = tmpfile();
    if (stream == NULL)
        return 2;
    aio_fd = fileno(stream);

    /* A child forked before any use: the first use there initialises, and a grandchild
     * forked after that use resets what the child started. */
    pid_t pid = fork();
    if (pid == 0) {
        alarm(30);
        int r = use_all();
        if (r != 0)
            _exit(r);
        pid_t g = fork();
        if (g == 0) {
            alarm(30);
            _exit(use_all());
        }
        r = reap(g);
        _exit(r == 0 ? 0 : 50);
    }
    int r = reap(pid);
    if (r != 0)
        fprintf(stderr, "s18_fork_reset: first child status %d\n", r);
    if (r != 0)
        return r == 50 ? 3 : 4;

    /* The parent uses every subsystem (the timer stays armed), another thread holds the
     * stream's lock across the fork. */
    if (use_timer(1) != 0 || use_aio() != 0 || use_gai() != 0 || use_mq() != 0)
        return 5;
    pthread_t th;
    if (pthread_create(&th, NULL, holder, NULL) != 0)
        return 6;
    if (wait_sem(&held) != 0)
        return 7;
    pid = fork();
    if (pid == 0) {
        alarm(30);
        if (ftrylockfile(stream) != 0)
            _exit(30);
        funlockfile(stream);
        _exit(use_all());
    }
    r = reap(pid);
    sem_post(&release);
    pthread_join(th, NULL);
    if (r != 0)
        fprintf(stderr, "s18_fork_reset: second child status %d\n", r);
    if (r != 0)
        return r >= 100 ? 8 : 9;
    if (timer_delete(parent_timer) != 0)
        return 10;

    r = spawn_phase();
    if (r != 0)
        fprintf(stderr, "s18_fork_reset: system phase status %d\n", r);
    if (r != 0)
        return 11;
    r = syslog_phase();
    if (r != 0)
        fprintf(stderr, "s18_fork_reset: syslog phase status %d\n", r);
    if (r != 0)
        return 12;
    r = stacks_phase();
    if (r != 0)
        fprintf(stderr, "s18_fork_reset: stacks phase status %d\n", r);
    if (r != 0)
        return 13;
    r = threads_phase();
    if (r != 0)
        fprintf(stderr, "s18_fork_reset: threads phase status %d\n", r);
    if (r != 0)
        return 14;
    return 0;
}
