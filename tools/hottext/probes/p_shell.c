/* Hot-text probe: the first calls of a shell's start after setlocale (bash --version in en_US.UTF-8): an
 * integer-only snprintf, the time of day, the effective user id and the terminal name of stdin. No other probe
 * runs snprintf without a float conversion, so its integer path otherwise sits wherever link order leaves it.
 * regen.sh traces it in en_US. */
#include <locale.h>
#include <stdio.h>
#include <sys/time.h>
#include <unistd.h>

/* Through volatile pointers: a call with constant arguments may be folded at -O2 and never reach the trace. */
static int (*volatile snprintf_fn)(char *, size_t, const char *, ...) = snprintf;
static int (*volatile gettimeofday_fn)(struct timeval *, void *) = gettimeofday;

int main(void)
{
    char b[32];
    volatile int v = 5;
    struct timeval tv;
    setlocale(LC_ALL, "");
    int n = snprintf_fn(b, sizeof b, "%d.%d", v, v + 1);
    int t = gettimeofday_fn(&tv, NULL);
    uid_t u = geteuid();
    const char *tty = ttyname(0);
    return n == 3 && t == 0 && u != (uid_t)-1 && (tty == NULL || tty[0] == '/') ? 0 : 1;
}
