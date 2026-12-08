/* Spec §22.2 (pthread_getattr_np returns the actual attributes of a running thread, including its
 * stack bounds) and D-22.32: the stack a thread created with a default or explicit size reports.
 * - The size is the one the thread was created with (the default from RLIMIT_STACK, or the
 *   attribute's), rounded down to the TLS block's alignment (at least 64): the reference's values,
 *   probed black-box (stock static and dynamic agree). The program sets SB_TLS_SIZE and SB_TLS_ALIGN
 *   (this TLS block); with an alignment of 128, 3000000 reports 2999936, with 4 it reports 3000000.
 * - Every byte of the reported range can be written from inside the thread (each is rewritten with
 *   its own value: the range holds the thread's live frames), and the thread's frame lies in it.
 * - libniji only (the reference's range holds its TLS block): the range holds neither the thread's
 *   TLS block nor its thread pointer.
 * All threads are created before any exits, so no thread can be given an exited thread's stack.
 * Run after the static start (s22_stack_bounds: a 4-byte TLS block aligned to 4; s22_stack_bounds_a128:
 * 24 bytes aligned to 128) and after the dynamic start (24/128), on the reference too
 * (s22_stack_bounds_dyn). STACK_BOUNDS_NIJI: 1 for libniji, 0 for the reference, -1 to ask dlsym
 * for libniji's native-ABI export. */
#ifndef NIJI_STACK_BOUNDS_H
#define NIJI_STACK_BOUNDS_H
#ifndef _GNU_SOURCE
#define _GNU_SOURCE
#endif
#include <dlfcn.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <sys/resource.h>

static _Thread_local _Alignas(SB_TLS_ALIGN) volatile char sb_tls[SB_TLS_SIZE] = {1};
/* The reported size: the requested one rounded down to the TLS alignment, at least 64. */
#define SB_ROUND(n) ((size_t)(n) & ~(size_t)((SB_TLS_ALIGN > 64 ? SB_TLS_ALIGN : 64) - 1))

struct sb_case {
    const char *name;
    size_t set_size, set_guard; /* 0: not set (default) */
    size_t want_size, want_guard;
    /* filled by the thread */
    int fail;
    size_t size, guard;
};

static int sb_go;
static int sb_niji;

static void *sb_body(void *p)
{
    struct sb_case *c = p;
    pthread_attr_t a;
    void *lo;
    size_t size, guard;
    volatile char here = 0;
    if (pthread_getattr_np(pthread_self(), &a) != 0 || pthread_attr_getstack(&a, &lo, &size) != 0 ||
        pthread_attr_getguardsize(&a, &guard) != 0) {
        c->fail = 1;
        goto out;
    }
    pthread_attr_destroy(&a);
    c->size = size;
    c->guard = guard;
    char *b = lo, *e = b + size;
    if ((char *)&here < b || (char *)&here >= e) {
        c->fail = 2; /* the thread's own frame is outside the reported stack */
        goto out;
    }
    if (sb_niji) {
        char *t = (char *)sb_tls, *tp = (char *)pthread_self();
        if ((t < e && t + sizeof sb_tls > b) || (tp >= b && tp < e)) {
            c->fail = 3; /* the TLS block or the thread pointer is reported as stack */
            goto out;
        }
    }
    volatile char *v = (volatile char *)lo;
    for (size_t i = 0; i < size; i++)
        v[i] = v[i];
out:
    while (!__atomic_load_n(&sb_go, __ATOMIC_ACQUIRE))
        sched_yield();
    (void)here;
    return NULL;
}

static int stack_bounds_check(void)
{
#if STACK_BOUNDS_NIJI < 0
    sb_niji = dlsym(RTLD_DEFAULT, "niji_process_exit") != NULL;
#else
    sb_niji = STACK_BOUNDS_NIJI;
#endif
    struct rlimit rl;
    if (getrlimit(RLIMIT_STACK, &rl) != 0)
        return 101;
    /* The default: the soft limit rounded up to a page, 2 MiB when unlimited (§22.2). */
    size_t def = rl.rlim_cur == RLIM_INFINITY ? (size_t)2 << 20 : ((size_t)rl.rlim_cur + 4095) & ~(size_t)4095;
    int check_default = rl.rlim_cur == RLIM_INFINITY || (rl.rlim_cur >= (1 << 20) && rl.rlim_cur < ((rlim_t)1 << 40));
    struct sb_case cases[] = {
        {"default", 0, 0, SB_ROUND(def), 4096},
        {"16384", 16384, 0, 16384, 4096},
        {"100000", 100000, 0, SB_ROUND(100000), 4096},
        {"3000000/guard 5000", 3000000, 5000, SB_ROUND(3000000), 8192},
        {"1 MiB/no guard", 1 << 20, (size_t)-1, 1 << 20, 0},
        {"guard 10000", 0, 10000, SB_ROUND(def), 12288},
    };
    enum { N = sizeof cases / sizeof cases[0] };
    pthread_t t[N];
    for (int i = 0; i < N; i++) {
        pthread_attr_t a;
        if (pthread_attr_init(&a) != 0)
            return 102;
        if (cases[i].set_size && pthread_attr_setstacksize(&a, cases[i].set_size) != 0)
            return 103;
        if (cases[i].set_guard && pthread_attr_setguardsize(&a, cases[i].set_guard == (size_t)-1 ? 0 : cases[i].set_guard) != 0)
            return 104;
        if (pthread_create(&t[i], &a, sb_body, &cases[i]) != 0)
            return 105;
        pthread_attr_destroy(&a);
    }
    __atomic_store_n(&sb_go, 1, __ATOMIC_RELEASE);
    int bad = 0;
    for (int i = 0; i < N; i++) {
        if (pthread_join(t[i], NULL) != 0)
            return 106;
        struct sb_case *c = &cases[i];
        int size_ok = c->size == c->want_size || (c->set_size == 0 && !check_default);
        if (c->fail || !size_ok || c->guard != c->want_guard) {
            fprintf(stderr, "stack_bounds: %s: fail %d, size %zu (want %zu), guard %zu (want %zu)\n", c->name, c->fail,
                    c->size, c->want_size, c->guard, c->want_guard);
            bad = 1;
        }
    }
    return bad ? 107 : 0;
}
#endif
