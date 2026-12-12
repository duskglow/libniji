/* LAYOUT-DYN-TRACE: the tool probe of the dynamic trace (tools/hottext/ldso_trace.sh), the shape of
 * `ls <dir>` (no spec clause: a layout input, not a test). A dynamic program of this build, run by this
 * build's interpreter; trace_gdb.py records which libc.so.6 functions it runs, and the build groups the
 * ones no static probe runs into libc.so.6's hot text (libc.a's layout does not read this trace).
 * Locale from the environment, an exit handler that closes stdout, the directory's names read, sorted
 * in the locale's collation, each one's status read and its name written with its size. */
#include <dirent.h>
#include <locale.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

/* The link is -nostdlib (no crtbegin.o): the handle libc_nonshared.a's atexit passes is defined here. */
void *__dso_handle __attribute__((visibility("hidden"))) = &__dso_handle;

static void close_stdout(void)
{
    if (fclose(stdout) != 0)
        _exit(2);
}

static int by_name(const void *a, const void *b)
{
    return strcoll(*(char *const *)a, *(char *const *)b);
}

int main(int argc, char **argv)
{
    setlocale(LC_ALL, "");
    atexit(close_stdout);
    const char *cols = getenv("COLUMNS");
    int width = cols != NULL ? atoi(cols) : isatty(STDOUT_FILENO) ? 80 : 0;
    const char *dir = argc > 1 ? argv[1] : ".";
    DIR *d = opendir(dir);
    if (d == NULL)
        return 2;
    char **names = NULL;
    size_t n = 0, cap = 0;
    struct dirent *e;
    while ((e = readdir(d)) != NULL) {
        if (e->d_name[0] == '.')
            continue;
        if (n == cap) {
            cap = cap ? 2 * cap : 4;
            char **grown = realloc(names, cap * sizeof *names);
            if (grown == NULL)
                return 2;
            names = grown;
        }
        if ((names[n++] = strdup(e->d_name)) == NULL)
            return 2;
    }
    closedir(d);
    qsort(names, n, sizeof *names, by_name);
    /* `<dir>/<name>` from the working directory, as ls names them (the tracer reads every path as
     * absolute or relative to `/`, so the probe passes no directory descriptor). */
    char path[4096];
    for (size_t i = 0; i < n; i++) {
        struct stat st;
        if ((size_t)snprintf(path, sizeof path, "%s/%s", dir, names[i]) >= sizeof path)
            return 2;
        if (lstat(path, &st) != 0)
            return 2;
        printf("%c %8lld %s\n", S_ISDIR(st.st_mode) ? 'd' : '-', (long long)st.st_size, names[i]);
        free(names[i]);
    }
    free(names);
    return width < 0;
}
