/* Spec §15.1 (accept/accept4 contract) and D-15.9: accept() makes the kernel's accept call (43
 * on x86_64), accept4() its own (288). A seccomp filter shaped like dhcpcd's privilege-separated
 * helper (accept allowed, accept4 not) must admit accept() on a pending connection; the same filter
 * must kill a process calling accept4(), which shows the filter is live and accept4 unchanged.
 * Each call runs in a forked child under the filter; the parent judges how the child ended. */
#define _GNU_SOURCE
#include <errno.h>
#include <linux/audit.h>
#include <linux/filter.h>
#include <linux/seccomp.h>
#include <signal.h>
#include <stddef.h>
#include <stdio.h>
#include <sys/prctl.h>
#include <sys/socket.h>
#include <sys/syscall.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <unistd.h>

#include "expect_crash.h"

#ifdef SECCOMP_RET_KILL_PROCESS
#define KILL_RET SECCOMP_RET_KILL_PROCESS
#else
#define KILL_RET SECCOMP_RET_KILL
#endif

/* Kill accept4, allow every other call (the x86_64 ABI only). 0 on success, else the errno of
 * the refusal. */
static int no_accept4(void) {
    struct sock_filter f[] = {
        BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, arch)),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, AUDIT_ARCH_X86_64, 1, 0),
        BPF_STMT(BPF_RET | BPF_K, KILL_RET),
        BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, nr)),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, __NR_accept4, 0, 1),
        BPF_STMT(BPF_RET | BPF_K, KILL_RET),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW),
    };
    struct sock_fprog prog = {(unsigned short)(sizeof f / sizeof f[0]), f};
    if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0 || prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &prog) != 0)
        return errno;
    return 0;
}

/* Exit statuses of a child: 0 the call returned a connection, 2 it failed, 3 the filter was
 * refused, 77 the kernel has no seccomp filters (EINVAL). The accept4 child is killed on
 * purpose; the accept child's kill would be a failure, so it may dump. */
static int child(int l, int four) {
    if (four)
        expect_crash();
    int e = no_accept4();
    if (e != 0)
        _exit(e == EINVAL ? 77 : 3);
    struct sockaddr_un p;
    socklen_t pl = sizeof p;
    int s = four ? accept4(l, (struct sockaddr *)&p, &pl, 0) : accept(l, (struct sockaddr *)&p, &pl);
    /* The client is unbound: its address is the family alone. */
    _exit(s >= 0 && pl == sizeof(sa_family_t) && p.sun_family == AF_UNIX ? 0 : 2);
}

static int run(int l, int four) {
    pid_t pid = fork();
    if (pid < 0) {
        perror("fork");
        return -1;
    }
    if (pid == 0)
        child(l, four);
    int st;
    if (waitpid(pid, &st, 0) != pid) {
        perror("waitpid");
        return -1;
    }
    return st;
}

int main(void) {
    int l = socket(AF_UNIX, SOCK_STREAM, 0);
    struct sockaddr_un a = {.sun_family = AF_UNIX};
    socklen_t n = sizeof(sa_family_t); /* autobind: an abstract name of the kernel's choosing */
    if (l < 0 || bind(l, (struct sockaddr *)&a, n) != 0 || listen(l, 4) != 0) {
        perror("listener");
        return 1;
    }
    n = sizeof a;
    if (getsockname(l, (struct sockaddr *)&a, &n) != 0) {
        perror("getsockname");
        return 1;
    }
    for (int i = 0; i < 2; i++) {
        int c = socket(AF_UNIX, SOCK_STREAM, 0);
        if (c < 0 || connect(c, (struct sockaddr *)&a, n) != 0) {
            perror("connect");
            return 1;
        }
    }

    int st = run(l, 0);
    if (st == -1)
        return 1;
    if (WIFEXITED(st) && WEXITSTATUS(st) == 77) {
        fprintf(stderr, "s15_accept_seccomp: SKIP: this kernel refuses a seccomp filter (no CONFIG_SECCOMP_FILTER)\n");
        return 0;
    }
    if (WIFSIGNALED(st) && WTERMSIG(st) == SIGSYS) {
        fprintf(stderr, "s15_accept_seccomp: accept() was killed by a filter that allows only the accept call: it made another call (accept4?)\n");
        return 1;
    }
    if (!WIFEXITED(st) || WEXITSTATUS(st) != 0) {
        fprintf(stderr, "s15_accept_seccomp: accept() under the filter: status %#x, not a connection\n", st);
        return 1;
    }

    st = run(l, 1);
    if (st == -1)
        return 1;
    if (!WIFSIGNALED(st) || WTERMSIG(st) != SIGSYS) {
        fprintf(stderr, "s15_accept_seccomp: accept4() under the filter: status %#x, not killed by SIGSYS\n", st);
        return 1;
    }
    return 0;
}
