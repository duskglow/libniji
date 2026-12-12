/* A thread that calls pthread_exit, or acts on its own cancellation, inside each call-out of glob
 * (spec §14.8, §22.1 s22_1_c_2, §22.3 s22_3_c_4; D-14.6, D-22.36): built by
 * forced_unwind_products.rs. The GLOB_ALTDIRFUNC functions describe a small tree of their own
 * (no file system): "." holds xa and xb (type unknown, so glob asks gl_stat whether they are
 * directories), xa holds ya and yb, and xb cannot be opened (EACCES, reported to errfunc). The
 * patterns "x*" with GLOB_MARK, "x*" + "/y*" and "x*" + "/lit" reach gl_stat, gl_opendir and
 * gl_readdir, and gl_lstat. "kernel-errfunc" globs argv[1]/ * (argv[1] holds an unreadable
 * directory) without GLOB_ALTDIRFUNC, so errfunc runs between the kernel's directory reads.
 * Each line names the call-out and the action, then the order the thread's cleanup handlers ran
 * in, the thread's result, the heap bytes in use (mallinfo2) and the open descriptors after the
 * join less before the thread: 0 when the exit released what glob held. Built with
 * -DCOUNT_MALLOC the program replaces malloc (the manual's "Replacing malloc") and counts the
 * blocks the C library still holds instead. Every line is flushed as it is written: a process
 * that aborts keeps the lines before it. */
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <glob.h>
#include <malloc.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#ifdef COUNT_MALLOC
extern void *__libc_malloc(size_t);
extern void *__libc_calloc(size_t, size_t);
extern void *__libc_realloc(void *, size_t);
extern void __libc_free(void *);
static long live;
void *malloc(size_t n) { void *p = __libc_malloc(n); if (p) __atomic_add_fetch(&live, 1, __ATOMIC_RELAXED); return p; }
void *calloc(size_t a, size_t b) { void *p = __libc_calloc(a, b); if (p) __atomic_add_fetch(&live, 1, __ATOMIC_RELAXED); return p; }
void *realloc(void *o, size_t n)
{
    void *p = __libc_realloc(o, n);
    if (p && !o) __atomic_add_fetch(&live, 1, __ATOMIC_RELAXED);
    if (!p && o && n == 0) __atomic_sub_fetch(&live, 1, __ATOMIC_RELAXED);
    return p;
}
void free(void *p) { if (p) __atomic_sub_fetch(&live, 1, __ATOMIC_RELAXED); __libc_free(p); }
static long in_use(void) { return __atomic_load_n(&live, __ATOMIC_RELAXED); }
#else
static long in_use(void) { return (long)mallinfo2().uordblks; }
#endif

static int open_fds(void)
{
    int n = 0;
    DIR *d = opendir("/proc/self/fd");
    if (!d)
        return -1;
    while (readdir(d))
        n++;
    closedir(d);
    return n;
}

static char seq[32];
static int nseq;
static void handler(void *a) { if (nseq < 31) seq[nseq++] = *(char *)a; }

enum { NONE, AT_OPENDIR, AT_READDIR, AT_STAT, AT_LSTAT, AT_ERRFUNC };
static int where, cancel_it;

/* The chosen call-out ends the thread here. */
static void act(int at)
{
    if (at != where)
        return;
    if (cancel_it) {
        pthread_cancel(pthread_self());
        pthread_testcancel();
    }
    pthread_exit((void *)5);
}

struct fake { const char *names[3]; int pos; struct dirent ent; };
static struct fake top = { { "xa", "xb", 0 }, 0, { 0 } };
static struct fake sub = { { "ya", "yb", 0 }, 0, { 0 } };

static void trace(const char *what, const char *arg) { if (getenv("GLOB_TRACE")) fprintf(stderr, "%s(%s)\n", what, arg); }

static void *fake_opendir(const char *name)
{
    trace("opendir", name);
    if (strncmp(name, "./", 2) == 0)
        name += 2;
    if (strcmp(name, ".") == 0 || name[0] == 0) {
        top.pos = 0;
        return &top;
    }
    if (strcmp(name, "xa") == 0) {
        act(AT_OPENDIR);
        sub.pos = 0;
        return &sub;
    }
    errno = strcmp(name, "xb") == 0 ? EACCES : ENOENT;
    return 0;
}

static struct dirent *fake_readdir(void *h)
{
    trace("readdir", h == &top ? "top" : "sub");
    struct fake *f = h;
    if (f == &sub && f->pos == 1)
        act(AT_READDIR);
    const char *n = f->names[f->pos];
    if (!n)
        return 0;
    f->pos++;
    memset(&f->ent, 0, sizeof f->ent);
    f->ent.d_ino = 1;
    f->ent.d_type = f == &top ? DT_UNKNOWN : DT_REG;
    strcpy(f->ent.d_name, n);
    return &f->ent;
}

static void fake_closedir(void *h) { (void)h; }

static int fake_mode(const char *path, struct stat *st, int at)
{
    trace(at == AT_STAT ? "stat" : "lstat", path);
    if (strncmp(path, "./", 2) == 0)
        path += 2;
    memset(st, 0, sizeof *st);
    const char *slash = strrchr(path, '/');
    const char *last = slash ? slash + 1 : path;
    if (strcmp(path, "xa") == 0 || strcmp(path, "xb") == 0 || strcmp(path, ".") == 0) {
        act(at);
        st->st_mode = S_IFDIR | 0755;
        return 0;
    }
    if (strcmp(last, "lit") == 0 && strncmp(path, "xa/", 3) == 0) {
        act(at);
        st->st_mode = S_IFREG | 0644;
        return 0;
    }
    errno = ENOENT;
    return -1;
}
static int fake_stat(const char *p, struct stat *st) { return fake_mode(p, st, AT_STAT); }
static int fake_lstat(const char *p, struct stat *st) { return fake_mode(p, st, AT_LSTAT); }

static int on_error(const char *path, int err)
{
    trace("errfunc", path);
    (void)path;
    (void)err;
    act(AT_ERRFUNC);
    return 0;
}

static const char *pattern;
static int extra;

static void *in_glob(void *arg)
{
    char c = '2';
    glob_t g;
    int r;
    memset(&g, 0, sizeof g);
    g.gl_opendir = fake_opendir;
    g.gl_readdir = (struct dirent *(*)(void *))fake_readdir;
    g.gl_closedir = fake_closedir;
    g.gl_stat = (int (*)(const char *, struct stat *))fake_stat;
    g.gl_lstat = (int (*)(const char *, struct stat *))fake_lstat;
    pthread_cleanup_push(handler, &c);
    int alt = arg == 0;
    r = glob(pattern, (alt ? GLOB_ALTDIRFUNC : 0) | extra, on_error, &g);
    globfree(&g);
    pthread_cleanup_pop(0);
    return (void *)(long)(r == 0 ? 0 : 100 + r);
}

/* "records-exit" (D-22.39): the thread body's cleanup buffer ('2') is older than an old-style
 * record ('1', the exported _pthread_cleanup_push, declared here under a name of its own with a
 * four-word buffer) that a frame nearer the exit registers: the exit runs the newer one first,
 * order=12, with or without an unwinder. A 16 KiB frame lies between the two: an exit that ran
 * the buffer first would still find the record's words intact and print order=21. */
extern void record_push(void *buf, void (*fn)(void *), void *arg) __asm__("_pthread_cleanup_push");
static __attribute__((noinline)) void record_then_exit(volatile char *pad)
{
    static char c = '1';
    void *buf[4];
    pad[0] = 1;
    record_push(buf, handler, &c);
    pthread_exit((void *)5);
}

static __attribute__((noinline)) void spaced(void)
{
    volatile char pad[16384];
    record_then_exit(pad);
}

static void *in_records(void *arg)
{
    char c = '2';
    (void)arg;
    pthread_cleanup_push(handler, &c);
    spaced();
    pthread_cleanup_pop(0);
    return 0;
}

static void run(const char *what, int at, int cancel, const char *pat, int flags, int kernel)
{
    pthread_t t;
    void *r = 0;
    where = at;
    cancel_it = cancel;
    pattern = pat;
    extra = flags;
    nseq = 0;
    memset(seq, 0, sizeof seq);
    long heap = in_use();
    int fds = open_fds();
    if (pthread_create(&t, 0, at < 0 ? in_records : in_glob, kernel ? (void *)1 : 0) != 0) {
        printf("%s: pthread_create failed\n", what);
        fflush(stdout);
        return;
    }
    pthread_join(t, &r);
    printf("%s: order=%s result=%ld heap=%+ld fds=%+d\n", what, seq, (long)r, in_use() - heap, open_fds() - fds);
    fflush(stdout);
}

int main(int argc, char **argv)
{
    char kpat[4096];
    /* Twice without an exit first: what the first glob and the first thread set up once (the
     * locale, a thread's own blocks) is in use before the lines below measure. */
    run("warm-up", NONE, 0, "x*/y*", 0, 0);
    run("returns", NONE, 0, "x*/y*", 0, 0);
    run("records-exit", -1, 0, "", 0, 0);
    static const char *const action[] = { "exit", "cancel" };
    for (int a = 0; a < 2; a++) {
        char name[64];
        snprintf(name, sizeof name, "stat-%s", action[a]);
        run(name, AT_STAT, a, "x*", GLOB_MARK, 0);
        snprintf(name, sizeof name, "opendir-%s", action[a]);
        run(name, AT_OPENDIR, a, "x*/y*", 0, 0);
        snprintf(name, sizeof name, "readdir-%s", action[a]);
        run(name, AT_READDIR, a, "x*/y*", 0, 0);
        snprintf(name, sizeof name, "lstat-%s", action[a]);
        run(name, AT_LSTAT, a, "x*/lit", 0, 0);
        snprintf(name, sizeof name, "errfunc-%s", action[a]);
        run(name, AT_ERRFUNC, a, "x*/y*", 0, 0);
        if (argc > 1) {
            snprintf(kpat, sizeof kpat, "%s/*/*", argv[1]);
            snprintf(name, sizeof name, "kernel-errfunc-%s", action[a]);
            run(name, AT_ERRFUNC, a, kpat, 0, 1);
        }
    }
    run("returns-again", NONE, 0, "x*/y*", 0, 0);
    return 0;
}
