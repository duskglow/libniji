/* The heap's large-block lock after a thread exists (MUTEX-2, D-22.38): with a second thread
 * the lock must exclude and its release must wake a waiter, so the large path takes the atomic
 * forms. Thread T grows a large block with realloc, which moves it with mremap under the large
 * lock; a seccomp filter on T alone turns that mremap into a user notification, so T stays
 * inside it, lock held, until the supervisor thread S answers. Meanwhile the main thread asks
 * for a new large block, which needs the same lock: S waits until /proc shows main blocked in
 * futex, then lets T's mremap run. T's release must wake main.
 *
 * stderr "ok" and exit 0: main waited for the lock and was woken. "skip <why>" and exit 0: the
 * kernel refused the filter or /proc does not show a thread's system call. Failures:
 * 20 main got its block while T held the lock (the lock did not exclude),
 * 21 main was never woken after T released the lock (a release with no wake),
 * 22 T's realloc returned without the mremap stop (the test no longer reaches the lock),
 * 23 T's realloc failed, 2 setup failed. Every wait has a step budget as a hang guard. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <linux/filter.h>
#include <linux/seccomp.h>
#include <poll.h>
#include <pthread.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/prctl.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

/* Hang guard: 1 ms steps (at least 20 s; a correct run needs a few). */
#define BUDGET 20000

static void *block;
static int main_tid;
static int listener = -1;
static int fd_state;   /* 0 not yet, 1 listener ready, -1 refused (errno in fd_errno) */
static int fd_errno;
static int held;       /* S received T's mremap: T holds the large lock */
static int main_done;  /* main's allocation returned */
static int t_done;     /* T's realloc returned */
static int t_grew;
static int verdict;    /* S's finding: 0, 20, 21, 22 or a skip (1) */
static char skip_why[128];

static int get(int *p) { return __atomic_load_n(p, __ATOMIC_ACQUIRE); }
static void put(int *p, int v) { __atomic_store_n(p, v, __ATOMIC_RELEASE); }

static void step(void) {
    struct timespec ts = {0, 1000000};
    nanosleep(&ts, 0);
}

static void say(const char *s) {
    ssize_t r = write(2, s, strlen(s));
    (void)r;
}

static void *grow(void *arg) {
    (void)arg;
    struct sock_filter f[] = {
        BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, nr)),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, SYS_mremap, 0, 1),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_USER_NOTIF),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW),
    };
    struct sock_fprog prog = {sizeof f / sizeof f[0], f};
    long fd = -1;
    if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) == 0)
        fd = syscall(SYS_seccomp, SECCOMP_SET_MODE_FILTER, SECCOMP_FILTER_FLAG_NEW_LISTENER, &prog);
    if (fd < 0) {
        fd_errno = errno;
        put(&fd_state, -1);
        return 0;
    }
    listener = (int)fd;
    put(&fd_state, 1);
    void *q = realloc(block, 2u << 20);
    if (q) block = q;
    t_grew = q != 0;
    put(&t_done, 1);
    return 0;
}

/* Whether thread `tid` is blocked in futex (proc(5): the syscall file names the call only while
 * the thread is blocked in it); -1: the file cannot be read. */
static int in_futex(int tid) {
    char path[64], buf[64];
    snprintf(path, sizeof path, "/proc/self/task/%d/syscall", tid);
    int fd = open(path, O_RDONLY);
    if (fd < 0) return -1;
    ssize_t n = read(fd, buf, sizeof buf - 1);
    close(fd);
    if (n <= 0) return -1;
    buf[n] = 0;
    char nr[16];
    snprintf(nr, sizeof nr, "%d ", (int)SYS_futex);
    return strncmp(buf, nr, strlen(nr)) == 0;
}

static void *supervise(void *arg) {
    (void)arg;
    int i = 0;
    while (get(&fd_state) == 0 && i++ < BUDGET) step();
    if (get(&fd_state) != 1) {
        snprintf(skip_why, sizeof skip_why, "seccomp user notification refused (errno %d)", fd_errno);
        put(&verdict, 1);
        put(&held, 1);
        return 0;
    }
    struct seccomp_notif req;
    memset(&req, 0, sizeof req);
    struct pollfd p = {listener, POLLIN, 0};
    for (i = 0; poll(&p, 1, 1) <= 0; i++) {
        if (get(&t_done) || i >= BUDGET) {
            put(&verdict, 22);
            put(&held, 1);
            return 0;
        }
    }
    if (ioctl(listener, SECCOMP_IOCTL_NOTIF_RECV, &req) != 0) {
        put(&verdict, 22);
        put(&held, 1);
        return 0;
    }
    put(&held, 1);
    int waited = 0;
    for (i = 0; i < BUDGET && !waited; i++) {
        if (get(&main_done)) {
            put(&verdict, 20);
            break;
        }
        int r = in_futex(main_tid);
        if (r < 0) {
            snprintf(skip_why, sizeof skip_why, "/proc does not show a thread's system call");
            put(&verdict, 1);
            break;
        }
        waited = r;
        if (!waited) step();
    }
    struct seccomp_notif_resp resp;
    memset(&resp, 0, sizeof resp);
    resp.id = req.id;
    resp.flags = SECCOMP_USER_NOTIF_FLAG_CONTINUE;
    if (ioctl(listener, SECCOMP_IOCTL_NOTIF_SEND, &resp) != 0) _exit(2);
    if (!waited) return 0;
    for (i = 0; i < BUDGET && !get(&main_done); i++) step();
    if (!get(&main_done)) {
        say("main was never woken after the large lock's release\n");
        _exit(21);
    }
    return 0;
}

int main(void) {
    main_tid = (int)syscall(SYS_gettid);
    block = malloc(192u << 10);
    if (!block) return 2;
    pthread_t s, t;
    if (pthread_create(&s, 0, supervise, 0) != 0) return 2;
    if (pthread_create(&t, 0, grow, 0) != 0) return 2;
    for (int i = 0; !get(&held) && i < BUDGET; i++) step();
    if (!get(&held)) return 2;
    void *q = 0;
    if (get(&verdict) == 0) {
        q = malloc(256u << 10);
        put(&main_done, 1);
    }
    pthread_join(t, 0);
    pthread_join(s, 0);
    int v = get(&verdict);
    free(q);
    if (v == 1) {
        say("skip ");
        say(skip_why);
        say("\n");
        return 0;
    }
    if (v == 20) say("main got a large block while another thread held the large lock\n");
    if (v == 22) say("realloc returned without the mremap stop\n");
    if (v) return v;
    if (!t_grew || !q) return 23;
    free(block);
    say("ok\n");
    return 0;
}
