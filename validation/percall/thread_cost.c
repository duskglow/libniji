/* THREAD-CREATE-COST: one thread's whole life, counted from the creator: pthread_create, the start routine's
 * return or pthread_exit, pthread_join. Every thread of the process is counted (perf stat follows the threads).
 * thread_create_join: create + return + join, one thread at a time (the serial create-heavy workload).
 * thread_create_exit: create + pthread_exit + join. thread_create_join8: 8 created, then 8 joined (per = 8: the
 * cost of one thread when several are alive at once). thread_exit_deep: pthread_exit five frames down.
 * UNWIND-NO-HANDLER-SKIP (plain C, no -fexceptions: no frame has a handler): thread_exit_d10 = pthread_exit ten
 * frames down; thread_cancel_d0 / thread_cancel_d10 = the thread cancels itself and acts on it at
 * pthread_testcancel, at depth 0 / ten frames down; thread_exit_d10_cleanup = ten frames down, each frame with a
 * pthread_cleanup_push handler (the ten handlers run). Subtract thread_create_join for the exit's own cost. */
#include "percall.h"
#include <pthread.h>

static void *ret_arg(void *a) { return a; }

static void *exit_arg(void *a) { pthread_exit(a); }

__attribute__((noinline)) static void deep(void *a, int k) {
    if (k == 0) pthread_exit(a);
    deep(a, k - 1);
    pc_sink++;
}

static void *exit_deep(void *a) {
    deep(a, 4);
    return 0;
}

static void one(void *(*f)(void *), long i) {
    pthread_t t;
    void *r = 0;
    if (pthread_create(&t, 0, f, (void *)i) != 0 || pthread_join(t, &r) != 0 || r != (void *)i) abort();
}

CASE(thread_create_join, 1000, 1) {
    (void)dir;
    for (long i = 0; i < n; i++) one(ret_arg, i);
    PC_CHECKING { one(ret_arg, 7); pc_check("ok"); }
}

CASE(thread_create_exit, 1000, 1) {
    (void)dir;
    for (long i = 0; i < n; i++) one(exit_arg, i);
    PC_CHECKING { one(exit_arg, 7); pc_check("ok"); }
}

CASE(thread_exit_deep, 100, 1) {
    (void)dir;
    for (long i = 0; i < n; i++) one(exit_deep, i);
    PC_CHECKING { one(exit_deep, 7); pc_check("ok"); }
}

CASE(thread_create_join8, 1000, 8) {
    (void)dir;
    for (long i = 0; i < n; i++) {
        pthread_t t[8];
        void *r;
        for (long k = 0; k < 8; k++)
            if (pthread_create(&t[k], 0, ret_arg, (void *)k) != 0) abort();
        for (long k = 0; k < 8; k++)
            if (pthread_join(t[k], &r) != 0 || r != (void *)k) abort();
    }
    PC_CHECKING { one(ret_arg, 7); pc_check("ok"); }
}

__attribute__((noinline)) static void down(void *a, int k, int cancel) {
    if (k == 0) {
        if (!cancel) pthread_exit(a);
        pthread_cancel(pthread_self());
        pthread_testcancel();
        abort();
    }
    down(a, k - 1, cancel);
    pc_sink++;
}

static void *exit_d10(void *a) { down(a, 10, 0); return 0; }
static void *cancel_d0(void *a) { (void)a; down(0, 0, 1); return 0; }
static void *cancel_d10(void *a) { (void)a; down(0, 10, 1); return 0; }

static volatile long cleanups;
static void count_cleanup(void *a) { cleanups += (long)a; }

__attribute__((noinline)) static void down_cleanup(void *a, int k) {
    pthread_cleanup_push(count_cleanup, (void *)1);
    if (k == 1) pthread_exit(a);
    down_cleanup(a, k - 1);
    pc_sink++;
    pthread_cleanup_pop(0);
}

static void *exit_d10_cleanup(void *a) { down_cleanup(a, 10); return 0; }

static void one_canceled(void *(*f)(void *)) {
    pthread_t t;
    void *r = 0;
    if (pthread_create(&t, 0, f, 0) != 0 || pthread_join(t, &r) != 0 || r != PTHREAD_CANCELED) abort();
}

CASE(thread_exit_d10, 1000, 1) {
    (void)dir;
    for (long i = 0; i < n; i++) one(exit_d10, i);
    PC_CHECKING { one(exit_d10, 7); pc_check("ok"); }
}

CASE(thread_cancel_d0, 1000, 1) {
    (void)dir;
    for (long i = 0; i < n; i++) one_canceled(cancel_d0);
    PC_CHECKING { one_canceled(cancel_d0); pc_check("ok"); }
}

CASE(thread_cancel_d10, 1000, 1) {
    (void)dir;
    for (long i = 0; i < n; i++) one_canceled(cancel_d10);
    PC_CHECKING { one_canceled(cancel_d10); pc_check("ok"); }
}

CASE(thread_exit_d10_cleanup, 1000, 1) {
    (void)dir;
    for (long i = 0; i < n; i++) one(exit_d10_cleanup, i);
    PC_CHECKING { cleanups = 0; one(exit_d10_cleanup, 7); pc_check("cleanups=%ld", cleanups); }
}
