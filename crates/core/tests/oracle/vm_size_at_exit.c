/* The process's address space at exit (HEAP-FIND-DEPTH-NEED-3, D-3.25): a shared object preloaded
 * into a program (the loader's --preload) whose destructor copies the "VmSize:" line of
 * /proc/self/status to file descriptor 3, which the caller opens (`find` closes its standard error
 * at exit, before destructors run). heap_meta_products takes it as the address space a walk
 * maps without a limit: the heap keeps its segments to the end, so at exit that is everything the
 * walk left mapped, without the over-mapping it used and returned on the way.
 * Freestanding (raw system calls, no headers, built with -nostdlib): it depends on no C library,
 * so it neither links against nor calls into the one under test. */

static long sys3(long n, long a, long b, long c) {
    long r;
    __asm__ volatile("syscall" : "=a"(r) : "a"(n), "D"(a), "S"(b), "d"(c) : "rcx", "r11", "memory");
    return r;
}

/* Writes "LocaleArchive: mapped" to descriptor 3 when a line of /proc/self/maps names the locale
 * archive: under a low limit its map is refused and the program runs in the C locale
 * (LOCALE-ADDRESS-SPACE-3), so a caller that measures a need in a locale can tell the two runs
 * apart. Read in chunks; the last bytes of a chunk are kept so a name split by a read is found. */
static void locale_archive_at_exit(void) {
    static char buf[4096 + 32];
    static const char path[] = "/proc/self/maps";
    static const char name[] = "/locale-archive";
    static const char line[] = "LocaleArchive: mapped\n";
    const long len = (long)(sizeof name - 1);
    long fd = sys3(2 /* open */, (long)path, 0 /* O_RDONLY */, 0);
    if (fd < 0)
        return;
    long kept = 0;
    int found = 0;
    while (!found) {
        long r = sys3(0 /* read */, fd, (long)(buf + kept), 4096);
        if (r <= 0)
            break;
        long n = kept + r;
        for (long i = 0; i + len <= n && !found; i++) {
            long k = 0;
            while (k < len && buf[i + k] == name[k])
                k++;
            found = k == len;
        }
        kept = n < len - 1 ? n : len - 1;
        for (long i = 0; i < kept; i++)
            buf[i] = buf[n - kept + i];
    }
    sys3(3 /* close */, fd, 0, 0);
    if (found)
        sys3(1 /* write */, 3, (long)line, (long)(sizeof line - 1));
}

__attribute__((destructor)) static void vm_size_at_exit(void) {
    static char buf[8192];
    static const char path[] = "/proc/self/status";
    static const char key[] = "\nVmSize:";
    long fd = sys3(2 /* open */, (long)path, 0 /* O_RDONLY */, 0);
    if (fd < 0)
        return;
    long n = 0;
    for (;;) {
        long r = sys3(0 /* read */, fd, (long)(buf + n), (long)(sizeof buf - 1) - n);
        if (r <= 0)
            break;
        n += r;
    }
    sys3(3 /* close */, fd, 0, 0);
    for (long i = 0; i + (long)(sizeof key - 1) <= n; i++) {
        long k = 0;
        while (k < (long)(sizeof key - 1) && buf[i + k] == key[k])
            k++;
        if (k < (long)(sizeof key - 1))
            continue;
        long end = i + 1;
        while (end < n && buf[end] != '\n')
            end++;
        if (end < n)
            end++;
        sys3(1 /* write */, 3, (long)(buf + i + 1), end - i - 1);
        break;
    }
    locale_archive_at_exit();
}
