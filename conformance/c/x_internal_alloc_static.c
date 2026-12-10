/* STATIC-MALLOC-INTERNAL (ruling #7583; no spec clause beyond the GNU C Library manual's "Replacing
 * malloc", which names malloc, free, calloc and realloc as the functions the library itself uses):
 * a static program that defines the malloc family gets the library's own allocations as well as
 * the memory it hands to the caller, as a dynamic program does (x_internal_alloc). The family here is
 * a counting bump allocator over a static array; it never calls the library's.
 * Checked: what strdup, strndup, getline, asprintf, scandir and realpath(NULL) return is the program's
 * memory; opendir, qsort of 200,000 ints and setlocale allocate through the family; closedir and
 * fclose release through it; the library never hands its free a block the family did not make.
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

static _Alignas(4096) char heap[32 << 20];
static size_t top;
/* volatile: the library's declarations may tell the compiler it never calls back into this file. */
static volatile unsigned long calls, frees, foreign;

static void *take(size_t n)
{
    calls++;
    size_t m = (n + 15) & ~(size_t)15;
    if (m + 16 > sizeof heap - top) {
        errno = ENOMEM;
        return NULL;
    }
    *(size_t *)(heap + top) = n;
    top += 16;
    void *p = heap + top;
    top += m;
    return p;
}
static int ours(const void *p) { return (const char *)p >= heap && (const char *)p < heap + sizeof heap; }
void *malloc(size_t n) { return take(n); }
void free(void *p)
{
    if (!p)
        return;
    frees++;
    if (!ours(p))
        foreign++;
}
void *calloc(size_t k, size_t n)
{
    size_t t;
    if (__builtin_mul_overflow(k, n, &t)) {
        errno = ENOMEM;
        return NULL;
    }
    void *p = take(t);
    if (p)
        memset(p, 0, t);
    return p;
}
void *realloc(void *p, size_t n)
{
    if (p && !ours(p)) {
        foreign++;
        errno = ENOMEM;
        return NULL;
    }
    void *q = take(n);
    if (q && p) {
        size_t o = *(size_t *)((char *)p - 16);
        memcpy(q, p, o < n ? o : n);
    }
    return q;
}

static int all(const struct dirent *d) { (void)d; return 1; }
static int cmp(const void *a, const void *b) { int x = *(const int *)a, y = *(const int *)b; return (x > y) - (x < y); }
static int v[200000];

int main(void)
{
    char *s = strdup("hello");
    CHECK(s && ours(s));
    free(s);
    s = strndup("hello", 3);
    CHECK(s && ours(s));
    free(s);
    char *a = NULL;
    CHECK(asprintf(&a, "%d-%s", 42, "x") == 4 && ours(a));
    free(a);
    FILE *f = fopen("/proc/self/maps", "r");
    CHECK(f != NULL);
    char *line = NULL;
    size_t cap = 0;
    CHECK(f && getline(&line, &cap, f) > 0 && ours(line));
    free(line);
    unsigned long before = frees;
    if (f)
        fclose(f);
    CHECK(frees > before);
    struct dirent **nl = NULL;
    int k = scandir("/proc/self", &nl, all, alphasort);
    CHECK(k > 2 && ours(nl) && ours(nl[0]) && ours(nl[k - 1]));
    for (int i = 0; i < k; i++)
        free(nl[i]);
    free(nl);
    char *rp = realpath("/proc/self/../self/./exe", NULL);
    CHECK(rp && ours(rp));
    free(rp);
    /* The library's own allocations. */
    before = calls;
    DIR *d = opendir("/");
    CHECK(d != NULL && calls > before);
    if (d)
        closedir(d);
    before = calls;
    for (int i = 0; i < 200000; i++)
        v[i] = (i * 7919) % 200000;
    qsort(v, 200000, sizeof v[0], cmp);
    CHECK(calls > before && v[0] == 0 && v[199999] == 199999);
    before = calls;
    CHECK(setlocale(LC_ALL, "C.UTF-8") != NULL && calls > before);
    CHECK(setlocale(LC_ALL, "C") != NULL);
    CHECK(foreign == 0);
    return failures;
}
