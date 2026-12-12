/* TRUSTED-FILES-DESIGN cost probe: one variant per run, N calls, so that
 * `perf stat -e instructions:u,instructions:k` over runs gives per-call counts.
 * Usage: cost <variant> <file> <n>
 * Variants: base (open+close only), lseek, fstat, statx, verity (FS_IOC_MEASURE_VERITY),
 * mmap (mmap+munmap of the whole file), mseal (mmap+mseal, never unmapped). */
#define _GNU_SOURCE
#include <fcntl.h>
#include <linux/fsverity.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <unistd.h>

#ifndef SYS_mseal
#define SYS_mseal 462
#endif

int main(int argc, char **argv) {
    if (argc != 4) return 2;
    const char *v = argv[1];
    long n = atol(argv[3]);
    long fails = 0;
    int fd = open(argv[2], O_RDONLY | O_CLOEXEC);
    if (fd < 0) { perror("open"); return 1; }
    struct stat st;
    fstat(fd, &st);
    size_t len = (size_t)st.st_size;
    struct { struct fsverity_digest d; unsigned char buf[64]; } dg;
    for (long i = 0; i < n; i++) {
        if (!strcmp(v, "lseek")) {
            if (lseek(fd, 0, SEEK_END) < 0) fails++;
        } else if (!strcmp(v, "fstat")) {
            if (fstat(fd, &st)) fails++;
        } else if (!strcmp(v, "statx")) {
            struct statx sx;
            if (statx(fd, "", AT_EMPTY_PATH, STATX_BASIC_STATS, &sx)) fails++;
        } else if (!strcmp(v, "verity")) {
            dg.d.digest_size = 64;
            if (ioctl(fd, FS_IOC_MEASURE_VERITY, &dg)) fails++;
        } else if (!strcmp(v, "mmap")) {
            void *p = mmap(0, len, PROT_READ, MAP_PRIVATE, fd, 0);
            if (p == MAP_FAILED) fails++; else munmap(p, len);
        } else if (!strcmp(v, "mseal")) {
            void *p = mmap(0, len, PROT_READ, MAP_PRIVATE, fd, 0);
            if (p == MAP_FAILED || syscall(SYS_mseal, p, (len + 4095) & ~4095UL, 0)) fails++;
        }
    }
    struct statx sx;
    statx(fd, "", AT_EMPTY_PATH, STATX_BASIC_STATS, &sx);
    fprintf(stderr, "%s %s n=%ld fails=%ld size=%zu uid=%u mode=%o verity_supported=%d verity=%d\n", v, argv[2], n, fails, len,
            sx.stx_uid, sx.stx_mode & 07777, !!(sx.stx_attributes_mask & STATX_ATTR_VERITY), !!(sx.stx_attributes & STATX_ATTR_VERITY));
    return 0;
}
