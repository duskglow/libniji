/* The default thread stack under a sandbox (spec §22.2 default attributes; D-22.31): a program
 * that installs a seccomp filter after start-up, as chrony's `-F 1` does, may forbid the rlimit
 * calls. The default stack size is the RLIMIT_STACK soft limit at start-up, so creating
 * threads with default attributes and reading the default attributes make none of those calls,
 * and a setrlimit(RLIMIT_STACK) after start-up leaves the default for new threads as it was.
 *
 * stack_sandbox_check() runs two forked children and returns 0, or a code from 1 to 9 with a line
 * on standard error. The first lowers RLIMIT_STACK, installs a filter that kills prlimit64,
 * getrlimit and setrlimit, then creates a thread with default attributes and reads the
 * default size three ways; the second installs the same filter and calls getrlimit, which must
 * kill it (the filter is live). The first child touches no default attribute before the filter, so
 * a library that reads the limit on first use is killed there. A kernel without seccomp filters
 * skips the check (stack_sandbox_skipped is set). x86_64 system call numbers only. */
#include <errno.h>
#include <linux/audit.h>
#include <linux/filter.h>
#include <linux/seccomp.h>
#include <pthread.h>
#include <signal.h>
#include <stddef.h>
#include <stdio.h>
#include <sys/prctl.h>
#include <sys/resource.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

#ifdef SECCOMP_RET_KILL_PROCESS
#define STACK_SANDBOX_KILL SECCOMP_RET_KILL_PROCESS
#else
#define STACK_SANDBOX_KILL SECCOMP_RET_KILL
#endif

static int stack_sandbox_skipped;

/* Kill prlimit64, getrlimit and setrlimit; allow every other call (uname too: chrony's list allows
 * it, and libniji's first new thread mapping asks it, D-22.9). 0, or the errno of the
 * refusal. */
static int stack_sandbox_filter(void)
{
    struct sock_filter f[] = {
        BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, arch)),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, AUDIT_ARCH_X86_64, 1, 0),
        BPF_STMT(BPF_RET | BPF_K, STACK_SANDBOX_KILL),
        BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, nr)),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, __NR_prlimit64, 3, 0),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, __NR_getrlimit, 2, 0),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, __NR_setrlimit, 1, 0),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW),
        BPF_STMT(BPF_RET | BPF_K, STACK_SANDBOX_KILL),
    };
    struct sock_fprog prog = {(unsigned short)(sizeof f / sizeof f[0]), f};
    if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0 || prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &prog) != 0)
        return errno;
    return 0;
}

/* A running thread's stack as pthread_getattr_np reports it, against the default size: at least
 * that size and less than a page over it. The reference reports the size exactly; libniji's
 * static programs with static TLS report the stack up to the TLS block, which its alignment can
 * put a few bytes higher (8 MiB + 60 with s22_more's one int). The attribute objects are compared
 * exactly. Either way the size set by the later setrlimit, half the default, is refused. */
static int stack_sandbox_near(size_t seen, size_t want)
{
    return seen >= want && seen - want < 4096;
}

static void *stack_sandbox_body(void *arg)
{
    pthread_attr_t a;
    size_t sz = 0;
    if (pthread_getattr_np(pthread_self(), &a) == 0) {
        pthread_attr_getstacksize(&a, &sz);
        pthread_attr_destroy(&a);
    }
    *(size_t *)arg = sz;
    return NULL;
}

/* The first child. Exit 0 all agree, 2..5 a size differs (which one), 6 the setup failed,
 * 77 the kernel refused the filter (no seccomp filters). */
static int stack_sandbox_child(size_t want)
{
    struct rlimit r;
    if (getrlimit(RLIMIT_STACK, &r) != 0)
        return 6;
    r.rlim_cur = want / 2;
    if (setrlimit(RLIMIT_STACK, &r) != 0)
        return 6;
    int e = stack_sandbox_filter();
    if (e != 0)
        return e == EINVAL ? 77 : 6;
    pthread_t t;
    size_t seen = 0;
    if (pthread_create(&t, NULL, stack_sandbox_body, &seen) != 0 || pthread_join(t, NULL) != 0)
        return 6;
    if (!stack_sandbox_near(seen, want)) {
        fprintf(stderr, "stack_sandbox: the new thread's stack: %zu bytes\n", seen);
        return 2;
    }
    pthread_attr_t a;
    size_t sz = 0;
    if (pthread_attr_init(&a) != 0 || pthread_attr_getstacksize(&a, &sz) != 0 || sz != want)
        return 3;
    pthread_attr_destroy(&a);
    sz = 0;
    if (pthread_getattr_default_np(&a) != 0 || pthread_attr_getstacksize(&a, &sz) != 0 || sz != want)
        return 4;
    pthread_attr_destroy(&a);
    /* A second thread after the first: still the start-up size, still no call. */
    seen = 0;
    if (pthread_create(&t, NULL, stack_sandbox_body, &seen) != 0 || pthread_join(t, NULL) != 0)
        return 6;
    return stack_sandbox_near(seen, want) ? 0 : 5;
}

static int stack_sandbox_wait(pid_t pid)
{
    int st;
    if (pid < 0 || waitpid(pid, &st, 0) != pid)
        return -1;
    return st;
}

static int stack_sandbox_check(void)
{
    /* The size the start code took: the soft limit now, before anything changes it (2 MiB if
     * unlimited). The parent never reads a default attribute: only the children do. */
    struct rlimit r;
    if (getrlimit(RLIMIT_STACK, &r) != 0)
        return 1;
    size_t want = r.rlim_cur == RLIM_INFINITY ? (size_t)2 << 20 : (size_t)r.rlim_cur;
    fflush(NULL);
    pid_t pid = fork();
    if (pid == 0)
        _exit(stack_sandbox_child(want));
    int st = stack_sandbox_wait(pid);
    if (st == -1)
        return 1;
    if (WIFEXITED(st) && WEXITSTATUS(st) == 77) {
        fprintf(stderr, "stack_sandbox: SKIP: this kernel refuses a seccomp filter (no CONFIG_SECCOMP_FILTER)\n");
        stack_sandbox_skipped = 1;
        return 0;
    }
    if (WIFSIGNALED(st) && WTERMSIG(st) == SIGSYS) {
        fprintf(stderr, "stack_sandbox: killed by a filter that forbids prlimit64, getrlimit and setrlimit: "
                        "a default-attribute thread call made one (the default stack size not taken at start-up?)\n");
        return 7;
    }
    if (!WIFEXITED(st) || WEXITSTATUS(st) != 0) {
        static const char *what[] = {"", "", "the new thread's stack size", "pthread_attr_init's stack size",
                                     "pthread_getattr_default_np's stack size", "the second thread's stack size", "the setup"};
        int c = WIFEXITED(st) ? WEXITSTATUS(st) : 0;
        fprintf(stderr, "stack_sandbox: under the filter, after setrlimit(RLIMIT_STACK, %zu): status %#x: %s is not the start-up %zu\n",
                want / 2, st, c >= 2 && c <= 6 ? what[c] : "?", want);
        return 8;
    }
    fflush(NULL);
    pid = fork();
    if (pid == 0) {
        if (stack_sandbox_filter() != 0)
            _exit(6);
        getrlimit(RLIMIT_STACK, &r);
        _exit(0);
    }
    st = stack_sandbox_wait(pid);
    if (st == -1 || !WIFSIGNALED(st) || WTERMSIG(st) != SIGSYS) {
        fprintf(stderr, "stack_sandbox: getrlimit under the filter: status %#x, not killed by SIGSYS (the filter is not live)\n", st);
        return 9;
    }
    return 0;
}
