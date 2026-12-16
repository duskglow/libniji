/* Run a command with chosen system calls refused with ENOSYS, as a kernel that predates them
 * (or a seccomp policy that does not know them) refuses them, or with a call that kills the
 * process, as an allowlist sandbox does; every other call is allowed (tests/enosys_fallbacks.rs).
 * The filter is inherited by every child and survives exec.
 * Needs no privilege (`PR_SET_NO_NEW_PRIVS`), like oracle/aio_noring.c.
 *
 * Usage: enosys_trap NAME[:kill][,NAME[:kill]...] COMMAND ARGS...
 * NAME: clock_gettime clone3 close_range faccessat2 fchmodat2 getrandom gettimeofday openat2
 *       pidfd_open prctl statx time (prctl's PR_SET_NAME is always allowed) */
#define _GNU_SOURCE
#include <errno.h>
#include <linux/audit.h>
#include <linux/filter.h>
#include <linux/seccomp.h>
#include <stddef.h>
#include <stdio.h>
#include <string.h>
#include <sys/prctl.h>
#include <unistd.h>

/* x86_64 numbers; the headers of older systems lack the newest ones. */
static const struct {
    const char *name;
    unsigned nr;
} calls[] = {
    {"gettimeofday", 96}, {"prctl", 157},       {"time", 201},       {"clock_gettime", 228},
    {"getrandom", 318},   {"statx", 332},       {"pidfd_open", 434}, {"clone3", 435},
    {"close_range", 436}, {"openat2", 437},     {"faccessat2", 439}, {"fchmodat2", 452},
};

int main(int argc, char **argv)
{
    if (argc < 3) {
        fprintf(stderr, "usage: enosys_trap NAME[:kill][,NAME[:kill]...] COMMAND ARGS...\n");
        return 2;
    }
    unsigned nrs[16];
    unsigned actions[16];
    unsigned n = 0;
    char list[256];
    snprintf(list, sizeof list, "%s", argv[1]);
    for (char *save = NULL, *name = strtok_r(list, ",", &save); name; name = strtok_r(NULL, ",", &save)) {
        char *mode = strchr(name, ':');
        unsigned action = SECCOMP_RET_ERRNO | (ENOSYS & SECCOMP_RET_DATA);
        if (mode) {
            *mode++ = '\0';
            if (strcmp(mode, "kill") != 0) {
                fprintf(stderr, "enosys_trap: unknown action: %s\n", mode);
                return 2;
            }
            action = SECCOMP_RET_KILL_PROCESS;
        }
        unsigned i = 0;
        while (i < sizeof calls / sizeof calls[0] && strcmp(calls[i].name, name) != 0)
            i++;
        if (i == sizeof calls / sizeof calls[0] || n == 16) {
            fprintf(stderr, "enosys_trap: unknown or too many system calls: %s\n", name);
            return 2;
        }
        nrs[n] = calls[i].nr;
        actions[n++] = action;
    }
    /* Other architectures pass; on x86_64 each listed number returns its action. */
    struct sock_filter f[4 + 5 * 16 + 1];
    unsigned k = 0;
    f[k++] = (struct sock_filter)BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, arch));
    f[k++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, AUDIT_ARCH_X86_64, 1, 0);
    f[k++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW);
    f[k++] = (struct sock_filter)BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, nr));
    for (unsigned i = 0; i < n; i++) {
        /* A match falls through to its return; else the next test. prctl(PR_SET_NAME) passes,
         * as allowlist sandboxes let it (the test harness names its threads with it). */
        if (nrs[i] == 157) {
            f[k++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, nrs[i], 0, 4);
            f[k++] = (struct sock_filter)BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, args[0]));
            f[k++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, PR_SET_NAME, 0, 1);
            f[k++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW);
        } else {
            f[k++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, nrs[i], 0, 1);
        }
        f[k++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, actions[i]);
    }
    f[k++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW);
    struct sock_fprog prog = {(unsigned short)k, f};
    if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0 || prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &prog) != 0) {
        perror("enosys_trap: seccomp");
        return 2;
    }
    execvp(argv[2], argv + 2);
    perror("enosys_trap: exec");
    return 127;
}
