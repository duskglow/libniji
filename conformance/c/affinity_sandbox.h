/* Spec §22.2 (pthread_getattr_np: the actual attributes of a running thread, including its stack
 * bounds) and D-22.40. Under a seccomp filter that answers sched_getaffinity with ENOSYS (a
 * browser sandbox does so on purpose), pthread_getattr_np still returns 0 for the main thread and
 * for a new thread, with the stack and guard it reports without the filter, and the affinity reads
 * as on a fresh attribute object. Any other answer (EPERM here) is returned to the caller.
 *
 * affinity_sandbox_check() runs one forked child per error (ENOSYS, EPERM) and returns 0, or 1 with
 * a line on standard error. A kernel without seccomp filters skips the check
 * (affinity_sandbox_skipped is set). x86_64 system call numbers only. Run on the reference too. */
#define _GNU_SOURCE
#include <errno.h>
#include <linux/audit.h>
#include <linux/filter.h>
#include <linux/seccomp.h>
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>
#include <sys/prctl.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

static int affinity_sandbox_skipped;

/* sched_getaffinity answers -err; every other call is allowed. 0, or the errno of the refusal. */
static int as_filter(int err)
{
    struct sock_filter f[] = {
        BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, arch)),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, AUDIT_ARCH_X86_64, 1, 0),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_KILL_PROCESS),
        BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, nr)),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, __NR_sched_getaffinity, 1, 0),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | ((unsigned)err & SECCOMP_RET_DATA)),
    };
    struct sock_fprog prog = {.len = sizeof f / sizeof f[0], .filter = f};
    if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0 || prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &prog) != 0)
        return errno;
    return 0;
}

/* What pthread_getattr_np reported for one thread. */
struct as_seen {
    int rc;
    void *addr;
    size_t size, guard;
    int detach;
    int local_in;   /* a local of the thread lies in [addr, addr + size) */
    int unset;      /* pthread_attr_getaffinity_np gives 0 and what a fresh attribute gives */
};

static void as_read(struct as_seen *s)
{
    int here = 0;
    pthread_attr_t a, fresh;
    cpu_set_t got, want;
    memset(s, 0, sizeof *s);
    s->rc = pthread_getattr_np(pthread_self(), &a);
    if (s->rc != 0)
        return;
    pthread_attr_getstack(&a, &s->addr, &s->size);
    pthread_attr_getguardsize(&a, &s->guard);
    pthread_attr_getdetachstate(&a, &s->detach);
    s->local_in = (char *)&here >= (char *)s->addr && (char *)&here < (char *)s->addr + s->size;
    memset(&got, 0x5a, sizeof got);
    memset(&want, 0xa5, sizeof want);
    pthread_attr_init(&fresh);
    s->unset = pthread_attr_getaffinity_np(&a, sizeof got, &got) == 0 &&
               pthread_attr_getaffinity_np(&fresh, sizeof want, &want) == 0 && memcmp(&got, &want, sizeof got) == 0;
    pthread_attr_destroy(&fresh);
    pthread_attr_destroy(&a);
}

static void *as_body(void *arg)
{
    as_read(arg);
    return NULL;
}

static int as_thread(pthread_attr_t *attr, struct as_seen *s)
{
    pthread_t t;
    return pthread_create(&t, attr, as_body, s) == 0 && pthread_join(t, NULL) == 0;
}

/* The child for one error. Exit 0 all agree; 2 the filter is not live; 3..6 the main thread
 * (rc, stack, local, affinity); 7..10 the new thread (the same); 11 the setup failed; 77 the kernel
 * refused the filter. */
static int as_child(int err)
{
    pthread_attr_t attr;
    struct as_seen m0, m1, t0, t1;
    if (pthread_attr_init(&attr) != 0 || pthread_attr_setstacksize(&attr, (size_t)1 << 20) != 0)
        return 11;
    /* Without the filter: what each kind of thread reports. */
    as_read(&m0);
    if (m0.rc != 0 || !as_thread(&attr, &t0) || t0.rc != 0)
        return 11;
    int e = as_filter(err);
    if (e != 0)
        return e == EINVAL ? 77 : 11;
    cpu_set_t set;
    errno = 0;
    if (syscall(__NR_sched_getaffinity, 0, sizeof set, &set) != -1 || errno != err)
        return 2;
    as_read(&m1);
    if (err != ENOSYS) {
        /* Any other refusal is the caller's, for both kinds of thread. */
        if (m1.rc != err)
            return 3;
        if (!as_thread(&attr, &t1))
            return 11;
        return t1.rc == err ? 0 : 7;
    }
    if (m1.rc != 0)
        return 3;
    if (m1.addr != m0.addr || m1.size != m0.size || m1.guard != m0.guard || m1.detach != m0.detach)
        return 4;
    if (!m1.local_in)
        return 5;
    if (!m1.unset)
        return 6;
    if (!as_thread(&attr, &t1))
        return 11;
    if (t1.rc != 0)
        return 7;
    if (t1.size != t0.size || t1.guard != t0.guard || t1.detach != t0.detach)
        return 8;
    if (!t1.local_in)
        return 9;
    if (!t1.unset)
        return 10;
    pthread_attr_destroy(&attr);
    return 0;
}

static int affinity_sandbox_check(void)
{
    static const int errs[] = {ENOSYS, EPERM};
    static const char *what[] = {"", "", "the filter is not live (sched_getaffinity did not fail with it)",
                                 "the main thread: pthread_getattr_np did not return 0 (ENOSYS) or the error (other)",
                                 "the main thread: the stack, guard or detach state differs from the unfiltered call",
                                 "the main thread: its stack does not hold a local",
                                 "the main thread: the affinity does not read as on a fresh attribute",
                                 "a new thread: pthread_getattr_np did not return 0 (ENOSYS) or the error (other)",
                                 "a new thread: the stack size, guard or detach state differs from an unfiltered thread",
                                 "a new thread: its stack does not hold a local",
                                 "a new thread: the affinity does not read as on a fresh attribute",
                                 "the setup"};
    for (size_t i = 0; i < sizeof errs / sizeof errs[0]; i++) {
        fflush(NULL);
        pid_t pid = fork();
        if (pid == 0)
            _exit(as_child(errs[i]));
        int st;
        if (pid < 0 || waitpid(pid, &st, 0) != pid)
            return 1;
        if (WIFEXITED(st) && WEXITSTATUS(st) == 77) {
            fprintf(stderr, "affinity_sandbox: SKIP: this kernel refuses a seccomp filter (no CONFIG_SECCOMP_FILTER)\n");
            affinity_sandbox_skipped = 1;
            return 0;
        }
        if (!WIFEXITED(st) || WEXITSTATUS(st) != 0) {
            int c = WIFEXITED(st) ? WEXITSTATUS(st) : 0;
            fprintf(stderr, "affinity_sandbox: sched_getaffinity answering %s: status %#x: %s\n", strerror(errs[i]), st,
                    c >= 2 && c <= 11 ? what[c] : "?");
            return 1;
        }
    }
    return 0;
}
