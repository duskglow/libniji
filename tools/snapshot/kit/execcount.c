/* execcount: the snapshot kit's start-up counter (copy it into the kit's startup/ directory; COUNT-ENV-LENGTH).
 * User-mode instructions and page faults of a program from exec to exit, counted with perf_event_open
 * (enable_on_exec, user mode only) on a forked child that waits on a pipe until the counters are open.
 *
 *   execcount LIBPATH RUNS PROG
 *   execcount --pair RUNS LIBPATH_A PROG_A LIBPATH_B PROG_B
 *
 * A start-up's count depends on inputs other than the program. One input at a time on the same products (Zen 1,
 * ASLR off, handoff/COUNT-ENV-LENGTH.md): libniji's start costs about 16 instructions per byte of argv[0] and 8
 * per byte of environment; the loader's work grows by about 22 (libniji) and 31 (glibc) per byte of
 * LD_LIBRARY_PATH; and moving the stack strings (AT_EXECFN, argv, environment) moves either library by up to
 * about 70 in alignment steps. A product set's path once entered all of them, so a 16-character longer kit path
 * gave +537. Two product sets therefore compare only with equal inputs:
 *  - normalised: argv is {"prog"} and the program is executed through a descriptor (execveat with AT_EMPTY_PATH on
 *    descriptor 9), so AT_EXECFN is "/dev/fd/9" wherever the program lies;
 *  - refused (--pair, exit 6, before anything runs): LD_LIBRARY_PATH values or PT_INTERP paths of unequal length,
 *    the loader's own work that no padding removes. The single form prints both lengths on its line, so lines of
 *    two runs show such a difference as itself.
 * The environment is LD_LIBRARY_PATH alone. The counter adds a small spread to each run (interrupts during the run:
 * +0 to +2 at 0.7M instructions, base and +1 about equally often), so the median of RUNS moves by 1 between
 * identical runs; the minimum is the figure to compare.
 *
 * Prints "instr_median I instr_min A instr_max B faults_median F faults_min C faults_max D libpath_len L
 * interp_len N" (--pair: two such lines, led by "A " and "B ", the runs interleaved). Exit 2 usage, 3 system
 * error, 4 no counter, 5 the program failed, 6 an unequal pair. */
#define _GNU_SOURCE
#include <elf.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/perf_event.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

/* The descriptor the child executes the program through: AT_EXECFN is "/dev/fd/" plus this number. */
#define EXEC_FD 9

struct prog {
    const char *path;
    char env0[4096];
    char *envp[2];
    size_t libpath_len, interp_len;
    long long *ins, *flt;
};

/* The length of PROG's PT_INTERP path, 0 when it has none; -1 when PROG is not a readable 64-bit ELF file. */
static long interp_len(const char *path) {
    int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) return -1;
    Elf64_Ehdr eh;
    long len = -1;
    if (pread(fd, &eh, sizeof eh, 0) == (ssize_t)sizeof eh && memcmp(eh.e_ident, ELFMAG, SELFMAG) == 0 &&
        eh.e_ident[EI_CLASS] == ELFCLASS64 && eh.e_phentsize == sizeof(Elf64_Phdr)) {
        len = 0;
        for (unsigned i = 0; i < eh.e_phnum; i++) {
            Elf64_Phdr ph;
            if (pread(fd, &ph, sizeof ph, (off_t)(eh.e_phoff + (Elf64_Off)i * sizeof ph)) != (ssize_t)sizeof ph) {
                len = -1;
                break;
            }
            if (ph.p_type == PT_INTERP) {
                char buf[4096];
                if (ph.p_filesz == 0 || ph.p_filesz > sizeof buf ||
                    pread(fd, buf, ph.p_filesz, (off_t)ph.p_offset) != (ssize_t)ph.p_filesz) {
                    len = -1;
                    break;
                }
                len = (long)strnlen(buf, ph.p_filesz);
                break;
            }
        }
    }
    close(fd);
    return len;
}

static int setup(struct prog *p, const char *libpath, const char *path, int runs) {
    p->path = path;
    p->libpath_len = strlen(libpath);
    if (snprintf(p->env0, sizeof p->env0, "LD_LIBRARY_PATH=%s", libpath) >= (int)sizeof p->env0) {
        fprintf(stderr, "execcount: LIBPATH longer than %zu bytes\n", sizeof p->env0 - 17);
        return 2;
    }
    p->envp[0] = p->env0;
    p->envp[1] = NULL;
    long il = interp_len(path);
    if (il < 0) {
        fprintf(stderr, "execcount: %s: not a readable 64-bit ELF file\n", path);
        return 2;
    }
    p->interp_len = (size_t)il;
    p->ins = calloc((size_t)runs, sizeof *p->ins);
    p->flt = calloc((size_t)runs, sizeof *p->flt);
    return p->ins && p->flt ? 0 : 3;
}

static int open_counter(pid_t pid, unsigned type, unsigned long long config) {
    struct perf_event_attr a;
    memset(&a, 0, sizeof a);
    a.size = sizeof a;
    a.type = type;
    a.config = config;
    a.disabled = 1;
    a.enable_on_exec = 1;
    a.exclude_kernel = 1;
    a.exclude_hv = 1;
    return (int)syscall(SYS_perf_event_open, &a, pid, -1, -1, 0UL);
}

/* One counted run of P, stored at index R. */
static int run_once(struct prog *p, int r) {
    static char *const args[] = {"prog", NULL};
    int go[2];
    if (pipe(go)) return 3;
    pid_t pid = fork();
    if (pid < 0) return 3;
    if (pid == 0) {
        char c;
        close(go[1]);
        int fd = open(p->path, O_RDONLY);
        if (fd < 0 || (fd != EXEC_FD && dup3(fd, EXEC_FD, O_CLOEXEC) != EXEC_FD)) _exit(122);
        if (fd != EXEC_FD) close(fd);
        else if (fcntl(fd, F_SETFD, FD_CLOEXEC) != 0) _exit(122);
        if (read(go[0], &c, 1) != 1) _exit(120);
        syscall(SYS_execveat, EXEC_FD, "", args, p->envp, AT_EMPTY_PATH);
        _exit(121);
    }
    close(go[0]);
    int fi = open_counter(pid, PERF_TYPE_HARDWARE, PERF_COUNT_HW_INSTRUCTIONS);
    int ff = open_counter(pid, PERF_TYPE_SOFTWARE, PERF_COUNT_SW_PAGE_FAULTS);
    if (fi < 0 || ff < 0) {
        fprintf(stderr, "execcount: perf_event_open: %s\n", strerror(errno));
        return 4;
    }
    if (write(go[1], "x", 1) != 1) return 3;
    close(go[1]);
    int st;
    if (waitpid(pid, &st, 0) != pid) return 3;
    if (!WIFEXITED(st) || WEXITSTATUS(st) != 0) {
        fprintf(stderr, "execcount: %s: status %#x\n", p->path, (unsigned)st);
        return 5;
    }
    if (read(fi, &p->ins[r], sizeof p->ins[r]) != (ssize_t)sizeof p->ins[r] ||
        read(ff, &p->flt[r], sizeof p->flt[r]) != (ssize_t)sizeof p->flt[r])
        return 4;
    close(fi);
    close(ff);
    return 0;
}

static int cmp(const void *x, const void *y) {
    long long a = *(const long long *)x, b = *(const long long *)y;
    return (a > b) - (a < b);
}

static void report(const char *lead, struct prog *p, int runs) {
    qsort(p->ins, (size_t)runs, sizeof *p->ins, cmp);
    qsort(p->flt, (size_t)runs, sizeof *p->flt, cmp);
    printf("%sinstr_median %lld instr_min %lld instr_max %lld faults_median %lld faults_min %lld faults_max %lld "
           "libpath_len %zu interp_len %zu\n",
           lead, p->ins[runs / 2], p->ins[0], p->ins[runs - 1], p->flt[runs / 2], p->flt[0], p->flt[runs - 1],
           p->libpath_len, p->interp_len);
}

static int parse_runs(const char *s) {
    int runs = atoi(s);
    return runs >= 1 && runs <= 10000 ? runs : -1;
}

int main(int argc, char **argv) {
    static struct prog a, b;
    int pair = argc == 7 && strcmp(argv[1], "--pair") == 0;
    if (!pair && argc != 4) {
        fprintf(stderr, "usage: execcount LIBPATH RUNS PROG\n"
                        "       execcount --pair RUNS LIBPATH_A PROG_A LIBPATH_B PROG_B\n");
        return 2;
    }
    int runs = parse_runs(argv[2]);
    if (runs < 0) return 2;
    int rc = pair ? setup(&a, argv[3], argv[4], runs) : setup(&a, argv[1], argv[3], runs);
    if (rc) return rc;
    if (pair) {
        if ((rc = setup(&b, argv[5], argv[6], runs))) return rc;
        if (a.libpath_len != b.libpath_len) {
            fprintf(stderr, "execcount: refused: the LD_LIBRARY_PATH lengths differ (%zu and %zu bytes); the loader's "
                            "work grows with them, so give both sides paths of equal length\n",
                    a.libpath_len, b.libpath_len);
            return 6;
        }
        if (a.interp_len != b.interp_len) {
            fprintf(stderr, "execcount: refused: the PT_INTERP lengths differ (%zu and %zu bytes); link both programs "
                            "with interpreter paths of equal length\n",
                    a.interp_len, b.interp_len);
            return 6;
        }
    }
    for (int r = 0; r < runs; r++) {
        if ((rc = run_once(&a, r))) return rc;
        if (pair && (rc = run_once(&b, r))) return rc;
    }
    report(pair ? "A " : "", &a, runs);
    if (pair) report("B ", &b, runs);
    return 0;
}
