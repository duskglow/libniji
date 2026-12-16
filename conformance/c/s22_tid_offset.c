/* No spec clause (de facto x86-64 ABI, libniji#41, D-22.10): the int at (char *)pthread_self() + 720
 * is the calling thread's kernel TID, in the main thread and in a created one. Chromium's namespace
 * sandbox (Firefox, Chromium, Electron) relies on it after a raw clone() without CLONE_CHILD_SETTID:
 * in the child, a newly locked recursive mutex's __owner is still the parent's TID (the library's
 * cached one); the child checks that +720 holds that value, writes its real TID there, and then a
 * newly locked recursive mutex reports the real TID. */
#define _GNU_SOURCE
#include <pthread.h>
#include <signal.h>
#include <stdlib.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <unistd.h>

/* The cached TID word of the calling thread, at its x86-64 offset. */
static int *tid_word(void)
{
    return (int *)((char *)pthread_self() + 720);
}

/* The owner a newly locked recursive mutex records (the library's cached TID). */
static int recursive_owner(void)
{
    pthread_mutex_t m = PTHREAD_RECURSIVE_MUTEX_INITIALIZER_NP;
    if (pthread_mutex_lock(&m) != 0)
        return -1;
    int owner = m.__data.__owner;
    pthread_mutex_unlock(&m);
    return owner;
}

/* The sandbox's sequence in a fork-like raw clone child: 0 when it holds. */
static int repair_child(pid_t parent_tid)
{
    int real_tid = (int)syscall(SYS_gettid);
    int cached = recursive_owner();
    if (cached != parent_tid || real_tid == cached)
        return 10;
    if (*tid_word() != cached)
        return 11;
    *tid_word() = real_tid;
    if (recursive_owner() != real_tid)
        return 12;
    return 0;
}

/* Fork-like raw clone (no new stack, no CLONE_CHILD_SETTID, no atfork handlers). */
static int raw_clone_repairs(void)
{
    pid_t me = gettid();
    if (recursive_owner() != me)
        return 20;
    long pid = syscall(SYS_clone, (long)SIGCHLD, 0L, 0L, 0L, 0L);
    if (pid == 0)
        _exit(repair_child(me));
    int st;
    if (pid < 0 || waitpid((pid_t)pid, &st, 0) != pid || !WIFEXITED(st))
        return 21;
    return WEXITSTATUS(st);
}

static void *second(void *arg)
{
    (void)arg;
    return (void *)(long)(*tid_word() == gettid() && recursive_owner() == gettid());
}

int main(void)
{
    alarm(60);
    if (*tid_word() != gettid())
        return 1;
    int r = raw_clone_repairs();
    if (r != 0)
        return r;
    /* The parent's word is its own TID still. */
    if (*tid_word() != gettid())
        return 2;
    pthread_t t;
    void *ok = NULL;
    if (pthread_create(&t, NULL, second, NULL) != 0 || pthread_join(t, &ok) != 0)
        return 3;
    if (ok != (void *)1L)
        return 4;
    /* A raw clone from a multi-threaded process repairs the same way. */
    return raw_clone_repairs();
}
