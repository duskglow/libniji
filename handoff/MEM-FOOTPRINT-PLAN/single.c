/* What free gives back, one shape at a time: private dirty before, while held and after free.
 * usage: single <shape> <size> <count>
 *   one:   <count> blocks of <size>, all freed
 *   pin:   the same, but one more block allocated last stays live (pins the top)
 *   first: the same, but the first block stays live */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static long pd(void) {
    FILE *f = fopen("/proc/self/smaps_rollup", "r");
    char line[256]; long v = -1;
    while (f && fgets(line, sizeof line, f)) if (!strncmp(line, "Private_Dirty:", 14)) { v = atol(line + 14); break; }
    if (f) fclose(f);
    return v;
}
int main(int argc, char **argv) {
    if (argc < 4) return 2;
    const char *shape = argv[1]; size_t size = strtoul(argv[2], 0, 0); int n = atoi(argv[3]);
    void **p = calloc(n + 1, sizeof *p);
    free(malloc(1));
    long base = pd();
    for (int i = 0; i < n; i++) { p[i] = malloc(size); memset(p[i], 1, size); }
    void *pin = 0;
    if (!strcmp(shape, "pin")) { pin = malloc(64); memset(pin, 1, 64); }
    long held = pd();
    for (int i = (!strcmp(shape, "first") ? 1 : 0); i < n; i++) free(p[i]);
    long after = pd();
    printf("%-5s size %8zu x %5d  held +%6ld kB  after free +%6ld kB  (kept %3ld%%)\n", shape, size, n,
           held - base, after - base, held > base ? 100 * (after - base) / (held - base) : 0);
    return pin == (void *)1;
}
