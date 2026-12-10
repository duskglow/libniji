/* D-3.33 (no spec clause: a libniji tunable): niji.malloc.keep_empty_slabs in GLIBC_TUNABLES
 * reaches the heap at process start. With 0 kept, freeing about 8 MiB of small blocks gives
 * their pages back to the kernel, apart from the slab the thread still allocates from (256 KiB,
 * 64 pages). The default (4 kept) would leave at least 4 slabs (256 pages) resident, so the
 * bound of 128 pages tells the two apart. */
/* RUN-ENV: GLIBC_TUNABLES=niji.malloc.keep_empty_slabs=0 */
#define _DEFAULT_SOURCE
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>

#define CHECK(clause, cond) do { if (!(cond)) return __LINE__; } while (0)

enum { N = 3000, SIZE = 2800 };

static int cmp(const void *a, const void *b)
{
    uintptr_t x = *(const uintptr_t *)a, y = *(const uintptr_t *)b;
    return (x > y) - (x < y);
}

int main(void)
{
    static char *blocks[N];
    static uintptr_t pages[2 * N];
    uintptr_t page = (uintptr_t)sysconf(_SC_PAGESIZE);
    size_t n = 0;
    for (int i = 0; i < N; i++) {
        blocks[i] = malloc(SIZE);
        CHECK("D-3.33", blocks[i] != NULL);
        memset(blocks[i], 0x5a, SIZE);
        /* the pages holding the block's first and last byte */
        pages[n++] = (uintptr_t)blocks[i] & ~(page - 1);
        pages[n++] = ((uintptr_t)blocks[i] + SIZE - 1) & ~(page - 1);
    }
    for (int i = 0; i < N; i++)
        free(blocks[i]);
    qsort(pages, n, sizeof pages[0], cmp);
    size_t distinct = 0, resident = 0;
    for (size_t i = 0; i < n; i++) {
        if (i > 0 && pages[i] == pages[i - 1])
            continue;
        distinct++;
        unsigned char v = 0;
        CHECK("D-3.33", mincore((void *)pages[i], page, &v) == 0);
        resident += v & 1;
    }
    CHECK("D-3.33", distinct >= 2000); /* about 8 MiB of pages were written */
    CHECK("D-3.33", resident <= 128);
    return 0;
}
