/* Spec §3.3 mtrace/muntrace (D-3.5 as decided in phase 13): with MALLOC_TRACE naming a file,
 * mtrace creates it (0666 less the umask) and logs every allocation and release of the malloc
 * family until muntrace; without MALLOC_TRACE it does nothing. errno is left alone. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <mcheck.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#define CHECK(clause, cond) do { if (!(cond)) { unlink(path); return __LINE__; } } while (0)

static char path[512];
static char text[8192];

static int count(const char *needle)
{
    int n = 0;
    for (const char *s = text; (s = strstr(s, needle)) != NULL; s++)
        n++;
    return n;
}

int main(int argc, char **argv)
{
    (void)argc;
    const char *dir = getenv("TMPDIR");
    snprintf(path, sizeof path, "%s/niji-mtrace-%d", dir && *dir ? dir : "/tmp", (int)getpid());
    unlink(path);

    /* Without MALLOC_TRACE: nothing. */
    unsetenv("MALLOC_TRACE");
    errno = EINTR;
    mtrace();
    free(malloc(5));
    muntrace();
    CHECK("s3_3_c_3", errno == EINTR);

    setenv("MALLOC_TRACE", path, 1);
    mode_t um = umask(022);
    errno = EINTR;
    mtrace();
    CHECK("s3_3_c_3", errno == EINTR);
    void *volatile a = malloc(10);
    void *volatile b = calloc(4, 8);
    a = realloc(a, 100);
    void *volatile c = malloc(20);
    free(b);
    free(c);
    free(NULL);
    muntrace();
    void *volatile after = malloc(3);
    free(after);
    free(a);
    umask(um);

    struct stat st;
    CHECK("s3_3_c_3", stat(path, &st) == 0 && (st.st_mode & 0777) == 0644);
    int fd = open(path, O_RDONLY);
    CHECK("s3_3_c_3", fd >= 0);
    ssize_t n = read(fd, text, sizeof text - 1);
    close(fd);
    CHECK("s3_3_c_3", n > 0);
    text[n] = 0;
    CHECK("s3_3_c_3", strncmp(text, "= Start\n", 8) == 0);
    CHECK("s3_3_c_3", n >= 6 && strcmp(text + n - 6, "= End\n") == 0);
    /* malloc(10), calloc(4, 8), realloc (< and >), malloc(20), free(b), free(c);
     * nothing for free(NULL), nothing after muntrace. */
    CHECK("s3_3_c_3", count(" + 0x") == 3 && count(" 0xa\n") == 1 && count(" 0x14\n") == 1 && count(" 0x20\n") == 1);
    CHECK("s3_3_c_3", count(" < 0x") == 1 && count(" > 0x") == 1 && count(" 0x64\n") == 1);
    CHECK("s3_3_c_3", count(" - 0x") == 2 && count("\n@ ") == 7);

    /* Each traced line attributes the call to `<prog>:[0x<offset>]` in the executable,
     * with distinct offsets across the 6 call sites and matching offsets for realloc < and >. */
    const char *prog = argv[0];
    size_t prog_len = strlen(prog);
    unsigned long long offs[7];
    int got = 0;
    for (const char *line = text; line && *line; ) {
        const char *nl = strchr(line, '\n');
        if (strncmp(line, "@ ", 2) == 0) {
            CHECK("s3_3_c_3", got < 7);
            const char *p = line + 2;
            CHECK("s3_3_c_3", strncmp(p, prog, prog_len) == 0 && strncmp(p + prog_len, ":[0x", 4) == 0);
            char *end = NULL;
            offs[got++] = strtoull(p + prog_len + 4, &end, 16);
            CHECK("s3_3_c_3", end > p + prog_len + 4 && end[0] == ']' && end[1] == ' ');
        }
        line = nl ? nl + 1 : NULL;
    }
    CHECK("s3_3_c_3", got == 7 && offs[2] == offs[3]);
    unsigned long long sites[6] = { offs[0], offs[1], offs[2], offs[4], offs[5], offs[6] };
    for (int i = 0; i < 6; i++)
        for (int j = i + 1; j < 6; j++)
            CHECK("s3_3_c_3", sites[i] != sites[j]);
    unlink(path);
    return 0;
}
