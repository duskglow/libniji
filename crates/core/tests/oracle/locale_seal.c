/* The mappings of the locale files setlocale loaded from LOCPATH: whether mprotect and munmap
   can change them. Prints whether the kernel has mseal (unless run with the argument "quiet",
   which makes no call of its own), then one line per mapping of a file under LOCPATH:
   "<mprotect result> <munmap result>", each "ok" or the error number. The locale is switched to
   "C" before the first munmap, so nothing reads the unmapped files. */
#define _GNU_SOURCE
#include <errno.h>
#include <locale.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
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

int main(int argc, char **argv) {
    /* /proc/self/maps names the files by their resolved path. */
    char *dir = getenv("LOCPATH") ? realpath(getenv("LOCPATH"), NULL) : NULL;
    if (!dir || !setlocale(LC_ALL, "")) {
        puts("setlocale failed");
        return 1;
    }
    if (argc < 2 || strcmp(argv[1], "quiet") != 0) {
        long r = syscall(462, 0L, 0L, 0L);
        printf("mseal %s\n", r == 0 ? "available" : errno == ENOSYS ? "absent" : "refused");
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
