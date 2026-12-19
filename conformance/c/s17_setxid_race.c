/* Spec §17.2 (s17_2_g_0, s17_2_c_4) and §22.1/§22.3 (s22_1_c_1, s22_3_c_0):
 * Regression tests for setxid broadcast concurrency:
 *   (a) pthread_cancel after setgroups must not replay a stale/dangling REQUEST or underflow PENDING;
 *   (b) concurrent pthread_create + setxid broadcast sees consistent credentials (no privilege retention);
 *   (c) concurrent joinable, detached, cancelled, and failed-start thread exits never hang broadcast;
 *   (d) a thread exiting while claimed by an active broadcast releases its PENDING slot;
 *   (e) irreversible privilege drop vs concurrent pthread_create leaves no child privileged.
 * Run as root in a user namespace with several IDs mapped. */
/* RUN-WRAP: unshare -U --map-auto --map-root-user */
#define _GNU_SOURCE
#include <errno.h>
#include <grp.h>
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <time.h>
#include <unistd.h>

static void watchdog(int sig)
{
    (void)sig;
    static const char msg[] = "setxid_race: timed out (hang)\n";
    (void)!write(2, msg, sizeof(msg) - 1);
    _exit(99);
}

/* ---- (a) pthread_cancel after setgroups: no stale/dangling REQUEST replay ---- */

struct cancel_ctx {
    int rfd;
    int ready;
    int ngroups;
    gid_t groups[4];
};

static void record_groups_cleanup(void *arg)
{
    struct cancel_ctx *c = (struct cancel_ctx *)arg;
    c->ngroups = (int)syscall(SYS_getgroups, 4, c->groups);
}

static void *cancel_target(void *arg)
{
    struct cancel_ctx *c = (struct cancel_ctx *)arg;
    char ch;
    pthread_cleanup_push(record_groups_cleanup, c);
    __atomic_store_n(&c->ready, 1, __ATOMIC_RELEASE);
    (void)!read(c->rfd, &ch, 1);
    pthread_cleanup_pop(0);
    return NULL;
}

static void *dummy_worker(void *arg)
{
    (void)arg;
    return NULL;
}

static int run_cancel_check(int pfd[2], int check_groups)
{
    struct cancel_ctx ctx;
    memset(&ctx, 0, sizeof(ctx));
    ctx.rfd = pfd[0];
    ctx.ngroups = -1;

    pthread_t t;
    if (pthread_create(&t, NULL, cancel_target, &ctx) != 0)
        return 11;
    while (__atomic_load_n(&ctx.ready, __ATOMIC_ACQUIRE) == 0) {
        struct timespec nap = {0, 10000};
        nanosleep(&nap, NULL);
    }
    if (pthread_cancel(t) != 0)
        return 12;
    void *res = NULL;
    if (pthread_join(t, &res) != 0 || res != PTHREAD_CANCELED)
        return 13;
    if (check_groups) {
        if (ctx.ngroups != 2 || ctx.groups[0] != 7 || ctx.groups[1] != 8) {
            fprintf(stderr, "setxid_race: stale setgroups replayed on pthread_cancel (n=%d g0=%u g1=%u)\n",
                    ctx.ngroups, (unsigned)ctx.groups[0], (unsigned)ctx.groups[1]);
            return 14;
        }
    }
    return 0;
}

static pthread_barrier_t alive_bar, done_bar;
static unsigned alive_gid;

static void *alive_worker(void *arg)
{
    (void)arg;
    pthread_barrier_wait(&alive_bar);
    pthread_barrier_wait(&done_bar);
    alive_gid = (unsigned)syscall(SYS_getgid);
    return NULL;
}

static int test_cancel_after_setgroups(void)
{
    int pfd[2];
    if (pipe(pfd) != 0)
        return 10;

    gid_t *buf = mmap(NULL, 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (buf == MAP_FAILED)
        return 10;
    buf[0] = 7;
    buf[1] = 8;
    if (setgroups(2, buf) != 0)
        return 15;
    /* Overwrite the caller buffer after setgroups returned: a replay would load {11, 12}. */
    buf[0] = 11;
    buf[1] = 12;

    /* Brand-new descriptor. */
    int rc = run_cancel_check(pfd, 1);
    if (rc != 0)
        return rc;

    /* Recycled descriptor: create + join one thread so its mapping enters the stack cache. */
    pthread_t dummy;
    if (pthread_create(&dummy, NULL, dummy_worker, NULL) != 0 || pthread_join(dummy, NULL) != 0)
        return 16;
    rc = run_cancel_check(pfd, 1);
    if (rc != 0)
        return rc;

    /* Unmap the buffer: a replay would now EFAULT, setting FAILED and underflowing PENDING. */
    munmap(buf, 4096);
    rc = run_cancel_check(pfd, 0);
    if (rc != 0)
        return rc;

    /* A subsequent setxid broadcast with a live worker must succeed without hanging or aborting. */
    pthread_barrier_init(&alive_bar, NULL, 2);
    pthread_barrier_init(&done_bar, NULL, 2);
    pthread_t w;
    if (pthread_create(&w, NULL, alive_worker, NULL) != 0)
        return 17;
    pthread_barrier_wait(&alive_bar);
    if (setresgid(6, 6, 6) != 0)
        return 18;
    pthread_barrier_wait(&done_bar);
    pthread_join(w, NULL);
    pthread_barrier_destroy(&alive_bar);
    pthread_barrier_destroy(&done_bar);
    close(pfd[0]);
    close(pfd[1]);
    if (alive_gid != 6) {
        fprintf(stderr, "setxid_race: post-cancel broadcast missed worker (gid=%u)\n", alive_gid);
        return 19;
    }
    return 0;
}

/* ---- (b) concurrent pthread_create + setxid broadcast ---- */

enum { CREATE_ROUNDS = 200, CREATE_BATCH = 8 };

struct create_child {
    int round;
    unsigned gid;
    unsigned egid;
};

static int create_phase;
static int create_release;
static int create_failed;
static struct create_child create_slots[CREATE_BATCH];

static void *create_child_fn(void *arg)
{
    struct create_child *s = (struct create_child *)arg;
    while (__atomic_load_n(&create_release, __ATOMIC_ACQUIRE) < s->round)
        sched_yield();
    s->gid = (unsigned)syscall(SYS_getgid);
    s->egid = (unsigned)syscall(SYS_getegid);
    return NULL;
}

static void *creator_thread(void *arg)
{
    (void)arg;
    for (int r = 1; r <= CREATE_ROUNDS; r++) {
        while (__atomic_load_n(&create_phase, __ATOMIC_ACQUIRE) != r * 3 - 2) {
            if (__atomic_load_n(&create_failed, __ATOMIC_ACQUIRE) != 0)
                return NULL;
            sched_yield();
        }
        pthread_t th[CREATE_BATCH];
        for (int i = 0; i < CREATE_BATCH; i++) {
            create_slots[i].round = r;
            create_slots[i].gid = 9999;
            create_slots[i].egid = 9999;
            if (pthread_create(&th[i], NULL, create_child_fn, &create_slots[i]) != 0) {
                __atomic_store_n(&create_failed, 21, __ATOMIC_RELEASE);
                __atomic_store_n(&create_phase, r * 3, __ATOMIC_RELEASE);
                return NULL;
            }
        }
        /* All clones for this round are created; main releases children once setresgid finishes. */
        __atomic_store_n(&create_phase, r * 3 - 1, __ATOMIC_RELEASE);
        unsigned want = (unsigned)(1 + (r % 14));
        for (int i = 0; i < CREATE_BATCH; i++) {
            pthread_join(th[i], NULL);
            if (create_slots[i].gid != want || create_slots[i].egid != want) {
                fprintf(stderr, "setxid_race: stale gid in newly created thread (round=%d slot=%d got=%u/%u want=%u)\n",
                        r, i, create_slots[i].gid, create_slots[i].egid, want);
                __atomic_store_n(&create_failed, 22, __ATOMIC_RELEASE);
                __atomic_store_n(&create_phase, r * 3, __ATOMIC_RELEASE);
                return NULL;
            }
        }
        /* All children joined and checked: safe for main to start the next round. */
        __atomic_store_n(&create_phase, r * 3, __ATOMIC_RELEASE);
    }
    return NULL;
}

static int test_concurrent_create_and_broadcast(void)
{
    create_phase = 0;
    create_release = 0;
    create_failed = 0;
    pthread_t ct;
    if (pthread_create(&ct, NULL, creator_thread, NULL) != 0)
        return 20;
    for (int r = 1; r <= CREATE_ROUNDS; r++) {
        if (__atomic_load_n(&create_failed, __ATOMIC_ACQUIRE) != 0)
            break;
        unsigned want = (unsigned)(1 + (r % 14));
        /* Start creator's batch and race setresgid against its clones. */
        __atomic_store_n(&create_phase, r * 3 - 2, __ATOMIC_RELEASE);
        for (volatile int spin = 0; spin < (r % 16) * 150; spin++)
            ;
        if (setresgid(want, want, want) != 0) {
            __atomic_store_n(&create_failed, 23, __ATOMIC_RELEASE);
            __atomic_store_n(&create_release, CREATE_ROUNDS + 1, __ATOMIC_RELEASE);
            break;
        }
        while (__atomic_load_n(&create_phase, __ATOMIC_ACQUIRE) < r * 3 - 1) {
            if (__atomic_load_n(&create_failed, __ATOMIC_ACQUIRE) != 0)
                break;
            sched_yield();
        }
        __atomic_store_n(&create_release, r, __ATOMIC_RELEASE);
        while (__atomic_load_n(&create_phase, __ATOMIC_ACQUIRE) < r * 3) {
            if (__atomic_load_n(&create_failed, __ATOMIC_ACQUIRE) != 0)
                break;
            sched_yield();
        }
    }
    __atomic_store_n(&create_release, CREATE_ROUNDS + 1, __ATOMIC_RELEASE);
    pthread_join(ct, NULL);
    return __atomic_load_n(&create_failed, __ATOMIC_ACQUIRE);
}

/* ---- (c) concurrent thread exit during setxid broadcast ---- */

static int exit_stop;
static int detached_alive;
static int exit_pfd[2];

static void *quick_joinable(void *arg)
{
    int spin = (int)(long)arg;
    for (volatile int i = 0; i < spin; i++)
        ;
    return NULL;
}

static void *quick_detached(void *arg)
{
    int spin = (int)(long)arg;
    for (volatile int i = 0; i < spin; i++)
        ;
    __atomic_fetch_sub(&detached_alive, 1, __ATOMIC_RELEASE);
    return NULL;
}

static void *quick_cancelled(void *arg)
{
    (void)arg;
    char ch;
    (void)!read(exit_pfd[0], &ch, 1);
    return NULL;
}

static void *exit_storm_thread(void *arg)
{
    (void)arg;
    pthread_attr_t det_attr;
    pthread_attr_init(&det_attr);
    pthread_attr_setdetachstate(&det_attr, PTHREAD_CREATE_DETACHED);

    pthread_attr_t bad_sched;
    pthread_attr_init(&bad_sched);
    pthread_attr_setinheritsched(&bad_sched, PTHREAD_EXPLICIT_SCHED);
    pthread_attr_setschedpolicy(&bad_sched, SCHED_FIFO);
    struct sched_param sp = { .sched_priority = 99 };
    pthread_attr_setschedparam(&bad_sched, &sp);

    long iter = 0;
    while (__atomic_load_n(&exit_stop, __ATOMIC_ACQUIRE) == 0) {
        pthread_t jt[4];
        int jn = 0;
        for (int i = 0; i < 4; i++) {
            if (pthread_create(&jt[jn], NULL, quick_joinable, (void *)((iter + i) % 32 * 25)) == 0)
                jn++;
        }
        for (int i = 0; i < 2; i++) {
            __atomic_fetch_add(&detached_alive, 1, __ATOMIC_ACQ_REL);
            pthread_t dt;
            if (pthread_create(&dt, &det_attr, quick_detached, (void *)((iter + i) % 16 * 20)) != 0)
                __atomic_fetch_sub(&detached_alive, 1, __ATOMIC_RELEASE);
        }
        pthread_t ct;
        if (pthread_create(&ct, NULL, quick_cancelled, NULL) == 0) {
            pthread_cancel(ct);
            pthread_join(ct, NULL);
        }
        /* Exercise entry() early-exit path (EPERM for SCHED_FIFO in unprivileged userns). */
        if ((iter & 7) == 0) {
            pthread_t bt;
            if (pthread_create(&bt, &bad_sched, dummy_worker, NULL) == 0)
                pthread_join(bt, NULL);
        }
        for (int i = 0; i < jn; i++)
            pthread_join(jt[i], NULL);
        iter++;
    }
    pthread_attr_destroy(&det_attr);
    pthread_attr_destroy(&bad_sched);
    return NULL;
}

static int test_concurrent_exit_during_broadcast(void)
{
    if (pipe(exit_pfd) != 0)
        return 30;
    exit_stop = 0;
    detached_alive = 0;
    pthread_t storm;
    if (pthread_create(&storm, NULL, exit_storm_thread, NULL) != 0)
        return 31;
    for (int i = 0; i < 200; i++) {
        unsigned g = (unsigned)(1 + (i % 14));
        if (setresgid(g, g, g) != 0) {
            __atomic_store_n(&exit_stop, 1, __ATOMIC_RELEASE);
            pthread_join(storm, NULL);
            close(exit_pfd[0]);
            close(exit_pfd[1]);
            return 32;
        }
    }
    __atomic_store_n(&exit_stop, 1, __ATOMIC_RELEASE);
    pthread_join(storm, NULL);
    while (__atomic_load_n(&detached_alive, __ATOMIC_ACQUIRE) > 0) {
        struct timespec nap = {0, 100000};
        nanosleep(&nap, NULL);
    }
    struct timespec settle = {0, 2000000};
    nanosleep(&settle, NULL);
    close(exit_pfd[0]);
    close(exit_pfd[1]);
    return 0;
}

/* ---- (d) deterministic exit while claimed by an active setxid broadcast (s17_2_g_0, s22_1_c_1) ---- */

static int exit_ack_ready;
static int exit_ack_saw_pending;

static void *exit_ack_worker(void *arg)
{
    (void)arg;
    /* Block the internal signal (32) via raw syscall so broadcast's tgkill queues it without
     * running serve(), deterministically reproducing finish()'s window between blocking signals
     * and marking DESC_EXITED under thread::LIST. */
    unsigned long bit32 = 1UL << 31;
    if (syscall(SYS_rt_sigprocmask, SIG_BLOCK, &bit32, NULL, 8) != 0) {
        __atomic_store_n(&exit_ack_ready, -1, __ATOMIC_RELEASE);
        return NULL;
    }
    __atomic_store_n(&exit_ack_ready, 1, __ATOMIC_RELEASE);
    for (;;) {
        unsigned long pend = 0;
        if (syscall(SYS_rt_sigpending, &pend, 8) != 0)
            break;
        if (pend & bit32) {
            __atomic_store_n(&exit_ack_saw_pending, 1, __ATOMIC_RELEASE);
            break;
        }
        struct timespec nap = {0, 100000};
        nanosleep(&nap, NULL);
    }
    /* Return straight into thread::finish() with signal 32 still blocked and pending. */
    return NULL;
}

static int test_exit_with_pending_internal_signal(void)
{
    exit_ack_ready = 0;
    exit_ack_saw_pending = 0;
    pthread_t w;
    if (pthread_create(&w, NULL, exit_ack_worker, NULL) != 0)
        return 50;
    int rdy;
    while ((rdy = __atomic_load_n(&exit_ack_ready, __ATOMIC_ACQUIRE)) == 0)
        sched_yield();
    if (rdy < 0) {
        pthread_join(w, NULL);
        return 51;
    }
    if (setresgid(9, 9, 9) != 0)
        return 52;
    if (pthread_join(w, NULL) != 0)
        return 53;
    if (__atomic_load_n(&exit_ack_saw_pending, __ATOMIC_ACQUIRE) != 1)
        return 54;
    return 0;
}

/* ---- (e) irreversible privilege drop vs concurrent pthread_create ---- */

enum { DROP_BATCH = 16 };

struct drop_slot {
    unsigned ru, eu, su;
};

static int drop_start;
static int drop_done;
static int drop_release;
static struct drop_slot drop_slots[DROP_BATCH];

static void *drop_child(void *arg)
{
    struct drop_slot *s = (struct drop_slot *)arg;
    while (__atomic_load_n(&drop_release, __ATOMIC_ACQUIRE) == 0)
        sched_yield();
    syscall(SYS_getresuid, &s->ru, &s->eu, &s->su);
    return NULL;
}

static void *drop_creator(void *arg)
{
    (void)arg;
    pthread_t th[DROP_BATCH];
    __atomic_store_n(&drop_start, 1, __ATOMIC_RELEASE);
    int n = 0;
    for (int i = 0; i < DROP_BATCH; i++) {
        drop_slots[i].ru = 9999;
        drop_slots[i].eu = 9999;
        drop_slots[i].su = 9999;
        if (pthread_create(&th[n], NULL, drop_child, &drop_slots[i]) == 0)
            n++;
    }
    __atomic_store_n(&drop_done, n, __ATOMIC_RELEASE);
    for (int i = 0; i < n; i++)
        pthread_join(th[i], NULL);
    return NULL;
}

static int test_irreversible_drop_vs_create(void)
{
    drop_start = 0;
    drop_done = -1;
    drop_release = 0;
    pthread_t ct;
    if (pthread_create(&ct, NULL, drop_creator, NULL) != 0)
        return 40;
    while (__atomic_load_n(&drop_start, __ATOMIC_ACQUIRE) == 0)
        sched_yield();
    if (setresuid(4, 4, 4) != 0)
        return 41;
    while (__atomic_load_n(&drop_done, __ATOMIC_ACQUIRE) < 0)
        sched_yield();
    __atomic_store_n(&drop_release, 1, __ATOMIC_RELEASE);
    pthread_join(ct, NULL);
    int n = __atomic_load_n(&drop_done, __ATOMIC_ACQUIRE);
    if (n != DROP_BATCH)
        return 42;
    for (int i = 0; i < DROP_BATCH; i++) {
        if (drop_slots[i].ru != 4 || drop_slots[i].eu != 4 || drop_slots[i].su != 4) {
            fprintf(stderr, "setxid_race: child %d retained privilege (%u/%u/%u)\n",
                    i, drop_slots[i].ru, drop_slots[i].eu, drop_slots[i].su);
            return 43;
        }
    }
    return 0;
}

int main(void)
{
    if (getuid() != 0)
        return 1;
    struct sigaction sa;
    memset(&sa, 0, sizeof(sa));
    sa.sa_handler = watchdog;
    sigaction(SIGALRM, &sa, NULL);
    alarm(15);

    int rc = test_cancel_after_setgroups();
    if (rc != 0)
        return rc;
    rc = test_concurrent_create_and_broadcast();
    if (rc != 0)
        return rc;
    rc = test_concurrent_exit_during_broadcast();
    if (rc != 0)
        return rc;
    rc = test_exit_with_pending_internal_signal();
    if (rc != 0)
        return rc;
    rc = test_irreversible_drop_vs_create();
    if (rc != 0)
        return rc;
    return 0;
}
