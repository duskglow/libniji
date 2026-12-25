/* Spec §3.1 malloc/calloc/realloc/free fast paths in a libniji-started process (DEBUG clear):
 * verifies calloc zeroing across small/mid/large/zero/overflow sizes, realloc(NULL, n),
 * in-place and moving realloc from full bitmap words, and slab-hint collisions across all
 * small size classes. */
#define _GNU_SOURCE
#include <errno.h>
#include <malloc.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define CHECK(clause, cond) do { if (!(cond)) return __LINE__; } while (0)

extern void *__libc_calloc(size_t, size_t);
extern void *__libc_realloc(void *, size_t);

static void *(*volatile malloc_fn)(size_t) = malloc;
static void *(*volatile calloc_fn)(size_t, size_t) = calloc;
static void *(*volatile realloc_fn)(void *, size_t) = realloc;
static void (*volatile free_fn)(void *) = free;

static int all_zero(const unsigned char *p, size_t n)
{
    for (size_t i = 0; i < n; i++)
        if (p[i] != 0)
            return 0;
    return 1;
}

int main(void)
{
    /* 1. calloc fast path (1..=128), zero-rest (0, >128), large, and overflow. */
    const size_t csizes[] = {1, 7, 15, 16, 17, 32, 48, 64, 65, 127, 128, 129, 200, 256, 257, 1024, 4096, 70000};
    for (size_t i = 0; i < sizeof(csizes) / sizeof(csizes[0]); i++) {
        size_t n = csizes[i];
        unsigned char *p = malloc_fn(n);
        CHECK("s3_1_c_1", p != NULL);
        memset(p, 0xA5, n);
        free_fn(p);
        unsigned char *z = calloc_fn(1, n);
        CHECK("s3_1_c_2", z != NULL && all_zero(z, n));
        memset(z, 0x5A, n);
        free_fn(z);
        unsigned char *z2 = __libc_calloc(1, n);
        CHECK("s3_1_c_2", z2 != NULL && all_zero(z2, n));
        free_fn(z2);
    }
    void *z0a = calloc_fn(0, 64);
    void *z0b = calloc_fn(64, 0);
    CHECK("s3_1_c_2", z0a != NULL && z0b != NULL && z0a != z0b);
    free_fn(z0a);
    free_fn(z0b);
    errno = 0;
    CHECK("s3_1_c_2", calloc_fn((SIZE_MAX / 2) + 1, 2) == NULL && errno == ENOMEM);

    /* calloc when the class's hint word (64 blocks) is full: takes calloc_general -> alloc_group. */
    void *full64[64];
    for (int i = 0; i < 64; i++) {
        full64[i] = malloc_fn(64);
        CHECK("s3_1_c_1", full64[i] != NULL);
        memset(full64[i], 0xEE, 64);
    }
    unsigned char *c65 = calloc_fn(1, 64);
    CHECK("s3_1_c_2", c65 != NULL && all_zero(c65, 64));
    free_fn(c65);
    for (int i = 0; i < 64; i++)
        free_fn(full64[i]);

    /* 2. realloc(NULL, n) and __libc_realloc(NULL, n) fast path and error path. */
    const size_t rsizes[] = {0, 16, 24, 64, 256, 1024, 4096, 70000};
    for (size_t i = 0; i < sizeof(rsizes) / sizeof(rsizes[0]); i++) {
        size_t n = rsizes[i];
        unsigned char *p = realloc_fn(NULL, n);
        CHECK("s3_1_c_3_1", p != NULL && ((uintptr_t)p & 15) == 0);
        if (n > 0)
            p[n - 1] = 0x77;
        free_fn(p);
        unsigned char *q = __libc_realloc(NULL, n);
        CHECK("s3_1_c_3_1", q != NULL && ((uintptr_t)q & 15) == 0);
        free_fn(q);
    }
    errno = 0;
    CHECK("s3_1_c_3_1", realloc_fn(NULL, SIZE_MAX) == NULL && errno == ENOMEM);

    /* 3. realloc within usable size and moving out of a full bitmap word. */
    unsigned char *u = malloc_fn(17);
    CHECK("s3_1_c_1", u != NULL);
    memset(u, 0x33, 17);
    unsigned char *u2 = realloc_fn(u, 24);
    CHECK("s3_1_c_3_2", u2 == u && u2[0] == 0x33 && u2[16] == 0x33);
    u2[23] = 0x44;
    free_fn(u2);

    void *w32[64];
    for (int i = 0; i < 64; i++) {
        w32[i] = malloc_fn(24);
        CHECK("s3_1_c_1", w32[i] != NULL);
        memset(w32[i], (int)(0x10 + i), 24);
    }
    unsigned char *moved = realloc_fn(w32[0], 200);
    CHECK("s3_1_c_3_2", moved != NULL && moved != w32[0]);
    for (int j = 0; j < 24; j++)
        CHECK("s3_1_c_3_2", moved[j] == 0x10);
    void *reused = malloc_fn(24);
    CHECK("s3_1_c_1", reused == w32[0]);
    free_fn(moved);
    free_fn(reused);
    for (int i = 1; i < 64; i++)
        free_fn(w32[i]);

    /* 4. >32 distinct small classes live at once (exercises C_SLABS collisions + free_seg refresh). */
    const size_t many[] = {
        16, 32, 48, 64, 80, 96, 112, 128,
        144, 160, 176, 192, 208, 224, 240, 256,
        288, 320, 352, 384, 416, 448, 480, 512,
        576, 640, 704, 768, 832, 896, 960, 1024,
        1280, 1536, 1792, 2048, 2560, 3072, 3584, 4096
    };
    const size_t nmany = sizeof(many) / sizeof(many[0]);
    void *ptrs[40];
    for (size_t i = 0; i < nmany; i++) {
        ptrs[i] = malloc_fn(many[i]);
        CHECK("s3_1_c_1", ptrs[i] != NULL && malloc_usable_size(ptrs[i]) == many[i]);
        memset(ptrs[i], (int)(i + 1), many[i]);
    }
    for (size_t i = 0; i < nmany; i++) {
        free_fn(ptrs[i]);
        void *again = malloc_fn(many[i]);
        CHECK("s3_1_c_1", again == ptrs[i]);
        free_fn(again);
    }
    return 0;
}
