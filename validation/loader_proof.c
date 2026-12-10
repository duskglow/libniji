/* loader_proof (MEASURE-LOADER-PROOF): proves that a program would be started by the expected program interpreter
 * (libniji's ld.so), before any measurement of it is reported. LAB-ONLY: a measurement helper, not part of libniji.
 *
 *   loader_proof LDSO PROG [ARG...]
 *
 * Why: a dynamic measurement of "libniji" that in fact ran the host's loader reports the host C library's numbers
 * and nothing fails (PERF-GAPS-1210: an interpreter rewrite that did not happen). Checking PT_INTERP on disk proves
 * what the file asks for, not what the kernel started, and a run-time marker inside the measured process costs that
 * process instructions. So the proof is a separate, unmeasured start of the same program in the same environment:
 *
 *  1. the child asks to be traced and executes PROG with ARGs and this process's environment;
 *  2. after a successful execve the kernel stops the child before its first user instruction (ptrace(2): the
 *     post-exec SIGTRAP);
 *  3. AT_BASE in /proc/<pid>/auxv is where the kernel mapped the program interpreter (0: none, a static program);
 *  4. the GNU build id (ELF gABI note, NT_GNU_BUILD_ID) of the object mapped there, read from the child's memory,
 *     must equal LDSO's build id read from the file, and the child's instruction pointer must be that object's entry
 *     point (AT_BASE + e_entry): the next instruction the child would run is the expected loader's first one;
 *  5. the child is killed; it never runs, so PROG's arguments, output and side effects do not matter.
 *
 * The marker is the build id the linker wrote into libniji's ld.so, read from the mapping the kernel made: only that
 * file produces it, and neither the loader nor the program can change what the kernel mapped before step 2. The
 * measured runs are separate processes and pay nothing.
 *
 * Exit 0: proved (one line on stdout). 1: not proved (a FAIL line on stderr naming what was mapped instead, or that
 * PROG did not start). 2: usage, or LDSO has no build id. 3: a system error (fork, ptrace, /proc). */
#define _GNU_SOURCE
#include <elf.h>
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ptrace.h>
#include <sys/types.h>
#include <sys/user.h>
#include <sys/wait.h>
#include <unistd.h>

#define MAX_ID 64
#define MAX_PHNUM 64
#define MAX_NOTES 4096

/* Reads LEN bytes at ADDR of a file or a process's memory (both through pread on FD); 0 on success. */
static int rd(int fd, unsigned long long addr, void *buf, size_t len) {
    return pread(fd, buf, len, (off_t)addr) == (ssize_t)len ? 0 : -1;
}

/* The GNU build id of the ELF object behind FD into ID (at most MAX_ID bytes); returns its length, 0 when there is
 * none, -1 when FD does not hold a readable 64-bit ELF object. MAPPED: FD is a process's memory and the object's
 * first byte is at BASE (notes are found at BASE + p_vaddr); otherwise FD is the file (notes at p_offset). */
static int build_id(int fd, unsigned long long base, int mapped, unsigned char *id, Elf64_Addr *entry) {
    Elf64_Ehdr eh;
    if (rd(fd, base, &eh, sizeof eh) != 0 || memcmp(eh.e_ident, ELFMAG, SELFMAG) != 0 || eh.e_ident[EI_CLASS] != ELFCLASS64 ||
        eh.e_phentsize != sizeof(Elf64_Phdr) || eh.e_phnum > MAX_PHNUM)
        return -1;
    if (entry)
        *entry = eh.e_entry;
    for (unsigned i = 0; i < eh.e_phnum; i++) {
        Elf64_Phdr ph;
        if (rd(fd, base + eh.e_phoff + i * sizeof ph, &ph, sizeof ph) != 0)
            return -1;
        if (ph.p_type != PT_NOTE || ph.p_filesz > MAX_NOTES)
            continue;
        unsigned char n[MAX_NOTES];
        if (rd(fd, base + (mapped ? ph.p_vaddr : ph.p_offset), n, ph.p_filesz) != 0)
            return -1;
        size_t at = 0;
        while (at + sizeof(Elf64_Nhdr) <= ph.p_filesz) {
            Elf64_Nhdr nh;
            memcpy(&nh, n + at, sizeof nh);
            size_t name = at + sizeof nh, desc = name + ((nh.n_namesz + 3u) & ~3u), next = desc + ((nh.n_descsz + 3u) & ~3u);
            if (next > ph.p_filesz || desc + nh.n_descsz > ph.p_filesz)
                break;
            if (nh.n_type == NT_GNU_BUILD_ID && nh.n_namesz == 4 && memcmp(n + name, "GNU", 4) == 0 && nh.n_descsz > 0 &&
                nh.n_descsz <= MAX_ID) {
                memcpy(id, n + desc, nh.n_descsz);
                return (int)nh.n_descsz;
            }
            at = next;
        }
    }
    return 0;
}

static void hex(const unsigned char *id, int n, char *out) {
    for (int i = 0; i < n; i++)
        sprintf(out + 2 * i, "%02x", id[i]);
    out[2 * (n > 0 ? n : 0)] = 0;
}

/* The path of the mapping of process PID that starts at ADDR (for the messages), or "?". */
static void mapping_name(pid_t pid, unsigned long long addr, char *out, size_t len) {
    char p[64], line[4352];
    snprintf(out, len, "?");
    snprintf(p, sizeof p, "/proc/%d/maps", (int)pid);
    FILE *f = fopen(p, "r");
    if (!f)
        return;
    while (fgets(line, sizeof line, f)) {
        unsigned long long lo;
        int off = 0;
        if (sscanf(line, "%llx-%*x %*s %*s %*s %*s %n", &lo, &off) >= 1 && lo == addr && off > 0) {
            line[strcspn(line, "\n")] = 0;
            snprintf(out, len, "%s", line + off);
            break;
        }
    }
    fclose(f);
}

int main(int argc, char **argv) {
    if (argc < 3) {
        fprintf(stderr, "usage: loader_proof LDSO PROG [ARG...]\n");
        return 2;
    }
    const char *ldso = argv[1], *prog = argv[2];
    unsigned char want[MAX_ID], got[MAX_ID];
    char want_hex[2 * MAX_ID + 1], got_hex[2 * MAX_ID + 1], name[4096];
    int fd = open(ldso, O_RDONLY | O_CLOEXEC);
    int wn = fd < 0 ? -1 : build_id(fd, 0, 0, want, NULL);
    if (fd >= 0)
        close(fd);
    if (wn <= 0) {
        fprintf(stderr, "loader_proof: %s: %s\n", ldso, fd < 0 ? strerror(errno) : wn < 0 ? "not a 64-bit ELF object" : "has no GNU build id (nothing to prove the loader by)");
        return 2;
    }
    hex(want, wn, want_hex);
    pid_t pid = fork();
    if (pid < 0) {
        perror("loader_proof: fork");
        return 3;
    }
    if (pid == 0) {
        if (ptrace(PTRACE_TRACEME, 0, NULL, NULL) != 0)
            _exit(126);
        execv(prog, argv + 2);
        _exit(127);
    }
    int st;
    if (waitpid(pid, &st, 0) != pid) {
        perror("loader_proof: waitpid");
        return 3;
    }
    if (!WIFSTOPPED(st) || WSTOPSIG(st) != SIGTRAP) {
        fprintf(stderr, "loader_proof: FAIL: %s did not start (%s %d): nothing to measure\n", prog,
                WIFEXITED(st) ? "exit status" : "signal", WIFEXITED(st) ? WEXITSTATUS(st) : WIFSIGNALED(st) ? WTERMSIG(st) : WSTOPSIG(st));
        if (WIFSTOPPED(st))
            kill(pid, SIGKILL), waitpid(pid, &st, 0);
        return 1;
    }
    int rc = 3;
    char p[64];
    unsigned long long base = 0, av[2];
    snprintf(p, sizeof p, "/proc/%d/auxv", (int)pid);
    int afd = open(p, O_RDONLY | O_CLOEXEC);
    for (off_t at = 0; afd >= 0 && pread(afd, av, sizeof av, at) == (ssize_t)sizeof av && av[0] != AT_NULL; at += sizeof av)
        if (av[0] == AT_BASE)
            base = av[1];
    if (afd < 0) {
        fprintf(stderr, "loader_proof: %s: %s\n", p, strerror(errno));
        goto out;
    }
    close(afd);
    rc = 1;
    if (base == 0) {
        fprintf(stderr, "loader_proof: FAIL: %s has no program interpreter (AT_BASE 0: a static program), not libniji's loader %s\n", prog, ldso);
        goto out;
    }
    snprintf(p, sizeof p, "/proc/%d/mem", (int)pid);
    int mfd = open(p, O_RDONLY | O_CLOEXEC);
    if (mfd < 0) {
        fprintf(stderr, "loader_proof: %s: %s\n", p, strerror(errno));
        rc = 3;
        goto out;
    }
    Elf64_Addr entry = 0;
    int gn = build_id(mfd, base, 1, got, &entry);
    close(mfd);
    hex(got, gn > 0 ? gn : 0, got_hex);
    mapping_name(pid, base, name, sizeof name);
    if (gn != wn || memcmp(got, want, (size_t)wn) != 0) {
        fprintf(stderr, "loader_proof: FAIL: %s is started by %s (build id %s), not libniji's loader %s (build id %s): a measurement would not be libniji's\n",
                prog, name, gn > 0 ? got_hex : gn == 0 ? "none" : "unreadable", ldso, want_hex);
        goto out;
    }
    struct user_regs_struct regs;
    if (ptrace(PTRACE_GETREGS, pid, NULL, &regs) != 0) {
        perror("loader_proof: PTRACE_GETREGS");
        rc = 3;
        goto out;
    }
    if (regs.rip != base + entry) {
        fprintf(stderr, "loader_proof: FAIL: %s: the next instruction is at %#llx, not the loader's entry %#llx\n", prog,
                (unsigned long long)regs.rip, base + entry);
        goto out;
    }
    printf("loader_proof: %s: started by libniji's loader %s (build id %s, mapped at %#llx from %s)\n", prog, ldso, want_hex, base, name);
    rc = 0;
out:
    kill(pid, SIGKILL);
    waitpid(pid, &st, 0);
    return rc;
}
