/* A plain C program (no unwinder, no frame with unwind work) whose threads exit and are cancelled,
 * then load a library with dlopen and exit and are cancelled through its frames (spec §22.1
 * s22_1_c_2, §22.3 s22_3_c_4; D-22.23, D-22.36): built by forced_unwind_products.rs. The library
 * (argv[1], opened RTLD_NOW and RTLD_GLOBAL when argv[2] is "global", else RTLD_LOCAL) is
 * forced_unwind_lib.c built with -fexceptions or forced_unwind_lib.cc; its lib_exit(add, cancel)
 * holds a frame with unwind work ('a': the cleanup attribute's function, or a destructor) and
 * exits or waits to be cancelled inside it. Each line gives the order the cleanups ran in ('1',
 * '2': this program's pthread_cleanup_push handlers; 'a' the library's) and the thread's result.
 * With argv[2] "glob" nothing is loaded: the thread exits inside a call-out of glob instead (its
 * GLOB_ALTDIRFUNC opendir function). Every line is flushed as it is written: a process that
 * aborts keeps the lines before it. */
#define _GNU_SOURCE
#include <dirent.h>
#include <dlfcn.h>
#include <glob.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static char seq[32];
static int nseq;
static void add(char c) { if (nseq < 31) seq[nseq++] = c; }
static void handler(void *a) { add(*(char *)a); }

typedef void (*lib_exit_fn)(void (*)(char), int);
static lib_exit_fn lib_exit;

static void *plain(void *arg)
{
    char c = '1';
    pthread_cleanup_push(handler, &c);
    if (arg)
        pause();
    else
        pthread_exit((void *)9);
    pthread_cleanup_pop(0);
    return 0;
}

static void *through_lib(void *arg)
{
    char c = '2';
    pthread_cleanup_push(handler, &c);
    lib_exit(add, arg != 0);
    pthread_cleanup_pop(0);
    return 0;
}

static void *exit_in_opendir(const char *name)
{
    (void)name;
    pthread_exit((void *)5);
}
static struct dirent *read_nothing(void *dir) { (void)dir; return 0; }
static void close_nothing(void *dir) { (void)dir; }

static void *in_glob(void *arg)
{
    char c = '2';
    glob_t g;
    (void)arg;
    memset(&g, 0, sizeof g);
    g.gl_opendir = exit_in_opendir;
    g.gl_readdir = read_nothing;
    g.gl_closedir = close_nothing;
    g.gl_stat = stat;
    g.gl_lstat = lstat;
    pthread_cleanup_push(handler, &c);
    glob("/*", GLOB_ALTDIRFUNC, 0, &g);
    pthread_cleanup_pop(0);
    return 0;
}

static void run(const char *what, void *(*fn)(void *), int cancel)
{
    pthread_t t;
    void *r = 0;
    nseq = 0;
    memset(seq, 0, sizeof seq);
    if (pthread_create(&t, 0, fn, cancel ? (void *)1 : 0) != 0) {
        printf("%s: pthread_create failed\n", what);
        fflush(stdout);
        return;
    }
    if (cancel)
        pthread_cancel(t);
    pthread_join(t, &r);
    printf("%s: order=%s result=%ld\n", what, seq, (long)r);
    fflush(stdout);
}

int main(int argc, char **argv)
{
    if (argc < 3)
        return 2;
    run("before-exit", plain, 0);
    run("before-cancel", plain, 1);
    if (strcmp(argv[2], "glob") == 0) {
        run("glob-exit", in_glob, 0);
        return 0;
    }
    void *h = dlopen(argv[1], RTLD_NOW | (strcmp(argv[2], "global") == 0 ? RTLD_GLOBAL : RTLD_LOCAL));
    if (!h) {
        printf("dlopen: %s\n", dlerror());
        return 1;
    }
    lib_exit = (lib_exit_fn)dlsym(h, "lib_exit");
    if (!lib_exit)
        return 1;
    run("after-exit", through_lib, 0);
    run("after-cancel", through_lib, 1);
    /* The plain thread again, with the library loaded: its stack has no frame with unwind work. */
    run("plain-again", plain, 0);
    return 0;
}
