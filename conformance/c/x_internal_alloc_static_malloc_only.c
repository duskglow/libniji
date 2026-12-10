/* STATIC-MALLOC-REALLOC-KEY (ruling #7583, owner #10296; no spec clause beyond the GNU C Library
 * manual's "Replacing malloc", whose minimum set a replacement provides is malloc, free, calloc and
 * realloc): a static program's route for the library's own allocations is decided by its link,
 * keyed on `realloc` (D-X.220). This program defines `malloc` alone, an incomplete set: it still
 * links and runs, the memory the library hands the caller comes from the program's `malloc`
 * (strdup, asprintf), and the library's own allocations stay in the library: opendir, closedir,
 * qsort of 200,000 ints and setlocale make no call to it (x_internal_alloc_static: a program that
 * defines the whole set, realloc included, gets them). The program never passes a block of its
 * own to the library's free.
 * Each failed check prints FAIL and the line; the exit status is the number of failures. */
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <locale.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int failures;
#define CHECK(c) ((c) ? (void)0 : (void)(dprintf(2, "FAIL line %d: %s\n", __LINE__, #c), failures++))

static _Alignas(4096) char heap[1 << 20];
static size_t top;
/* volatile: the library's declarations may tell the compiler it never calls back into this file. */
static volatile unsigned long calls;

static int ours(const void *p) { return (const char *)p >= heap && (const char *)p < heap + sizeof heap; }
void *malloc(size_t n)
{
    calls++;
    size_t m = (n + 15) & ~(size_t)15;
    if (m > sizeof heap - top) {
        errno = ENOMEM;
        return NULL;
    }
    void *p = heap + top;
    top += m;
    return p;
}

static int cmp(const void *a, const void *b) { int x = *(const int *)a, y = *(const int *)b; return (x > y) - (x < y); }
static int v[200000];

int main(void)
{
    /* The caller's memory: the program's malloc (never freed here: the program has no free). */
    char *s = strdup("hello");
    CHECK(s && ours(s) && strcmp(s, "hello") == 0);
    char *a = NULL;
    CHECK(asprintf(&a, "%d-%s", 42, "x") == 4 && ours(a) && strcmp(a, "42-x") == 0);
    /* The library's own allocations: not routed. */
    unsigned long before = calls;
    DIR *d = opendir("/");
    CHECK(d != NULL && readdir(d) != NULL);
    if (d)
        closedir(d);
    for (int i = 0; i < 200000; i++)
        v[i] = (i * 7919) % 200000;
    qsort(v, 200000, sizeof v[0], cmp);
    CHECK(v[0] == 0 && v[199999] == 199999);
    CHECK(setlocale(LC_ALL, "C.UTF-8") != NULL);
    CHECK(setlocale(LC_ALL, "C") != NULL);
    CHECK(calls == before);
    return failures;
}
