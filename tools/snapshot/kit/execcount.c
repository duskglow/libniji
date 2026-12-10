/* execcount: the snapshot kit's start-up counter (copy it into the kit's startup/ directory; COUNT-ENV-LENGTH).
 * User-mode instructions and page faults of a program from exec to exit, counted with perf_event_open
 * (enable_on_exec, user mode only) on a forked child that waits on a pipe until the counters are open.
 *
 *   execcount [--loader LDSO] LIBPATH RUNS PROG
 *   execcount --pair RUNS [--loader-a LDSO_A] [--loader-b LDSO_B] LIBPATH_A PROG_A LIBPATH_B PROG_B
 *
 * --loader (SNAPSHOT-KIT-LOADER-PROOF): before any counted run, prove that LDSO is the program interpreter the kernel
 * starts PROG with. A libniji row whose program in fact runs the host's loader counts the host C library and nothing
 * fails (PERF-GAPS-1210: an interpreter rewrite that did not happen). The proof is one extra, uncounted start of PROG
 * made exactly as the counted runs make it (the same descriptor, execveat, argv and environment) under
 * PTRACE_TRACEME: the kernel stops the child after the exec, before its first user instruction; the object mapped at
 * AT_BASE must carry LDSO's GNU build id (read from the child's memory, which neither loader nor program can change
 * before that stop), and the next instruction must be that object's entry. Then the child is killed. The counted
 * runs are separate processes: the proof costs them nothing and the stdout lines are unchanged. The verdict goes to
 * stderr: "execcount: loader proved: ..." or "execcount: refused: ..." (exit 7, nothing counted). It is the check of
 * validation/loader_proof.c (MEASURE-LOADER-PROOF), repeated here because the kit copies this file alone.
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
 * error, 4 no counter, 5 the program failed, 6 an unequal pair, 7 not started by the --loader LDSO (or LDSO has no
 * build id). */
#define _GNU_SOURCE
#include <elf.h>
#include <errno.h>
#include <fcntl.h>
#include <linux/perf_event.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <signal.h>
#include <sys/ptrace.h>
#include <sys/syscall.h>
#include <sys/user.h>
#include <sys/wait.h>
#include <unistd.h>

/* The descriptor the child executes the program through: AT_EXECFN is "/dev/fd/" plus this number. */
#define EXEC_FD 9

struct prog {
    const char *path;
    const char *loader; /* --loader: the interpreter PROG must be started by, or NULL */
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

/* The child's side of a start of P: PROG on descriptor EXEC_FD, then (GO >= 0) one byte read from GO, then execveat
 * with argv {"prog"} and P's environment. Counted runs and the --loader proof start P through this one path. */
static void exec_prog(struct prog *p, int go) {
    static char *const args[] = {"prog", NULL};
    char c;
    int fd = open(p->path, O_RDONLY);
    if (fd < 0 || (fd != EXEC_FD && dup3(fd, EXEC_FD, O_CLOEXEC) != EXEC_FD)) _exit(122);
    if (fd != EXEC_FD) close(fd);
    else if (fcntl(fd, F_SETFD, FD_CLOEXEC) != 0) _exit(122);
    if (go >= 0 && read(go, &c, 1) != 1) _exit(120);
    syscall(SYS_execveat, EXEC_FD, "", args, p->envp, AT_EMPTY_PATH);
    _exit(121);
}

#define MAX_ID 64
#define MAX_PHNUM 64
#define MAX_NOTES 4096

static int rd(int fd, unsigned long long at, void *buf, size_t len) {
    return pread(fd, buf, len, (off_t)at) == (ssize_t)len ? 0 : -1;
}

/* The GNU build id (ELF gABI note NT_GNU_BUILD_ID) of the 64-bit ELF object behind FD into ID: its length, 0 when it
 * has none, -1 when unreadable. MAPPED: FD is a process's memory with the object at BASE (notes at BASE + p_vaddr);
 * otherwise FD is the file (notes at p_offset). ENTRY, when given, receives e_entry. */
static int build_id(int fd, unsigned long long base, int mapped, unsigned char *id, Elf64_Addr *entry) {
    Elf64_Ehdr eh;
    if (rd(fd, base, &eh, sizeof eh) != 0 || memcmp(eh.e_ident, ELFMAG, SELFMAG) != 0 ||
        eh.e_ident[EI_CLASS] != ELFCLASS64 || eh.e_phentsize != sizeof(Elf64_Phdr) || eh.e_phnum > MAX_PHNUM)
        return -1;
    if (entry) *entry = eh.e_entry;
    for (unsigned i = 0; i < eh.e_phnum; i++) {
        Elf64_Phdr ph;
        if (rd(fd, base + eh.e_phoff + i * sizeof ph, &ph, sizeof ph) != 0) return -1;
        if (ph.p_type != PT_NOTE || ph.p_filesz > MAX_NOTES) continue;
        unsigned char n[MAX_NOTES];
        if (rd(fd, base + (mapped ? ph.p_vaddr : ph.p_offset), n, ph.p_filesz) != 0) return -1;
        size_t at = 0;
        while (at + sizeof(Elf64_Nhdr) <= ph.p_filesz) {
            Elf64_Nhdr nh;
            memcpy(&nh, n + at, sizeof nh);
            size_t name = at + sizeof nh, desc = name + ((nh.n_namesz + 3u) & ~3u);
            size_t next = desc + ((nh.n_descsz + 3u) & ~3u);
            if (next > ph.p_filesz || desc + nh.n_descsz > ph.p_filesz) break;
            if (nh.n_type == NT_GNU_BUILD_ID && nh.n_namesz == 4 && memcmp(n + name, "GNU", 4) == 0 &&
                nh.n_descsz > 0 && nh.n_descsz <= MAX_ID) {
                memcpy(id, n + desc, nh.n_descsz);
                return (int)nh.n_descsz;
            }
            at = next;
        }
    }
    return 0;
}

static void hex(const unsigned char *id, int n, char *out) {
    for (int i = 0; i < n; i++) sprintf(out + 2 * i, "%02x", id[i]);
    out[2 * (n > 0 ? n : 0)] = 0;
}

/* --loader: one uncounted, traced start of P, stopped after its exec. 0 when the object the kernel mapped as P's
 * interpreter carries P->loader's build id and the child is about to run that object's entry; else 7 (3: system). */
static int prove_loader(struct prog *p) {
    unsigned char want[MAX_ID], got[MAX_ID];
    char want_hex[2 * MAX_ID + 1], got_hex[2 * MAX_ID + 1];
    int fd = open(p->loader, O_RDONLY | O_CLOEXEC);
    int wn = fd < 0 ? -1 : build_id(fd, 0, 0, want, NULL);
    if (fd >= 0) close(fd);
    if (wn <= 0) {
        fprintf(stderr, "execcount: refused: --loader %s: %s: nothing counted\n", p->loader,
                fd < 0 ? strerror(errno) : wn < 0 ? "not a 64-bit ELF object" : "has no GNU build id to prove it by");
        return 7;
    }
    hex(want, wn, want_hex);
    pid_t pid = fork();
    if (pid < 0) return 3;
    if (pid == 0) {
        if (ptrace(PTRACE_TRACEME, 0, NULL, NULL) != 0) _exit(126);
        exec_prog(p, -1);
    }
    int st, rc = 7;
    if (waitpid(pid, &st, 0) != pid) return 3;
    if (!WIFSTOPPED(st) || WSTOPSIG(st) != SIGTRAP) {
        fprintf(stderr, "execcount: refused: %s did not start (status %#x): nothing counted\n", p->path, (unsigned)st);
        if (WIFSTOPPED(st)) kill(pid, SIGKILL), waitpid(pid, &st, 0);
        return 7;
    }
    char path[64];
    unsigned long long base = 0, av[2];
    snprintf(path, sizeof path, "/proc/%d/auxv", (int)pid);
    int afd = open(path, O_RDONLY | O_CLOEXEC);
    if (afd < 0) {
        rc = 3;
        goto out;
    }
    for (off_t at = 0; pread(afd, av, sizeof av, at) == (ssize_t)sizeof av && av[0] != AT_NULL; at += sizeof av)
        if (av[0] == AT_BASE) base = av[1];
    close(afd);
    if (base == 0) {
        fprintf(stderr, "execcount: refused: %s has no program interpreter (AT_BASE 0), not %s: nothing counted\n",
                p->path, p->loader);
        goto out;
    }
    snprintf(path, sizeof path, "/proc/%d/mem", (int)pid);
    int mfd = open(path, O_RDONLY | O_CLOEXEC);
    if (mfd < 0) {
        rc = 3;
        goto out;
    }
    Elf64_Addr entry = 0;
    int gn = build_id(mfd, base, 1, got, &entry);
    close(mfd);
    hex(got, gn, got_hex);
    if (gn != wn || memcmp(got, want, (size_t)wn) != 0) {
        fprintf(stderr, "execcount: refused: %s is started by the object at %#llx (build id %s), not %s (build id %s): "
                        "nothing counted\n",
                p->path, base, gn > 0 ? got_hex : gn == 0 ? "none" : "unreadable", p->loader, want_hex);
        goto out;
    }
    struct user_regs_struct regs;
    if (ptrace(PTRACE_GETREGS, pid, NULL, &regs) != 0) {
        rc = 3;
        goto out;
    }
    if (regs.rip != base + entry) {
        fprintf(stderr, "execcount: refused: %s: the next instruction is at %#llx, not %s's entry %#llx\n", p->path,
                (unsigned long long)regs.rip, p->loader, base + entry);
        goto out;
    }
    fprintf(stderr, "execcount: loader proved: %s is started by %s (build id %s)\n", p->path, p->loader, want_hex);
    rc = 0;
out:
    kill(pid, SIGKILL);
    waitpid(pid, &st, 0);
    return rc;
}

/* One counted run of P, stored at index R. */
static int run_once(struct prog *p, int r) {
    int go[2];
    if (pipe(go)) return 3;
    pid_t pid = fork();
    if (pid < 0) return 3;
    if (pid == 0) {
        close(go[1]);
        exec_prog(p, go[0]);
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
    const char *la = NULL, *lb = NULL;
    int pair = argc >= 2 && strcmp(argv[1], "--pair") == 0;
    int i = pair ? 3 : 1; /* the options: first in the single form, after "--pair RUNS"; each takes one argument */
    for (; i + 1 < argc; i += 2) {
        if (!pair && strcmp(argv[i], "--loader") == 0) la = argv[i + 1];
        else if (pair && strcmp(argv[i], "--loader-a") == 0) la = argv[i + 1];
        else if (pair && strcmp(argv[i], "--loader-b") == 0) lb = argv[i + 1];
        else break;
    }
    if (pair ? argc < 3 || argc - i != 4 : argc - i != 3) {
        fprintf(stderr, "usage: execcount [--loader LDSO] LIBPATH RUNS PROG\n"
                        "       execcount --pair RUNS [--loader-a LDSO] [--loader-b LDSO] LIBPATH_A PROG_A LIBPATH_B "
                        "PROG_B\n");
        return 2;
    }
    int runs = parse_runs(pair ? argv[2] : argv[i + 1]);
    if (runs < 0) return 2;
    int rc = pair ? setup(&a, argv[i], argv[i + 1], runs) : setup(&a, argv[i], argv[i + 2], runs);
    if (rc) return rc;
    a.loader = la;
    if (pair) {
        if ((rc = setup(&b, argv[i + 2], argv[i + 3], runs))) return rc;
        b.loader = lb;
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
    if (a.loader && (rc = prove_loader(&a))) return rc;
    if (pair && b.loader && (rc = prove_loader(&b))) return rc;
    for (int r = 0; r < runs; r++) {
        if ((rc = run_once(&a, r))) return rc;
        if (pair && (rc = run_once(&b, r))) return rc;
    }
    report(pair ? "A " : "", &a, runs);
    if (pair) report("B ", &b, runs);
    return 0;
}
