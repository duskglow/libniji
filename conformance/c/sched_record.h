/* Spec §22.2 (pthread_getattr_np: the actual attributes of a running thread) and D-22.35: the
 * scheduling policy and priority pthread_getattr_np reports come from the record the C library
 * keeps per thread, with no system call, so a program whose seccomp filter forbids
 * sched_getscheduler and sched_getparam still reads a thread's attributes. The record is the
 * creation attribute's, the creator's (inherited), or the last pthread_setschedparam /
 * pthread_setschedprio; pthread_getschedparam fills a part not known yet from the kernel, once.
 * A change made behind the library (a raw system call, sched_setscheduler) is not seen.
 * Unprivileged policies only (SCHED_OTHER, SCHED_BATCH; priority 0). Run on the reference too. */
#define _GNU_SOURCE
#include <linux/audit.h>
#include <linux/filter.h>
#include <linux/seccomp.h>
#include <pthread.h>
#include <sched.h>
#include <stddef.h>
#include <stdio.h>
#include <sys/prctl.h>
#include <sys/syscall.h>
#include <unistd.h>

#ifndef SCHED_RESET_ON_FORK
#define SCHED_RESET_ON_FORK 0x40000000
#endif

static int sr_skipped;

/* Kill the process at sched_getscheduler or sched_getparam. */
static int sr_filter(void)
{
    struct sock_filter f[] = {
        BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, arch)),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, AUDIT_ARCH_X86_64, 1, 0),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_KILL_PROCESS),
        BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, nr)),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, __NR_sched_getscheduler, 2, 0),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, __NR_sched_getparam, 1, 0),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_KILL_PROCESS),
    };
    struct sock_fprog prog = {.len = sizeof f / sizeof f[0], .filter = f};
    if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0 || prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &prog) != 0)
        return -1;
    return 0;
}

/* pthread_getattr_np's policy, priority and inheritance of t, against the wanted ones. */
static int sr_want(const char *what, pthread_t t, int pol, int inh)
{
    pthread_attr_t a;
    int p = -1, i = -1;
    struct sched_param sp = {.sched_priority = -1};
    if (pthread_getattr_np(t, &a) != 0) {
        fprintf(stderr, "sched_record: %s: pthread_getattr_np failed\n", what);
        return 1;
    }
    pthread_attr_getschedpolicy(&a, &p);
    pthread_attr_getschedparam(&a, &sp);
    pthread_attr_getinheritsched(&a, &i);
    pthread_attr_destroy(&a);
    if (p != pol || sp.sched_priority != 0 || i != inh) {
        fprintf(stderr, "sched_record: %s: policy %d priority %d inherit %d, want %d 0 %d\n", what, p, sp.sched_priority, i, pol, inh);
        return 1;
    }
    return 0;
}

static int sr_raw(int pol)
{
    struct sched_param z = {.sched_priority = 0};
    return (int)syscall(SYS_sched_setscheduler, 0, pol, &z);
}

static void *sr_inherit(void *arg)
{
    (void)arg;
    /* The creator's record (BATCH, known), whatever the kernel says now. */
    int bad = sr_want("inherited", pthread_self(), SCHED_BATCH, PTHREAD_INHERIT_SCHED);
    return (void *)(long)bad;
}

static void *sr_explicit(void *arg)
{
    (void)arg;
    return (void *)(long)sr_want("explicit OTHER", pthread_self(), SCHED_OTHER, PTHREAD_EXPLICIT_SCHED);
}

static volatile int sr_go;
static void *sr_other(void *arg)
{
    (void)arg;
    while (!sr_go)
        usleep(1000);
    return (void *)(long)sr_want("other, from itself", pthread_self(), SCHED_BATCH, PTHREAD_INHERIT_SCHED);
}

static int sr_join(pthread_t t)
{
    void *r = (void *)1;
    pthread_join(t, &r);
    return r != 0;
}

static int sched_record_check(void)
{
    struct sched_param z = {.sched_priority = 0};
    int bad = 0, pol = -1;
    struct sched_param got;
    pthread_t me = pthread_self(), t;

    /* Changed behind the library before anything asked: the record says SCHED_OTHER (it was never
     * set or learned); pthread_getschedparam learns BATCH from the kernel and keeps it. */
    if (sr_raw(SCHED_BATCH) != 0) {
        fprintf(stderr, "sched_record: SKIP: SCHED_BATCH refused\n");
        return 0;
    }
    bad |= sr_want("initial, before any lookup", me, SCHED_OTHER, PTHREAD_INHERIT_SCHED);
    if (pthread_getschedparam(me, &pol, &got) != 0 || pol != SCHED_BATCH) {
        fprintf(stderr, "sched_record: pthread_getschedparam: policy %d, want %d\n", pol, SCHED_BATCH);
        bad = 1;
    }
    bad |= sr_want("initial, learned", me, SCHED_BATCH, PTHREAD_INHERIT_SCHED);

    /* From here the lookups the filter forbids end the process. */
    if (sr_filter() != 0) {
        sr_skipped = 1;
        fprintf(stderr, "sched_record: SKIP (filter part): this kernel refuses a seccomp filter\n");
        return bad;
    }
    sr_raw(SCHED_OTHER);
    bad |= sr_want("after a raw change", me, SCHED_BATCH, PTHREAD_INHERIT_SCHED);
    pthread_create(&t, NULL, sr_inherit, NULL);
    bad |= sr_join(t);

    pthread_attr_t a;
    pthread_attr_init(&a);
    pthread_attr_setinheritsched(&a, PTHREAD_EXPLICIT_SCHED);
    pthread_attr_setschedpolicy(&a, SCHED_OTHER);
    pthread_attr_setschedparam(&a, &z);
    if (pthread_create(&t, &a, sr_explicit, NULL) != 0) {
        fprintf(stderr, "sched_record: explicit create failed\n");
        bad = 1;
    } else
        bad |= sr_join(t);
    pthread_attr_destroy(&a);

    if (pthread_setschedparam(me, SCHED_OTHER, &z) != 0)
        bad = 1;
    bad |= sr_want("pthread_setschedparam OTHER", me, SCHED_OTHER, PTHREAD_INHERIT_SCHED);
    if (sched_setscheduler(0, SCHED_BATCH, &z) != 0)
        bad = 1;
    bad |= sr_want("sched_setscheduler BATCH (not seen)", me, SCHED_OTHER, PTHREAD_INHERIT_SCHED);
    if (pthread_setschedparam(me, SCHED_BATCH, &z) != 0)
        bad = 1;
    bad |= sr_want("pthread_setschedparam BATCH", me, SCHED_BATCH, PTHREAD_INHERIT_SCHED);
    if (pthread_setschedprio(me, 5) == 0)
        bad = 1;
    if (pthread_setschedprio(me, 0) != 0)
        bad = 1;
    bad |= sr_want("pthread_setschedprio", me, SCHED_BATCH, PTHREAD_INHERIT_SCHED);

    pthread_create(&t, NULL, sr_other, NULL);
    if (pthread_setschedparam(t, SCHED_OTHER, &z) != 0)
        bad = 1;
    bad |= sr_want("other, from main", t, SCHED_OTHER, PTHREAD_INHERIT_SCHED);
    if (pthread_setschedparam(t, SCHED_BATCH, &z) != 0)
        bad = 1;
    sr_go = 1;
    bad |= sr_join(t);

    /* The policy as set, flag included; pthread_getschedparam (known: no lookup) agrees. */
    if (pthread_setschedparam(me, SCHED_BATCH | SCHED_RESET_ON_FORK, &z) != 0)
        bad = 1;
    bad |= sr_want("BATCH | SCHED_RESET_ON_FORK", me, SCHED_BATCH | SCHED_RESET_ON_FORK, PTHREAD_INHERIT_SCHED);
    if (pthread_getschedparam(me, &pol, &got) != 0 || pol != (SCHED_BATCH | SCHED_RESET_ON_FORK))
        bad = 1;
    if (bad)
        fprintf(stderr, "sched_record: FAIL\n");
    return bad;
}
