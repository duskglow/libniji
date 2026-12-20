/* Spec §22.1, §22.2, §18.2 (D-18.6): concurrent pthread_setattr_default_np,
 * pthread_getattr_default_np, pthread_create(NULL, ...), thrd_create, and fork()
 * with affinity masks observe only coherent defaults and never double-free or UAF. */
#define _GNU_SOURCE
#include <errno.h>
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include <sys/wait.h>
#include <threads.h>
#include <unistd.h>

enum {
    STACK_A = 256 * 1024,
    STACK_B = 512 * 1024,
    STACK_C = 384 * 1024,
    GUARD_A = 8192,
    GUARD_B = 16384,
    GUARD_C = 4096
};

static cpu_set_t g_allowed;
static int g_cpu_a;
static int g_cpu_b;
static int g_stop;
static int g_fail;

static void set_bit(unsigned char *buf, size_t len, int cpu)
{
    memset(buf, 0, len);
    buf[cpu / 8] = (unsigned char)(1u << (cpu % 8));
}

static int init_profile(pthread_attr_t *a, size_t stack, size_t guard, int sig, const void *mask, size_t mask_len)
{
    if (pthread_attr_init(a) != 0)
        return -1;
    if (pthread_attr_setstacksize(a, stack) != 0)
        return -1;
    if (pthread_attr_setguardsize(a, guard) != 0)
        return -1;
    if (sig != 0) {
        sigset_t s;
        sigemptyset(&s);
        sigaddset(&s, sig);
        if (pthread_attr_setsigmask_np(a, &s) != 0)
            return -1;
    }
    if (mask != NULL && pthread_attr_setaffinity_np(a, mask_len, (const cpu_set_t *)mask) != 0)
        return -1;
    return 0;
}

static int check_profile(const pthread_attr_t *a)
{
    size_t sz = 0, guard = 0;
    int detach = -1;
    sigset_t s;
    unsigned long aff_words[32];
    unsigned char *aff = (unsigned char *)aff_words;

    if (pthread_attr_getstacksize(a, &sz) != 0)
        return 10;
    if (pthread_attr_getguardsize(a, &guard) != 0)
        return 11;
    if (pthread_attr_getdetachstate(a, &detach) != 0 || detach != PTHREAD_CREATE_JOINABLE)
        return 12;
    int sig_rc = pthread_attr_getsigmask_np(a, &s);
    if (pthread_attr_getaffinity_np(a, sizeof aff_words, (cpu_set_t *)aff_words) != 0)
        return 13;

    if (sz == STACK_A) {
        if (guard != GUARD_A || sig_rc != 0 || !sigismember(&s, SIGUSR1) || sigismember(&s, SIGUSR2))
            return 20;
        for (size_t i = 0; i < sizeof aff_words; i++) {
            unsigned char want = (i == (size_t)(g_cpu_a / 8)) ? (unsigned char)(1u << (g_cpu_a % 8)) : 0u;
            if (aff[i] != want)
                return 21;
        }
        return 0;
    }
    if (sz == STACK_B) {
        if (guard != GUARD_B || sig_rc != 0 || !sigismember(&s, SIGUSR2) || sigismember(&s, SIGUSR1))
            return 30;
        for (size_t i = 0; i < sizeof aff_words; i++) {
            unsigned char want = (i == (size_t)(g_cpu_b / 8)) ? (unsigned char)(1u << (g_cpu_b % 8)) : 0u;
            if (aff[i] != want)
                return 31;
        }
        return 0;
    }
    if (sz == STACK_C) {
        if (guard != GUARD_C || sig_rc != PTHREAD_ATTR_NO_SIGMASK_NP)
            return 40;
        for (size_t i = 0; i < sizeof aff_words; i++) {
            if (aff[i] != 0xffu)
                return 41;
        }
        return 0;
    }
    return 50;
}

static void record_fail(int code)
{
    int expected = 0;
    __atomic_compare_exchange_n(&g_fail, &expected, code, 0, __ATOMIC_SEQ_CST, __ATOMIC_RELAXED);
}

static void *writer_thread(void *arg)
{
    int id = (int)(intptr_t)arg;
    unsigned long mask_a_words[16];
    unsigned long mask_b_words[32];
    set_bit((unsigned char *)mask_a_words, sizeof mask_a_words, g_cpu_a);
    set_bit((unsigned char *)mask_b_words, sizeof mask_b_words, g_cpu_b);

    pthread_attr_t pa, pb, pc;
    if (init_profile(&pa, STACK_A, GUARD_A, SIGUSR1, mask_a_words, sizeof mask_a_words) != 0 ||
        init_profile(&pb, STACK_B, GUARD_B, SIGUSR2, mask_b_words, sizeof mask_b_words) != 0 ||
        init_profile(&pc, STACK_C, GUARD_C, 0, NULL, 0) != 0) {
        record_fail(60);
        return NULL;
    }

    int step = id;
    while (!__atomic_load_n(&g_stop, __ATOMIC_ACQUIRE)) {
        const pthread_attr_t *p = (step % 3 == 0) ? &pa : (step % 3 == 1) ? &pb : &pc;
        if (pthread_setattr_default_np(p) != 0) {
            record_fail(61);
            break;
        }
        step++;
    }

    unsigned long check[32];
    if (pthread_attr_getaffinity_np(&pa, sizeof mask_a_words, (cpu_set_t *)check) != 0 ||
        memcmp(check, mask_a_words, sizeof mask_a_words) != 0)
        record_fail(62);
    if (pthread_attr_getaffinity_np(&pb, sizeof mask_b_words, (cpu_set_t *)check) != 0 ||
        memcmp(check, mask_b_words, sizeof mask_b_words) != 0)
        record_fail(63);

    pthread_attr_destroy(&pa);
    pthread_attr_destroy(&pb);
    pthread_attr_destroy(&pc);
    return NULL;
}

static void *reader_thread(void *arg)
{
    (void)arg;
    while (!__atomic_load_n(&g_stop, __ATOMIC_ACQUIRE)) {
        pthread_attr_t got;
        if (pthread_getattr_default_np(&got) != 0) {
            record_fail(70);
            break;
        }
        int rc = check_profile(&got);
        pthread_attr_destroy(&got);
        if (rc != 0) {
            record_fail(rc);
            break;
        }
    }
    return NULL;
}

static void *spawned_pthread(void *arg)
{
    (void)arg;
    cpu_set_t got;
    CPU_ZERO(&got);
    if (sched_getaffinity(0, sizeof got, &got) != 0)
        return NULL;
    int any = 0;
    for (int i = 0; i < CPU_SETSIZE; i++) {
        if (CPU_ISSET(i, &got)) {
            any = 1;
            if (!CPU_ISSET(i, &g_allowed))
                return NULL;
        }
    }
    return any ? (void *)(intptr_t)1 : NULL;
}

static int spawned_c11(void *arg)
{
    return spawned_pthread(arg) != NULL ? 1 : 0;
}

static void *creator_thread(void *arg)
{
    (void)arg;
    for (int i = 0; i < 60 && !__atomic_load_n(&g_fail, __ATOMIC_ACQUIRE); i++) {
        if ((i & 1) == 0) {
            pthread_t t;
            if (pthread_create(&t, NULL, spawned_pthread, NULL) != 0) {
                record_fail(80);
                break;
            }
            void *res = NULL;
            if (pthread_join(t, &res) != 0 || res != (void *)(intptr_t)1) {
                record_fail(81);
                break;
            }
        } else {
            thrd_t ct;
            if (thrd_create(&ct, spawned_c11, NULL) != thrd_success) {
                record_fail(82);
                break;
            }
            int cres = 0;
            if (thrd_join(ct, &cres) != thrd_success || cres != 1) {
                record_fail(83);
                break;
            }
        }
    }
    return NULL;
}

int main(void)
{
    CPU_ZERO(&g_allowed);
    if (sched_getaffinity(0, sizeof g_allowed, &g_allowed) != 0)
        return 1;
    g_cpu_a = -1;
    g_cpu_b = -1;
    for (int i = 0; i < CPU_SETSIZE; i++) {
        if (CPU_ISSET(i, &g_allowed)) {
            if (g_cpu_a < 0)
                g_cpu_a = i;
            else if (g_cpu_b < 0) {
                g_cpu_b = i;
                break;
            }
        }
    }
    if (g_cpu_a < 0)
        return 2;
    if (g_cpu_b < 0)
        g_cpu_b = g_cpu_a;

    pthread_attr_t saved;
    if (pthread_getattr_default_np(&saved) != 0)
        return 3;

    unsigned long mask_a_words[16];
    set_bit((unsigned char *)mask_a_words, sizeof mask_a_words, g_cpu_a);
    pthread_attr_t prof_a;
    if (init_profile(&prof_a, STACK_A, GUARD_A, SIGUSR1, mask_a_words, sizeof mask_a_words) != 0)
        return 4;
    if (pthread_setattr_default_np(&prof_a) != 0)
        return 5;

    pthread_t w0, w1, r0, r1, cr;
    if (pthread_create(&w0, NULL, writer_thread, (void *)(intptr_t)0) != 0 ||
        pthread_create(&w1, NULL, writer_thread, (void *)(intptr_t)1) != 0 ||
        pthread_create(&r0, NULL, reader_thread, NULL) != 0 ||
        pthread_create(&r1, NULL, reader_thread, NULL) != 0 ||
        pthread_create(&cr, NULL, creator_thread, NULL) != 0)
        return 6;

    for (int i = 0; i < 8; i++) {
        pid_t pid = fork();
        if (pid < 0)
            return 7;
        if (pid == 0) {
            pthread_attr_t got;
            if (pthread_getattr_default_np(&got) != 0)
                _exit(90);
            int rc = check_profile(&got);
            if (rc != 0)
                _exit(rc);
            if (pthread_attr_destroy(&got) != 0)
                _exit(91);
            if (pthread_setattr_default_np(&prof_a) != 0)
                _exit(92);
            _exit(0);
        }
        int st = 0;
        if (waitpid(pid, &st, 0) != pid || !WIFEXITED(st) || WEXITSTATUS(st) != 0)
            return WIFEXITED(st) ? WEXITSTATUS(st) : 99;
    }

    pthread_join(cr, NULL);
    __atomic_store_n(&g_stop, 1, __ATOMIC_RELEASE);
    pthread_join(w0, NULL);
    pthread_join(w1, NULL);
    pthread_join(r0, NULL);
    pthread_join(r1, NULL);

    int fail = __atomic_load_n(&g_fail, __ATOMIC_ACQUIRE);
    pthread_attr_destroy(&prof_a);
    if (pthread_setattr_default_np(&saved) != 0)
        return 8;
    pthread_attr_destroy(&saved);
    return fail;
}
