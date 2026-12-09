/* Profile target: libniji's general printf path (`%.2d`, not taken by the simple tier) and, for
 * contrast, `fscanf("%d")` and `swprintf(L"%d")`. argv[1]: 0 snprintf %.2d, 1 fscanf %d,
 * 2 swprintf %d, 3 sscanf %d. */
#define _GNU_SOURCE
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>

static int (*volatile snprintf_fn)(char *, size_t, const char *, ...) = snprintf;
static int (*volatile fscanf_fn)(FILE *, const char *, ...) = fscanf;
static int (*volatile swprintf_fn)(wchar_t *, size_t, const wchar_t *, ...) = swprintf;
static int (*volatile sscanf_fn)(const char *, const char *, ...) = sscanf;
static char numbers[600000];
volatile long sink;

int main(int argc, char **argv)
{
    int which = argc > 1 ? atoi(argv[1]) : 0;
    char buf[64];
    wchar_t wbuf[64];
    int v = 0;
    for (size_t k = 0; k + 7 < sizeof numbers; k += 6)
        memcpy(numbers + k, "12345\n", 6);
    FILE *m = fmemopen(numbers, strlen(numbers), "r");
    for (long i = 0; i < 2000000; i++) {
        if (which == 0)
            sink += snprintf_fn(buf, sizeof buf, "%.2d", (int)(i & 63));
        else if (which == 1) {
            if (fscanf_fn(m, "%d", &v) != 1)
                rewind(m);
            sink += v;
        } else if (which == 2)
            sink += swprintf_fn(wbuf, 64, L"%d", (int)i);
        else {
            sscanf_fn("12345", "%d", &v);
            sink += v;
        }
    }
    return 0;
}
