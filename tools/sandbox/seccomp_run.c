/* seccomp_run: run a command under a system-call profile, unprivileged (PR_SET_NO_NEW_PRIVS plus a
 * seccomp filter; no root). The filter is inherited by every thread and child and survives exec.
 * Interfaces used: seccomp(2), seccomp_unotify(2), pidfd_open(2), pidfd_getfd(2), the kernel's
 * Documentation/userspace-api/seccomp_filter.rst. See tools/sandbox/README.md.
 *
 * Usage: seccomp_run --nr-defs FILE --profile FILE [--mode real|kill|log|log-errno] [--report FILE]
 *                    -- COMMAND ARGS...
 *   --nr-defs  the x86_64 call numbers: the output of `cc -dM -E -include asm/unistd.h -x c /dev/null`
 *   --profile  a profile under tools/sandbox/profiles (format in the README); repeatable (a .expected
 *              file after its profile)
 *   --mode     real: a call outside the profile gets the profile's own action (default);
 *              kill: it kills the process (SIGSYS), whatever the profile's action, unless a profile
 *              file lists it as expected (then the profile's own action);
 *              log: it is recorded and then runs as if allowed (one run lists every such call);
 *              log-errno: it is recorded and fails as the profile's errno action makes it fail
 *   --report   log modes: append one line per distinct (call, program, calling object) to FILE
 *              (default: standard error)
 * Exit status: the command's (128 + N when signal N ended it); 125 for a launcher error. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <linux/audit.h>
#include <linux/filter.h>
#include <linux/seccomp.h>
#include <poll.h>
#include <signal.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/prctl.h>
#include <sys/resource.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

#define MAX_NR 1024
#define MAX_RULES 1024
#define MAX_SEEN 512

static char *nr_name[MAX_NR];

static struct rule {
    unsigned nr;
    unsigned ret; /* SECCOMP_RET_ALLOW, SECCOMP_RET_ERRNO | n, or EXPECT */
} rules[MAX_RULES];
static unsigned nrules;

/* A call outside the profile that a profile file lists as known (`expect`): kill mode gives it
 * the profile's own action, so only an unknown call kills; the log modes record it as expected. */
#define EXPECT 0xffffffffu
static unsigned char expected[MAX_NR];
static int have_action;

static unsigned default_errno; /* the profile's errno action; 0 when its action is kill */

static int die(const char *what)
{
    fprintf(stderr, "seccomp_run: %s\n", what);
    exit(125);
}

static void load_nr_defs(const char *path)
{
    FILE *f = fopen(path, "r");
    if (!f)
        die("cannot open --nr-defs file");
    char line[256], name[128];
    unsigned nr;
    while (fgets(line, sizeof line, f))
        if (sscanf(line, "#define __NR_%127s %u", name, &nr) == 2 && nr < MAX_NR && !nr_name[nr])
            nr_name[nr] = strdup(name);
    fclose(f);
}

static int lookup(const char *name)
{
    for (unsigned i = 0; i < MAX_NR; i++)
        if (nr_name[i] && strcmp(nr_name[i], name) == 0)
            return (int)i;
    return -1;
}

/* A name the host's numbers lack (another architecture's call) matches nothing and is skipped. */
static void add_rule(const char *name, unsigned ret)
{
    int nr = lookup(name);
    if (nr < 0)
        return;
    if (ret == EXPECT)
        expected[nr] = 1;
    for (unsigned i = 0; i < nrules; i++)
        if (rules[i].nr == (unsigned)nr)
            return; /* the first rule for a call wins: errno lines come before allow lines */
    if (nrules == MAX_RULES)
        die("too many rules");
    rules[nrules++] = (struct rule){(unsigned)nr, ret};
}

static void load_profile(const char *path)
{
    FILE *f = fopen(path, "r");
    if (!f)
        die("cannot open --profile file");
    char line[4096];
    /* Two passes, so an errno line takes precedence over an allow line wherever it stands. */
    for (int pass = 0; pass < 2; pass++) {
        rewind(f);
        while (fgets(line, sizeof line, f)) {
            char *hash = strchr(line, '#');
            if (hash)
                *hash = 0;
            char *save = NULL, *word = strtok_r(line, " \t\n", &save);
            if (!word)
                continue;
            if (strcmp(word, "action") == 0) {
                char *a = strtok_r(NULL, " \t\n", &save), *n = strtok_r(NULL, " \t\n", &save);
                if (!a || (strcmp(a, "kill") != 0 && (strcmp(a, "errno") != 0 || !n || atoi(n) <= 0)))
                    die("bad action line (action kill | action errno N)");
                default_errno = strcmp(a, "errno") == 0 ? (unsigned)atoi(n) : 0;
                have_action = 1;
            } else if (strcmp(word, "errno") == 0) {
                char *n = strtok_r(NULL, " \t\n", &save);
                if (!n || atoi(n) <= 0)
                    die("bad errno line (errno N name...)");
                for (char *c; (c = strtok_r(NULL, " \t\n", &save));)
                    if (pass == 0)
                        add_rule(c, SECCOMP_RET_ERRNO | ((unsigned)atoi(n) & SECCOMP_RET_DATA));
            } else if (strcmp(word, "expect") == 0) {
                for (char *c; (c = strtok_r(NULL, " \t\n", &save));)
                    if (pass == 0)
                        add_rule(c, EXPECT);
            } else if (strcmp(word, "allow") == 0) {
                for (char *c; (c = strtok_r(NULL, " \t\n", &save));)
                    if (pass == 1)
                        add_rule(c, SECCOMP_RET_ALLOW);
            } else {
                die("unknown profile line (action, errno, expect, allow)");
            }
        }
    }
    fclose(f);
}

/* outside: the answer to a call no rule names; known: the answer to an expected one. */
static struct sock_fprog build(unsigned outside, unsigned known)
{
    static struct sock_filter f[8 + 2 * MAX_RULES];
    unsigned k = 0;
    f[k++] = (struct sock_filter)BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, arch));
    f[k++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, AUDIT_ARCH_X86_64, 1, 0);
    f[k++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, outside);
    f[k++] = (struct sock_filter)BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, nr));
    for (unsigned i = 0; i < nrules; i++) {
        f[k++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, rules[i].nr, 0, 1);
        f[k++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, rules[i].ret == EXPECT ? known : rules[i].ret);
    }
    f[k++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, outside);
    return (struct sock_fprog){(unsigned short)k, f};
}

static long install(struct sock_fprog *prog, unsigned flags)
{
    if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0)
        die("PR_SET_NO_NEW_PRIVS failed");
    long fd = syscall(SYS_seccomp, SECCOMP_SET_MODE_FILTER, flags, prog);
    if (fd < 0) {
        perror("seccomp_run: seccomp");
        exit(125);
    }
    return fd;
}

/* One distinct call outside the profile: which call, from which program, from which object. */
static struct seen {
    unsigned nr;
    unsigned long count;
    char exe[160];
    char where[200];
} seen[MAX_SEEN];
static unsigned nseen, dropped;

/* The mapped file holding ip in pid, as "path+0xOFFSET" (the file offset: `addr2line -e path`). */
static void locate(pid_t pid, uint64_t ip, char *out, size_t len)
{
    char path[64], line[512];
    snprintf(out, len, "?+0x%llx", (unsigned long long)ip);
    snprintf(path, sizeof path, "/proc/%d/maps", (int)pid);
    FILE *m = fopen(path, "r");
    if (!m)
        return;
    while (fgets(line, sizeof line, m)) {
        unsigned long long lo, hi, off;
        int name = 0;
        if (sscanf(line, "%llx-%llx %*s %llx %*s %*s %n", &lo, &hi, &off, &name) < 3 || ip < lo || ip >= hi)
            continue;
        char *file = name ? line + name : "";
        file[strcspn(file, "\n")] = 0;
        snprintf(out, len, "%s+0x%llx", *file ? file : "[anon]", (unsigned long long)(ip - lo + off));
        break;
    }
    fclose(m);
}

static void record(pid_t pid, unsigned nr, uint64_t ip)
{
    char exe[160] = "?", where[200], link[64];
    snprintf(link, sizeof link, "/proc/%d/exe", (int)pid);
    ssize_t n = readlink(link, exe, sizeof exe - 1);
    exe[n > 0 ? n : 1] = 0;
    locate(pid, ip, where, sizeof where);
    char *obj_end = strrchr(where, '+');
    size_t obj_len = obj_end ? (size_t)(obj_end - where) : strlen(where);
    for (unsigned i = 0; i < nseen; i++)
        if (seen[i].nr == nr && strcmp(seen[i].exe, exe) == 0 && strncmp(seen[i].where, where, obj_len) == 0 &&
            seen[i].where[obj_len] == '+') {
            seen[i].count++;
            return;
        }
    if (nseen == MAX_SEEN) {
        dropped++;
        return;
    }
    seen[nseen].nr = nr;
    seen[nseen].count = 1;
    snprintf(seen[nseen].exe, sizeof seen[nseen].exe, "%s", exe);
    snprintf(seen[nseen].where, sizeof seen[nseen].where, "%s", where);
    nseen++;
}

static void report(const char *path)
{
    FILE *out = stderr;
    if (path && !(out = fopen(path, "a")))
        die("cannot open --report file");
    for (unsigned i = 0; i < nseen; i++) {
        const char *name = seen[i].nr < MAX_NR && nr_name[seen[i].nr] ? nr_name[seen[i].nr] : "?";
        fprintf(out, "%s\t%s\t%u\t%lu\t%s\t%s\n", seen[i].nr < MAX_NR && expected[seen[i].nr] ? "expected" : "outside", name,
                seen[i].nr, seen[i].count, seen[i].exe, seen[i].where);
    }
    if (dropped)
        fprintf(out, "outside\t(more)\t0\t%u\t?\t?\n", dropped);
    if (out != stderr)
        fclose(out);
}

/* The supervisor: answer every notification until no process uses the filter any more. */
static void supervise(int lfd, int log_only)
{
    struct seccomp_notif_sizes sizes;
    if (syscall(SYS_seccomp, SECCOMP_GET_NOTIF_SIZES, 0, &sizes) != 0)
        die("SECCOMP_GET_NOTIF_SIZES failed");
    struct seccomp_notif *req = calloc(1, sizes.seccomp_notif > sizeof *req ? sizes.seccomp_notif : sizeof *req);
    struct seccomp_notif_resp *resp =
        calloc(1, sizes.seccomp_notif_resp > sizeof *resp ? sizes.seccomp_notif_resp : sizeof *resp);
    if (!req || !resp)
        die("out of memory");
    for (;;) {
        struct pollfd p = {lfd, POLLIN, 0};
        if (poll(&p, 1, -1) < 0) {
            if (errno == EINTR)
                continue;
            die("poll failed");
        }
        if (!(p.revents & POLLIN))
            break; /* POLLHUP: the last filtered process has ended */
        memset(req, 0, sizes.seccomp_notif);
        if (ioctl(lfd, SECCOMP_IOCTL_NOTIF_RECV, req) != 0)
            continue; /* ENOENT: the caller died before the notification was read */
        record((pid_t)req->pid, (unsigned)req->data.nr, req->data.instruction_pointer);
        memset(resp, 0, sizes.seccomp_notif_resp);
        resp->id = req->id;
        /* log: run the call as if allowed; log-errno: fail it with the profile's errno (EPERM for a
         * profile that kills) */
        if (log_only)
            resp->flags = SECCOMP_USER_NOTIF_FLAG_CONTINUE;
        else
            resp->error = -(int)(default_errno ? default_errno : EPERM);
        ioctl(lfd, SECCOMP_IOCTL_NOTIF_SEND, resp); /* ENOENT: the caller is gone; nothing to answer */
    }
    free(req);
    free(resp);
}

int main(int argc, char **argv)
{
    const char *defs = NULL, *profile[8] = {0}, *mode = "real", *report_path = NULL;
    int i = 1;
    for (; i < argc && strcmp(argv[i], "--") != 0; i += 2) {
        if (i + 1 >= argc)
            die("an option lacks its value");
        if (strcmp(argv[i], "--nr-defs") == 0)
            defs = argv[i + 1];
        else if (strcmp(argv[i], "--profile") == 0) {
            unsigned n = 0;
            while (n < 7 && profile[n])
                n++;
            profile[n] = argv[i + 1];
        } else if (strcmp(argv[i], "--mode") == 0)
            mode = argv[i + 1];
        else if (strcmp(argv[i], "--report") == 0)
            report_path = argv[i + 1];
        else
            die("usage: seccomp_run --nr-defs FILE --profile FILE [--mode real|kill|log|log-errno] [--report FILE] "
                "-- COMMAND ARGS...");
    }
    if (!defs || !profile[0] || i + 1 >= argc)
        die("usage: seccomp_run --nr-defs FILE --profile FILE [--mode real|kill|log|log-errno] [--report FILE] "
            "-- COMMAND ARGS...");
    char **cmd = argv + i + 1;
    load_nr_defs(defs);
    for (unsigned n = 0; profile[n]; n++)
        load_profile(profile[n]);
    if (!have_action)
        die("no profile file has an action line");
    int logging = strcmp(mode, "log") == 0 || strcmp(mode, "log-errno") == 0;
    if (!logging) {
        unsigned real = default_errno ? SECCOMP_RET_ERRNO | default_errno : SECCOMP_RET_KILL_PROCESS, outside = real;
        if (strcmp(mode, "kill") == 0)
            outside = SECCOMP_RET_KILL_PROCESS;
        else if (strcmp(mode, "real") != 0)
            die("unknown --mode");
        /* A process the filter kills leaves no core file behind */
        struct rlimit core = {0, 0};
        if (outside == SECCOMP_RET_KILL_PROCESS)
            setrlimit(RLIMIT_CORE, &core);
        struct sock_fprog prog = build(outside, real);
        install(&prog, 0);
        execvp(cmd[0], cmd);
        perror("seccomp_run: exec");
        return 127;
    }
    /* The child installs the filter with a listener and hands the listener's number back; the
     * parent takes the file with pidfd_getfd and supervises. The child's own calls after the
     * filter (write, read, execve) are in every profile. */
    int back[2], go[2];
    if (pipe2(back, O_CLOEXEC) != 0 || pipe2(go, O_CLOEXEC) != 0)
        die("pipe failed");
    struct sock_fprog prog = build(SECCOMP_RET_USER_NOTIF, SECCOMP_RET_USER_NOTIF);
    pid_t pid = fork();
    if (pid < 0)
        die("fork failed");
    if (pid == 0) {
        int fd = (int)install(&prog, SECCOMP_FILTER_FLAG_NEW_LISTENER);
        char c;
        if (write(back[1], &fd, sizeof fd) != sizeof fd || read(go[0], &c, 1) != 1)
            _exit(125);
        execvp(cmd[0], cmd);
        _exit(127);
    }
    close(back[1]);
    close(go[0]);
    int cfd = -1;
    int lfd = -1;
    if (read(back[0], &cfd, sizeof cfd) == sizeof cfd) {
        int pidfd = (int)syscall(SYS_pidfd_open, pid, 0);
        lfd = pidfd < 0 ? -1 : (int)syscall(SYS_pidfd_getfd, pidfd, cfd, 0);
    }
    if (lfd < 0) {
        kill(pid, SIGKILL);
        waitpid(pid, NULL, 0);
        die("cannot take the child's seccomp listener");
    }
    if (write(go[1], "x", 1) != 1)
        die("cannot start the child");
    supervise(lfd, strcmp(mode, "log") == 0);
    int st = 0;
    while (waitpid(pid, &st, 0) < 0 && errno == EINTR)
        ;
    report(report_path);
    return WIFEXITED(st) ? WEXITSTATUS(st) : 128 + WTERMSIG(st);
}
