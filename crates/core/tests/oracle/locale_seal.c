/* The mappings of the locale files setlocale loaded from LOCPATH: whether mprotect and munmap
   can change them. Prints whether the kernel has mseal (unless run with the argument "quiet",
   which makes no call of its own, or "filter", which first installs a seccomp filter that kills
   the process at an mseal call, as a sandboxed program does, or "late", which loads LC_CTYPE,
   prints the kernel line, installs that filter and then loads the other categories), then one
   line per mapping of a file under LOCPATH:
   "<mprotect result> <munmap result>", each "ok" or the error number. The locale is switched to
   "C" before the first munmap, so nothing reads the unmapped files. */
#define _GNU_SOURCE
#include <errno.h>
#include <linux/audit.h>
#include <linux/filter.h>
#include <linux/seccomp.h>
#include <locale.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/prctl.h>
#include <sys/syscall.h>
#include <unistd.h>

#define MAX_RANGES 64

static const char *result(int rc, int err) {
    static char buf[MAX_RANGES * 2][16];
    static int next;
    if (rc == 0)
        return "ok";
    if (err == EPERM)
        return "EPERM";
    char *b = buf[next++ % (MAX_RANGES * 2)];
    snprintf(b, sizeof buf[0], "errno%d", err);
    return b;
}

/* Every call is allowed except mseal (462), which kills the process. */
static int kill_mseal(void) {
    struct sock_filter f[] = {
        BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, arch)),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, AUDIT_ARCH_X86_64, 1, 0),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW),
        BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, nr)),
        BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, 462, 0, 1),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_KILL_PROCESS),
        BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW),
    };
    struct sock_fprog prog = { .len = sizeof f / sizeof f[0], .filter = f };
    return prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) || prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &prog);
}

int main(int argc, char **argv) {
    int quiet = argc >= 2 && (strcmp(argv[1], "quiet") == 0 || strcmp(argv[1], "filter") == 0);
    if (argc >= 2 && strcmp(argv[1], "filter") == 0 && kill_mseal() != 0) {
        puts("seccomp filter not installed");
        return 1;
    }
    /* /proc/self/maps names the files by their resolved path. */
    char *dir = getenv("LOCPATH") ? realpath(getenv("LOCPATH"), NULL) : NULL;
    int late = argc >= 2 && strcmp(argv[1], "late") == 0;
    if (late && (!dir || !setlocale(LC_CTYPE, ""))) {
        puts("setlocale failed");
        return 1;
    }
    if (!quiet) {
        long r = syscall(462, 0L, 0L, 0L);
        printf("mseal %s\n", r == 0 ? "available" : errno == ENOSYS ? "absent" : "refused");
    }
    if (late && kill_mseal() != 0) {
        puts("seccomp filter not installed");
        return 1;
    }
    if (!dir || !setlocale(LC_ALL, "")) {
        puts("setlocale failed");
        return 1;
    }
    unsigned long lo[MAX_RANGES], hi[MAX_RANGES];
    int n = 0;
    FILE *maps = fopen("/proc/self/maps", "r");
    char line[4096];
    while (maps && n < MAX_RANGES && fgets(line, sizeof line, maps)) {
        char *path = strchr(line, '/');
        if (path && strncmp(path, dir, strlen(dir)) == 0 && sscanf(line, "%lx-%lx", &lo[n], &hi[n]) == 2)
            n++;
    }
    if (maps)
        fclose(maps);
    const char *prot[MAX_RANGES];
    for (int i = 0; i < n; i++) {
        int rc = mprotect((void *)lo[i], hi[i] - lo[i], PROT_READ);
        prot[i] = result(rc, errno);
    }
    setlocale(LC_ALL, "C");
    const char *unmap[MAX_RANGES];
    for (int i = 0; i < n; i++) {
        int rc = munmap((void *)lo[i], hi[i] - lo[i]);
        unmap[i] = result(rc, errno);
    }
    printf("mappings %d\n", n);
    for (int i = 0; i < n; i++)
        printf("%s %s\n", prot[i], unmap[i]);
    return 0;
}
