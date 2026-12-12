/* Page faults of a short program (PAGEFAULTS-2): argv[1] = "true" (startup only), "strings" (see main), "locale"
 * (setlocale(LC_ALL, "") + malloc + printf, the shape of most command-line tools) or "tool" (the
 * shape of a coreutils program such as printf: HOTTEXT-FAULT-TEST) or "fork" (a fork child's faults,
 * see main; "forkmt" and "forkmt-parent": the same with a second thread alive). Prints the
 * process's own minor-fault count at the end (getrusage RUSAGE_SELF ru_minflt) on stderr; "relay"
 * adds a line with the major faults of the run it relayed. */
#include <fcntl.h>
#include <inttypes.h>
#include <libintl.h>
#include <locale.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

static size_t (*volatile len_fn)(const char *) = strlen;
static int (*volatile ncmp_fn)(const char *, const char *, size_t) = strncmp;
static void *(*volatile mchr_fn)(const void *, int, size_t) = memchr;
static int (*volatile mcmp_fn)(const void *, const void *, size_t) = memcmp;
static char *(*volatile scpy_fn)(char *, const char *) = strcpy;

static void at_exit_hook(void) {}

/* "forkmt"'s other thread: blocks in read until the pipe's write end closes. */
struct park_arg {
    long fd;
    int parked; /* set by the thread just before it blocks; main waits for it before forking */
};

/* The store of `parked` is the thread's last write to memory before its read system call blocks (a raw
 * `syscall` right after it: no call, so no stack write between them). Once main has seen it, no fork main
 * makes catches this thread writing a page (a copy-on-write fault in the parent's count). */
static void *park(void *argp) {
    struct park_arg *a = argp;
    char c;
    long ret = 0; /* read(2): x86-64 system call 0 */
    __asm__ volatile("movl $1, %[parked]\n\tsyscall"
                     : "+a"(ret), [parked] "=m"(a->parked)
                     : "D"(a->fd), "S"(&c), "d"(1L)
                     : "rcx", "r11", "memory");
    return (void *)ret;
}

static long minflt(void) {
    struct rusage ru;
    return getrusage(RUSAGE_SELF, &ru) == 0 ? ru.ru_minflt : -1000000;
}

static void put32(unsigned char *p, uint32_t v) {
    for (int i = 0; i < 4; i++)
        p[i] = (unsigned char)(v >> (8 * i));
}

/* A two-entry catalog (header, "hello" -> "hallo") in the .mo layout the GNU gettext manual
 * documents: magic, revision, count, the two string-table offsets, an empty hash table. */
static int write_mo(const char *path) {
    static const char header[] = "Content-Type: text/plain; charset=UTF-8\n";
    const char *orig[2] = {"", "hello"}, *trans[2] = {header, "hallo"};
    unsigned char buf[256] = {0};
    uint32_t n = 2, o = 28, t = o + 8 * n, at = t + 8 * n;
    put32(buf, 0x950412de);
    put32(buf + 8, n);
    put32(buf + 12, o);
    put32(buf + 16, t);
    put32(buf + 24, at);
    for (uint32_t i = 0; i < 2 * n; i++) {
        const char *s = i < n ? orig[i] : trans[i - n];
        uint32_t len = (uint32_t)strlen(s), e = i < n ? o + 8 * i : t + 8 * (i - n);
        put32(buf + e, len);
        put32(buf + e + 4, at);
        memcpy(buf + at, s, len);
        at += len + 1;
    }
    int f = open(path, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC, 0600);
    if (f < 0)
        return -1;
    int ok = write(f, buf, at) == (ssize_t)at;
    close(f);
    return ok ? 0 : -1;
}

/* vfork, then execve(path, argv, envp) in the child (exit 127 if it fails), as raw system calls in
 * one block: the child runs no code and touches no memory before exec, and the program links no
 * library function beyond what its modes already use (vfork, execve, waitpid and getauxval from
 * libc.a moved the program's library layout: setlocale + printf and tool +2). Returns the child's
 * pid or -errno. STARTUP-RELAY-EXEC: a child whose execve fails stores execve's -errno in
 * *exec_err (vfork: the child shares this program's memory, and the parent is suspended until the
 * child exits) before it exits 127, so the parent can name the failure; the exec never happened,
 * so nothing counted ran. */
static long relay_spawn(const char *path, char **argv, char **envp, long *exec_err) {
    long r;
    __asm__ volatile("mov $58, %%eax\n\t" /* SYS_vfork */
                     "syscall\n\t"
                     "test %%rax, %%rax\n\t"
                     "jnz 1f\n\t"
                     "mov $59, %%eax\n\t" /* SYS_execve; rdi, rsi, rdx survive syscall */
                     "syscall\n\t"
                     "mov %%rax, (%4)\n\t" /* only reached when execve failed: rax = -errno */
                     "mov $127, %%edi\n\t"
                     "mov $60, %%eax\n\t" /* SYS_exit */
                     "syscall\n"
                     "1:"
                     /* early clobber: exec_err must not share rax, which vfork overwrites */
                     : "=&a"(r)
                     : "D"(path), "S"(argv), "d"(envp), "r"(exec_err)
                     : "rcx", "r11", "memory");
    return r;
}

int main(int argc, char **argv, char **envp) {
    if (argc > 2 && strcmp(argv[1], "relay") == 0) {
        /* STARTUP-FAULTS-RESTORE-4: "relay <mode>" runs <mode> in a vfork child of this program. The
         * whole-process counts ("true", "locale", "tool") include what the counted process does
         * between fork/spawn and exec, which is the spawning process's code: the test harness spawns
         * through the host C library in one gate pass and through libniji's interposed exports in the
         * other, and the two read one apart. Relayed, the counted process does nothing before exec,
         * whoever spawned this program. The child execs the path this program was exec'd by
         * (AT_EXECFN, 31, from the auxiliary vector after envp) with the same environment, so its
         * stack strings are those of an unrelayed run. */
        char *cargv[] = {argv[0], argv[2], NULL};
        char **e = envp;
        while (*e != NULL)
            e++;
        const char *self = NULL;
        for (unsigned long *a = (unsigned long *)(e + 1); a[0] != 0; a += 2)
            if (a[0] == 31)
                self = (const char *)a[1];
        /* STARTUP-RELAY-EXEC: every failure of the relay itself names its step and errno on
         * stderr (the harness puts stderr in its failure message); an exit status alone did not say
         * which program of the chain failed, or why. */
        if (self == NULL) {
            fprintf(stderr, "page_faults relay: no AT_EXECFN in the auxiliary vector\n");
            return 7;
        }
        long xerr = 0;
        long p = relay_spawn(self, cargv, envp, &xerr);
        if (p < 0) {
            fprintf(stderr, "page_faults relay: vfork failed: errno %ld\n", -p);
            return 5;
        }
        struct rusage ru;
        int st;
        if (wait4((pid_t)p, &st, 0, &ru) != p) {
            fprintf(stderr, "page_faults relay: wait4 failed\n");
            return 5;
        }
        if (xerr < 0) {
            fprintf(stderr, "page_faults relay: execve %s failed: errno %ld\n", self, -xerr);
            return 127;
        }
        /* After the counted run's line: its major faults (pages read from storage, which the page cache
         * had dropped). Such a run's minor count depends on what the cache held, not on the layout alone.
         * Printed here only: the build traces the other modes, and their code is a layout key. */
        fprintf(stderr, "majflt %ld\n", ru.ru_majflt);
        return WIFEXITED(st) ? WEXITSTATUS(st) : 6;
    }
    if (argc > 1 && strcmp(argv[1], "fork") == 0) {
        /* TIMING-COV-FORK-COW-FAULTS: "fork" = fork + _exit(0) + wait4, twice; prints the minor
         * faults of the second child (wait4's rusage: from fork to exit). fork copies no page
         * tables of the file-backed text, so the child faults once per 64 KiB text window its
         * path touches, plus its copy-on-write writes. */
        long child = -1;
        for (int i = 0; i < 2; i++) {
            pid_t p = fork();
            if (p == 0)
                _exit(0);
            struct rusage ru;
            int st;
            if (p < 0 || wait4(p, &st, 0, &ru) != p || !WIFEXITED(st) || WEXITSTATUS(st) != 0)
                return 4;
            child = ru.ru_minflt;
        }
        fprintf(stderr, "minflt %ld\n", child);
        return 0;
    }
    if (argc > 1 && (strcmp(argv[1], "forkmt") == 0 || strcmp(argv[1], "forkmt-parent") == 0)) {
        /* "fork" with one other thread alive (parked in read on a pipe), so fork takes the library's locks
         * before the clone and both sides release them after it. Prints the second child's minor faults
         * ("forkmt") or the parent's over the second fork, from just before it to the child's reaping
         * ("forkmt-parent"). */
        int fds[2];
        pthread_t t;
        struct park_arg arg = {0, 0};
        if (pipe(fds) != 0)
            return 4;
        arg.fd = fds[0];
        if (pthread_create(&t, NULL, park, &arg) != 0)
            return 4;
        /* Fork only once the thread has parked; one still starting adds its own
         * copy-on-write faults to the count. An iteration budget, not a blocking wait: the hot-text tracer
         * (tools/hottext/trace_gdb.py, scheduler-locking) never runs a created thread, so under it the budget
         * runs out, and the traced path gains no function (an inline loop, no call). */
        for (unsigned long spin = 0; spin < (1UL << 28) && !__atomic_load_n(&arg.parked, __ATOMIC_ACQUIRE); spin++)
            ;
        long child = -1, parent = -1;
        for (int i = 0; i < 2; i++) {
            long f0 = minflt();
            pid_t p = fork();
            if (p == 0)
                _exit(0);
            struct rusage ru;
            int st;
            if (p < 0 || wait4(p, &st, 0, &ru) != p || !WIFEXITED(st) || WEXITSTATUS(st) != 0)
                return 4;
            parent = minflt() - f0;
            child = ru.ru_minflt;
        }
        close(fds[1]);
        if (pthread_join(t, NULL) != 0)
            return 4;
        fprintf(stderr, "minflt %ld\n", argv[1][6] == '-' ? parent : child);
        return 0;
    }
    if (argc > 1 && strcmp(argv[1], "rebind") == 0) {
        /* COLDSTART-BINDTEXTDOMAIN-REBIND-2: a catalog looked up, then bound again to the same
         * directory and looked up again (cbench_opt's second pass); prints only the faults of the
         * second bindtextdomain + dgettext (the repeat lookup's text is in the hot group). */
        setlocale(LC_ALL, "");
        char dir[] = "/tmp/niji-pf-rebind.XXXXXX", sub[96], mo[128];
        if (mkdtemp(dir) == NULL)
            return 1;
        snprintf(sub, sizeof sub, "%s/en_US", dir);
        mkdir(sub, 0700);
        snprintf(sub, sizeof sub, "%s/en_US/LC_MESSAGES", dir);
        mkdir(sub, 0700);
        snprintf(mo, sizeof mo, "%s/pfrebind.mo", sub);
        long n = write_mo(mo) == 0;
        n += bindtextdomain("pfrebind", dir) != NULL && strcmp(dgettext("pfrebind", "hello"), "hallo") == 0;
        n += strcmp(dgettext("pfrebind-absent", "no catalog"), "no catalog") == 0;
        long f0 = minflt();
        n += bindtextdomain("pfrebind", dir) != NULL && strcmp(dgettext("pfrebind", "hello"), "hallo") == 0;
        long f1 = minflt();
        unlink(mo);
        rmdir(sub);
        snprintf(sub, sizeof sub, "%s/en_US", dir);
        rmdir(sub);
        rmdir(dir);
        fprintf(stderr, "minflt %ld\n", n == 4 ? f1 - f0 : -1);
        return 0;
    }
    if (argc > 1 && strcmp(argv[1], "mktime") == 0) {
        /* PERF-FIRSTCALL-MKTIME-SNPRINTF: the first mktime after localtime_r loaded the zone
         * (cbench_opt's cold rows); prints only that call's faults. The zone's one-time setup
         * belongs to the load, not to this call. */
        setenv("TZ", "America/New_York", 1);
        time_t when = 1759579200;
        struct tm r, t;
        long n = localtime_r(&when, &r) != NULL;
        t = r;
        t.tm_isdst = -1;
        long f0 = minflt();
        n += mktime(&t) == when;
        long f1 = minflt();
        fprintf(stderr, "minflt %ld\n", n == 2 ? f1 - f0 : -1);
        return 0;
    }
    if (argc > 1 && strcmp(argv[1], "localtime") == 0) {
        /* PERF-ZONE-LOAD-FAULTS: the first localtime_r, which reads and parses the zone file
         * (cbench_opt's first_localtime_r row). HEAP-RSEQ-NODE-3: prints the whole process's
         * faults up to the end of that call (start-up plus the call), so one-time work that moves
         * between start-up and the first call (the lazy vDSO lookup) counts once either way. */
        setenv("TZ", "America/New_York", 1);
        time_t when = 1759579200;
        struct tm r;
        long n = localtime_r(&when, &r) != NULL;
        long f1 = minflt();
        fprintf(stderr, "minflt %ld\n", n == 1 && r.tm_isdst == 1 ? f1 : -1);
        return 0;
    }
    if (argc > 1 && strcmp(argv[1], "localtime_mktime") == 0) {
        /* PERF-ZONE-LOAD-FAULTS-2: the first localtime_r (zone load included) and the first
         * mktime after it, counted together, so a fault that only moves from one call to the
         * other shows as no change and one that is added shows in the sum. HEAP-RSEQ-NODE-3: the
         * whole process's faults up to the end of the first mktime (start-up included), as for
         * "localtime". */
        setenv("TZ", "America/New_York", 1);
        time_t when = 1759579200;
        struct tm r, t;
        long n = localtime_r(&when, &r) != NULL;
        t = r;
        t.tm_isdst = -1;
        n += mktime(&t) == when;
        long f1 = minflt();
        fprintf(stderr, "minflt %ld\n", n == 2 && r.tm_isdst == 1 ? f1 : -1);
        return 0;
    }
    if (argc > 1 && strcmp(argv[1], "float") == 0) {
        /* PERF-FIRSTCALL-MKTIME-SNPRINTF: the faults of a program's first float conversion
         * (cbench_opt's first_snprintf shape); the common %.2f must not probe a large stack frame. */
        char b[64];
        volatile double v = 3.25;
        long f0 = minflt();
        long n = snprintf(b, sizeof b, "%s=%d (%.2f)", "key", 42, v) == 13;
        long f1 = minflt();
        fprintf(stderr, "minflt %ld\n", n == 1 ? f1 - f0 : -1);
        return 0;
    }
    if (argc > 1 && strcmp(argv[1], "strings") == 0) {
        /* RC1-FIRST: "strings" = after printf, the first calls of the common string functions;
         * prints only the faults those calls took (their entry points are in the hot group). */
        printf("%s %d\n", "a", 5);
        fflush(stdout);
        char b[64];
        const char *volatile s = "a line of text: compared";
        /* #4677: the pointers live in this program's own .data; read them before f0, so the window
         * counts libc's string calls only, not the first touch of the probe's own data page. */
        size_t (*len)(const char *) = len_fn;
        int (*ncmp)(const char *, const char *, size_t) = ncmp_fn;
        void *(*mchr)(const void *, int, size_t) = mchr_fn;
        int (*mcmp)(const void *, const void *, size_t) = mcmp_fn;
        char *(*scpy)(char *, const char *) = scpy_fn;
        long f0 = minflt();
        long n = (long)len(s) + ncmp(s, "a line", 6) + (mchr(s, ':', 20) != NULL) + mcmp(s, "a l", 3);
        n += scpy(b, s) == b;
        long f1 = minflt();
        fprintf(stderr, "minflt %ld\n", n == 26 ? f1 - f0 : -1);
        return 0;
    }
    if (argc > 1 && strcmp(argv[1], "locale") == 0) {
        setlocale(LC_ALL, "");
        char *volatile p = malloc(100);
        printf("%s %d\n", p ? "a" : "b", 5);
        fflush(stdout);
        free(p);
    }
    if (argc > 1 && strcmp(argv[1], "tool") == 0) {
        /* HOTTEXT-FAULT-TEST: what a coreutils tool (printf "%s %d %x\n" a 1 1) runs before and
         * after main: setlocale, bindtextdomain/textdomain, atexit, getenv, strtoimax, printf,
         * then a stdout flush. A stale hot-text list (functions of this path outside the hot
         * group) shows as extra file-backed text faults; PRINTF-LOOP-FAULTS: 14 -> 17 pages. */
        setlocale(LC_ALL, "");
        bindtextdomain("coreutils", "/nonexistent/locale");
        textdomain("coreutils");
        atexit(at_exit_hook);
        const char *volatile e = getenv("POSIXLY_CORRECT");
        const char *volatile num = "17";
        char *end;
        intmax_t v = strtoimax(num, &end, 10);
        unsigned long x = strtoumax("1f", &end, 16);
        printf("%s %jd %lx %d\n", e ? "p" : "a", v, x, (int)(end != NULL));
        if (fflush(stdout) != 0)
            return 3;
    }
    struct rusage ru;
    if (getrusage(RUSAGE_SELF, &ru) != 0)
        return 2;
    fprintf(stderr, "minflt %ld\n", ru.ru_minflt);
    return 0;
}
