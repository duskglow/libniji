/* Hot-text probe, tier tool (D-X.1005): the start of a shell or a small tool (`bash --version`, `ls --version`,
 * `sed --version` in en_US.UTF-8): setlocale, a long option parsed, the heap grown past its first region by
 * many small blocks and a doubling buffer, a stream opened, its descriptor read and closed, a file system's
 * status, an integer-only snprintf, the time of day, the effective user id and the terminal name of stdin.
 * No other probe runs this text, so it would otherwise sit in the cold tail in member order, where any size
 * change moves it. regen.sh traces it in en_US after p_loc, ahead of the extra tier. */
#include <getopt.h>
#include <locale.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/statfs.h>
#include <sys/time.h>
#include <unistd.h>

/* Through volatile pointers: a call with constant arguments may be folded at -O2 and never reach the trace. */
static int (*volatile snprintf_fn)(char *, size_t, const char *, ...) = snprintf;
static int (*volatile gettimeofday_fn)(struct timeval *, void *) = gettimeofday;
static FILE *(*volatile fopen_fn)(const char *, const char *) = fopen;
static int (*volatile statfs_fn)(const char *, struct statfs *) = statfs;

enum { BLOCKS = 256, BLOCK = 4000 };

int main(int argc, char **argv)
{
    static const struct option opts[] = {
        {"version", no_argument, NULL, 'V'}, {"help", no_argument, NULL, 'h'}, {NULL, 0, NULL, 0}};
    char *args[] = {argc > 0 ? argv[0] : "p_shell", "--version", NULL};
    int version = 0, c;
    setlocale(LC_ALL, "");
    while ((c = getopt_long(2, args, "Vh", opts, NULL)) != -1)
        version |= c == 'V';
    /* About 1 MiB in blocks under any mmap threshold, and a buffer doubled to 64 KiB. */
    static void *blocks[BLOCKS];
    for (int i = 0; i < BLOCKS; i++)
        if ((blocks[i] = malloc(BLOCK + (size_t)i)) == NULL)
            return 2;
    char *buf = NULL;
    for (size_t n = 64; n <= 65536; n *= 2) {
        char *nb = realloc(buf, n);
        if (nb == NULL)
            return 2;
        buf = nb;
        buf[n - 1] = 0;
    }
    FILE *f = fopen_fn("/dev/null", "r");
    if (f == NULL || fileno(f) < 0 || getc(f) != EOF || fclose(f) != 0)
        return 3;
    struct statfs sf;
    int s = statfs_fn("/proc/self", &sf);
    char b[32];
    volatile int v = 5;
    struct timeval tv;
    int n = snprintf_fn(b, sizeof b, "%d.%d", v, v + 1);
    int t = gettimeofday_fn(&tv, NULL);
    uid_t u = geteuid();
    const char *tty = ttyname(0);
    for (int i = 0; i < BLOCKS; i++)
        free(blocks[i]);
    free(buf);
    return version && s == 0 && n == 3 && t == 0 && u != (uid_t)-1 && (tty == NULL || tty[0] == '/') ? 0 : 1;
}
