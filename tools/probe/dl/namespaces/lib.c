/* lib.c - DL-22 probe object for dlmopen (see probe.c). One source, variants by -D:
 *   (none)  a library with a global counter and accessors of its own C library's state;
 *   TLS     adds a TLS variable;
 *   GDEF    defines gdef() (a definer for RTLD_GLOBAL within a namespace);
 *   GUSE    calls gdef() (undefined here; must come from the namespace's global scope).
 * Public interfaces only. */
#define _GNU_SOURCE
#include <dlfcn.h>
#include <errno.h>
#include <locale.h>
#include <malloc.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

extern char **environ;
extern char __libc_single_threaded;

int counter;
int bump(void) { return ++counter; }
int *counter_addr(void) { return &counter; }
int nsonly_sym(void) { return 1; }

#ifdef TLS
__thread int tlsvar = 7;
int *tls_addr(void) { return &tlsvar; }
#endif
#ifdef GDEF
int gdef(void) { return 42; }
#endif
#ifdef GUSE
int gdef(void);
int guse(void) { return gdef(); }
#endif

void *ns_environ(void) { return environ; }
const char *ns_getenv(const char *n) { return getenv(n); }
int ns_setenv(const char *n, const char *v) { return setenv(n, v, 1); }
void ns_errno_set(int v) { errno = v; }
int ns_errno_get(void) { return errno; }
size_t ns_inuse(void) { struct mallinfo2 m = mallinfo2(); return m.uordblks; }
void *ns_malloc(size_t n) { return malloc(n); }
void ns_free(void *p) { free(p); }
int ns_puts(const char *s) { return fputs(s, stdout); }
int ns_flush(void) { return fflush(stdout); }
void *ns_stdout(void) { return stdout; }
const char *ns_setlocale(int c, const char *l) { return setlocale(c, l); }
int ns_single(void) { return __libc_single_threaded; }
pid_t ns_getpid(void) { return getpid(); }
void *ns_self(void) { return (void *)pthread_self(); }
const char *ns_progname(void) { return program_invocation_short_name; }
void *ns_dlsym_default(const char *n) { return dlsym(RTLD_DEFAULT, n); }
void *ns_dlopen_null(void) { return dlopen(NULL, RTLD_NOW); }
void *ns_dlopen(const char *p) { return dlopen(p, RTLD_NOW); }
void *ns_dlopen_mode(const char *p, int m) { return dlopen(p, m); }
void *ns_dlmopen_base(const char *p) { return dlmopen(LM_ID_BASE, p, RTLD_NOW); }
const char *ns_dlerror(void) { return dlerror(); }
void *ns_printf_addr(void) { return (void *)&printf; }
int ns_call(int (*f)(void)) { volatile int r = f(); return r + 1; }

static void *thr(void *a) { return (char *)a + 1; }
int ns_thread(void) {
    pthread_t t;
    void *r = 0;
    if (pthread_create(&t, 0, thr, (void *)41)) return -1;
    if (pthread_join(t, &r)) return -2;
    return (int)(long)r;
}

static void ns_at(void) { static const char m[] = "ns atexit\n"; if (write(1, m, sizeof m - 1) < 0) return; }
static int loud;
void ns_atexit_reg(void) { loud = 1; atexit(ns_at); }
__attribute__((destructor)) static void fini(void) {
    static const char m[] = "ns dtor\n";
    if (!loud) return;
    if (write(1, m, sizeof m - 1) < 0) return;
}
