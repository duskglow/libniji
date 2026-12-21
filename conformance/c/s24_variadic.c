/* Spec §24.1, §24.6: ulimit and syscall through real C varargs. ulimit's new limit arrives when
 * the command takes one; syscall passes its arguments to the kernel in order. Each failing
 * CHECK exits with its line number. */
#define _GNU_SOURCE
#include <errno.h>
#include <limits.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/syscall.h>
#include <ulimit.h>
#include <unistd.h>

#define CHECK(clause, cond) do { if (!(cond)) return __LINE__; } while (0)

/* Invoke syscall(nr) with %rsp at `top` (immediately below a PROT_NONE guard page):
 * `call syscall` writes the return address at [top - 8, top), so 8(%rsp) == top is unmapped. */
__attribute__((noinline))
static long call_syscall0_at_top(void *top, long nr)
{
    long ret;
    void *saved_rsp;
    __asm__ volatile(
        "movq %%rsp, %1\n\t"
        "movq %2, %%rsp\n\t"
        "xorl %%eax, %%eax\n\t"
        "call syscall\n\t"
        "movq %1, %%rsp\n\t"
        : "=&a"(ret), "=&b"(saved_rsp), "+r"(top), "+D"(nr)
        :
        : "rsi", "rdx", "rcx", "r8", "r9", "r10", "r11", "memory", "cc"
    );
    return ret;
}

__attribute__((noinline))
static long call_syscall3_at_top(void *top, long nr, long a1, long a2, long a3)
{
    long ret;
    void *saved_rsp;
    __asm__ volatile(
        "movq %%rsp, %1\n\t"
        "movq %2, %%rsp\n\t"
        "xorl %%eax, %%eax\n\t"
        "call syscall\n\t"
        "movq %1, %%rsp\n\t"
        : "=&a"(ret), "=&b"(saved_rsp), "+r"(top), "+D"(nr), "+S"(a1), "+d"(a2), "+c"(a3)
        :
        : "r8", "r9", "r10", "r11", "memory", "cc"
    );
    return ret;
}

int main(void)
{
    long blocks = ulimit(UL_GETFSIZE);
    CHECK("s24_1_c", blocks > 0);
    CHECK("s24_1_c", ulimit(UL_SETFSIZE, 1024L) == 1024 && ulimit(UL_GETFSIZE) == 1024);
    errno = 0;
    CHECK("s24_1_c", ulimit(99) == -1 && errno == EINVAL);
    CHECK("d24_5", syscall(SYS_getpid) == getpid());
    char buf[8] = { 0 };
    int p[2];
    CHECK("d24_5", syscall(SYS_pipe2, p, 0) == 0);
    CHECK("d24_5", syscall(SYS_write, p[1], "args", 4) == 4 && syscall(SYS_read, p[0], buf, 8) == 4);
    CHECK("d24_5", buf[0] == 'a' && buf[3] == 's');
    errno = 0;
    CHECK("d24_5", syscall(SYS_close, -1) == -1 && errno == EBADF);
    /* All six arguments, in order (s24_6_c_5): mmap of a memfd's second page, whose first byte
     * was written through pwrite64 (four arguments, the last the offset). */
    int m = (int)syscall(SYS_memfd_create, "c65", 0);
    CHECK("s24_6_c_5", m >= 0);
    CHECK("s24_6_c_5", syscall(SYS_ftruncate, m, 8192L) == 0);
    CHECK("s24_6_c_5", syscall(SYS_pwrite64, m, "6", 1, 4096L) == 1);
    long a = syscall(SYS_mmap, (void *)0, 4096L, PROT_READ, MAP_SHARED, m, 4096L);
    CHECK("s24_6_c_5", a != -1 && *(const char *)a == '6');
    CHECK("s24_6_c_5", syscall(SYS_munmap, a, 4096L) == 0 && syscall(SYS_close, m) == 0);

    /* Guard-page check (s24_6_c_5, d24_5): syscalls with fewer than 6 args must not read 8(%rsp). */
    size_t st_sz = 64 * 1024;
    char *st = mmap(NULL, st_sz + 4096, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    CHECK("s24_6_c_5", st != MAP_FAILED);
    CHECK("s24_6_c_5", mprotect(st + st_sz, 4096, PROT_NONE) == 0);
    void *top = st + st_sz;
    CHECK("d24_5", call_syscall0_at_top(top, SYS_getpid) == getpid());
    errno = 0;
    CHECK("d24_5", call_syscall0_at_top(top, 100000L) == -1 && errno == ENOSYS);
    int futex_word = 0;
    CHECK("s24_6_c_5", call_syscall3_at_top(top, SYS_futex, (long)&futex_word, 1 /* FUTEX_WAKE */, 1) == 0);
    CHECK("s24_6_c_5", munmap(st, st_sz + 4096) == 0);

    /* Poisoned x87 long double padding bytes (s8_4_c_1, s12_6_c_0): C adapters and Rust va_source
     * must ignore bytes 10..15. */
    union { long double v; unsigned char b[16]; } ld;
    ld.v = 1.5L;
    ld.b[10] = 0xde; ld.b[11] = 0xad; ld.b[12] = 0xbe;
    ld.b[13] = 0xef; ld.b[14] = 0xca; ld.b[15] = 0xfe;
    char sbuf[32] = { 0 };
    CHECK("s12_6_c_0", snprintf(sbuf, sizeof sbuf, "%.2Lf", ld.v) == 4 && strcmp(sbuf, "1.50") == 0);
    CHECK("s8_4_c_1", strfroml(sbuf, sizeof sbuf, "%.2f", ld.v) == 4 && strcmp(sbuf, "1.50") == 0);
    ld.v = -2.25L;
    ld.b[10] = 0xff; ld.b[11] = 0xff; ld.b[12] = 0xff;
    ld.b[13] = 0xff; ld.b[14] = 0xff; ld.b[15] = 0xff;
    CHECK("s12_6_c_0", snprintf(sbuf, sizeof sbuf, "%.2Lf", ld.v) == 5 && strcmp(sbuf, "-2.25") == 0);
    CHECK("s8_4_c_1", strfroml(sbuf, sizeof sbuf, "%.2f", ld.v) == 5 && strcmp(sbuf, "-2.25") == 0);
    return 0;
}
