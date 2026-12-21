/* Spec §21.2 (clauses s21_2_c_1, s21_2_c_2, s21_2_c_4): getcontext/setcontext/swapcontext
 * floating-point state, kernel signal-frame ucontext_t, NULL fpregs, gregs[REG_RAX]
 * preservation, and 8-byte-aligned ucontext_t handling.
 * Self-checking: each failed check prints `FAIL <tag> (line N): <expr>` to stderr; exit 1 on
 * any failure. */
/* LINK-LIBM: yes */
#define _GNU_SOURCE
#include <fenv.h>
#include <signal.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <ucontext.h>
#include <unistd.h>

static int (*volatile p_fegetround)(void) = fegetround;
static volatile int failed;

#define CHECK(tag, cond) do { \
    if (!(cond)) { \
        fprintf(stderr, "FAIL %s (line %d): %s\n", (tag), __LINE__, #cond); \
        failed = 1; \
    } \
} while (0)

static unsigned get_mxcsr(void)
{
    unsigned v = 0;
    __asm__ volatile("stmxcsr %0" : "=m"(v) : : "memory");
    return v;
}

static void set_mxcsr(unsigned v)
{
    __asm__ volatile("ldmxcsr %0" : : "m"(v) : "memory");
}

static unsigned short get_fcw(void)
{
    unsigned short v = 0;
    __asm__ volatile("fnstcw %0" : "=m"(v) : : "memory");
    return v;
}

static unsigned short get_ftw(void)
{
    struct { unsigned char b[28]; } env;
    __asm__ volatile("fnstenv %0\n\tfldenv %0" : "=m"(env) : : "memory");
    return (unsigned short)(env.b[8] | ((unsigned short)env.b[9] << 8));
}

/* 1. Kernel signal-frame ucontext_t: setcontext must read cwd/mxcsr through fpregs (not
 *    __fpregs_mem), avoid corrupting x87 FTW via fldenv on FXSAVE _fpstate, avoid unmasking
 *    SSE exceptions (no spurious SIGFPE), and restore gregs[REG_RAX]. */
#define SENTINEL_RAX 0x123456789abcdef0ULL

static volatile int sig_handled;
static volatile int sig_fpregs_external;

static void on_sigusr1(int sig, siginfo_t *si, void *ucp)
{
    (void)sig;
    (void)si;
    ucontext_t *uc = (ucontext_t *)ucp;
    sig_handled++;
    /* On x86-64 Linux rt_sigframe, the kernel's struct ucontext ends after its 8-byte
     * uc_sigmask and is followed on the signal stack by siginfo_t and the 64-byte-aligned
     * external _fpstate pointed to by fpregs (which overlaps glibc's __fpregs_mem), so never
     * write to uc->__fpregs_mem on a live kernel signal frame. */
    sig_fpregs_external = (uc->uc_mcontext.fpregs != NULL && uc->uc_mcontext.fpregs != &uc->__fpregs_mem);
    /* In 64-bit FXSAVE _fpstate, rip (offset 8) is the x87 IP, not the legacy 16-bit FTW.
     * Zeroing rip is valid FXSAVE state and ensures fldenv would load FTW = 0 (all valid). */
    if (uc->uc_mcontext.fpregs != NULL)
        uc->uc_mcontext.fpregs->rip = 0;
    /* Modify gregs[REG_RAX] so setcontext must restore it rather than zeroing %eax. */
    uc->uc_mcontext.gregs[REG_RAX] = (greg_t)SENTINEL_RAX;
    /* Clobber handler's FPU state and raise an x87 flag before resuming the interrupted frame. */
    fesetround(FE_DOWNWARD);
    volatile long double lx = 1.0L, ly = 3.0L;
    volatile long double lz = lx / ly;
    (void)lz;
    setcontext(uc);
}

static __attribute__((noinline)) unsigned long signal_frame_rax_probe(long tid)
{
    unsigned long ret;
    /* SYS_tgkill(tid, tid, SIGUSR1): kernel delivers SIGUSR1 on syscall exit; the handler
     * replaces gregs[REG_RAX] with SENTINEL_RAX and calls setcontext(uc). */
    __asm__ volatile(
        "syscall"
        : "=a"(ret)
        : "a"(234L), "D"(tid), "S"(tid), "d"((long)SIGUSR1)
        : "rcx", "r10", "r11", "cc", "memory"
    );
    return ret;
}

static void test_signal_frame_setcontext(void)
{
    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_sigaction = on_sigusr1;
    sa.sa_flags = SA_SIGINFO;
    CHECK("sigframe-sigaction", sigaction(SIGUSR1, &sa, NULL) == 0);

    CHECK("sigframe-setround", fesetround(FE_UPWARD) == 0);
    feclearexcept(FE_ALL_EXCEPT);
    unsigned want_mxcsr = get_mxcsr();
    unsigned short want_fcw = get_fcw();

    /* Touch x87 before the signal so the kernel saves active x87 state in _fpstate. */
    volatile long double pre_a = 1.0L, pre_b = 2.0L;
    volatile long double pre_c = pre_a + pre_b;
    CHECK("sigframe-pre-x87", pre_c == 3.0L);

    unsigned long got_rax = signal_frame_rax_probe((long)getpid());

    CHECK("sigframe-handled", sig_handled == 1);
    CHECK("sigframe-fpregs-external", sig_fpregs_external == 1);
    CHECK("sigframe-rax", got_rax == SENTINEL_RAX);
    CHECK("sigframe-mxcsr", get_mxcsr() == want_mxcsr);
    CHECK("sigframe-fcw", get_fcw() == want_fcw);
    CHECK("sigframe-round", p_fegetround() == FE_UPWARD);

    /* Inexact SSE division: if MXCSR was loaded as 0, all SSE exceptions are unmasked -> SIGFPE. */
    volatile double da = 1.0, db = 3.0;
    volatile double dc = da / db;
    CHECK("sigframe-sse-div", dc > 0.3 && dc < 0.4);

    /* SSE rounding must still be FE_UPWARD (1.0 + 1e-300 > 1.0). */
    volatile double done = 1.0, dtiny = 1e-300;
    volatile double dup = done + dtiny;
    CHECK("sigframe-sse-upward", dup > 1.0);

    /* x87 tag word must remain all-empty (0xffff), x87 math must not stack-overflow into NaN,
     * and x87 rounding must still be FE_UPWARD. */
    CHECK("sigframe-x87-ftw", get_ftw() == 0xffff);
    volatile long double la = 1.0L, lb = 2.0L;
    volatile long double lc = la + lb;
    CHECK("sigframe-x87", lc == 3.0L);
    volatile long double lone = 1.0L, ltiny = 1e-300L;
    volatile long double lup = lone + ltiny;
    CHECK("sigframe-x87-upward", lup > 1.0L);

    fesetround(FE_TONEAREST);
    feclearexcept(FE_ALL_EXCEPT);
}

/* 1b. Non-overlapping external _libc_fpstate with __fpregs_mem zeroed: proves setcontext reads
 *     cwd and mxcsr through fpregs (offsets 0 and 24), never from __fpregs_mem (0x1c0(%rdx)). */
static __attribute__((noinline)) void test_external_fpregs(void)
{
    volatile int resumed = 0;
    ucontext_t uc;
    struct _libc_fpstate ext_fp;

    CHECK("extfp-setround", fesetround(FE_UPWARD) == 0);
    feclearexcept(FE_ALL_EXCEPT);
    unsigned want_mxcsr = get_mxcsr();
    unsigned short want_fcw = get_fcw();

    CHECK("extfp-get", getcontext(&uc) == 0);
    if (resumed++ == 0) {
        memset(&ext_fp, 0, sizeof ext_fp);
        ext_fp.cwd = want_fcw;
        ext_fp.mxcsr = want_mxcsr;
        memset(&uc.__fpregs_mem, 0, sizeof uc.__fpregs_mem);
        uc.uc_mcontext.fpregs = &ext_fp;
        fesetround(FE_DOWNWARD);
        setcontext(&uc);
    }
    CHECK("extfp-resumed", resumed == 2);
    CHECK("extfp-mxcsr", get_mxcsr() == want_mxcsr);
    CHECK("extfp-fcw", get_fcw() == want_fcw);
    CHECK("extfp-round", p_fegetround() == FE_UPWARD);

    volatile double da = 1.0, db = 3.0;
    volatile double dc = da / db;
    CHECK("extfp-sse-div", dc > 0.3 && dc < 0.4);
    CHECK("extfp-x87-ftw", get_ftw() == 0xffff);
    volatile long double la = 1.0L, lb = 2.0L;
    volatile long double lc = la + lb;
    CHECK("extfp-x87", lc == 3.0L);

    fesetround(FE_TONEAREST);
    feclearexcept(FE_ALL_EXCEPT);
}

/* 2. setcontext with uc_mcontext.fpregs == NULL must not crash and must skip FP restore. */
static __attribute__((noinline)) void test_setcontext_fpregs_null(void)
{
    volatile int resumed = 0;
    ucontext_t uc;
    CHECK("fpregs-null-get", getcontext(&uc) == 0);
    if (resumed++ == 0) {
        uc.uc_mcontext.fpregs = NULL;
        CHECK("fpregs-null-setround", fesetround(FE_TOWARDZERO) == 0);
        setcontext(&uc);
    }
    CHECK("fpregs-null-resumed", resumed == 2);
    CHECK("fpregs-null-round-kept", p_fegetround() == FE_TOWARDZERO);
    fesetround(FE_TONEAREST);
}

/* 3. getcontext zeroes gregs[REG_RAX] (returning 0 on resume); setcontext restores modified
 *    gregs[REG_RAX]. */
static __attribute__((noinline)) void test_getcontext_rax(void)
{
    volatile int pass = 0;
    ucontext_t uc;
    memset(&uc, 0x55, sizeof uc);
    volatile int r = getcontext(&uc);
    if (pass == 0) {
        CHECK("getcontext-rax-zero-direct", r == 0 && uc.uc_mcontext.gregs[REG_RAX] == 0);
        pass = 1;
        setcontext(&uc);
    } else if (pass == 1) {
        CHECK("getcontext-rax-zero-resumed", r == 0);
        uc.uc_mcontext.gregs[REG_RAX] = 77;
        pass = 2;
        setcontext(&uc);
    } else {
        CHECK("setcontext-rax-custom", pass == 2 && r == 77);
    }
}

/* 4. getcontext/swapcontext preserve custom FPU rounding mode and MXCSR across switches and
 *    work on both 16-byte-aligned and 8-mod-16-aligned ucontext_t (since sizeof(ucontext_t) =
 *    968 = 8 mod 16, ucs[0] has &ucs[0].__fpregs_mem % 16 == 8 and ucs[1] has &ucs[1] % 16 == 8). */
static _Alignas(16) ucontext_t swap_ucs[2];
static char co_stack[64 * 1024];
static unsigned main_mxcsr, co_mxcsr;
static unsigned short main_fcw, co_fcw;
static volatile int co_steps;

static void co_entry(void)
{
    CHECK("swap-co-start-round", p_fegetround() == FE_DOWNWARD);
    CHECK("swap-co-start-mxcsr", get_mxcsr() == co_mxcsr);
    CHECK("swap-co-start-fcw", get_fcw() == co_fcw);

    volatile double d1 = 1.0, dt = 1e-300;
    volatile double ddn = d1 - dt;
    CHECK("swap-co-sse-down", ddn < 1.0);
    volatile long double l1 = 1.0L, lt = 1e-300L;
    volatile long double ldn = l1 - lt;
    CHECK("swap-co-x87-down", ldn < 1.0L);

    feclearexcept(FE_ALL_EXCEPT);
    co_steps = 1;
    CHECK("swap-co-ret", swapcontext(&swap_ucs[1], &swap_ucs[0]) == 0);

    CHECK("swap-co-resume-round", p_fegetround() == FE_DOWNWARD);
    CHECK("swap-co-resume-mxcsr", get_mxcsr() == co_mxcsr);
    CHECK("swap-co-resume-fcw", get_fcw() == co_fcw);
    ddn = d1 - dt;
    CHECK("swap-co-resume-sse-down", ddn < 1.0);
    ldn = l1 - lt;
    CHECK("swap-co-resume-x87-down", ldn < 1.0L);

    co_steps = 2;
}

static void test_swapcontext_fpu_and_alignment(void)
{
    CHECK("align-ucs0-0mod16", ((uintptr_t)&swap_ucs[0] & 15u) == 0);
    CHECK("align-ucs0-fp-8mod16", ((uintptr_t)&swap_ucs[0].__fpregs_mem & 15u) == 8);
    CHECK("align-ucs1-8mod16", ((uintptr_t)&swap_ucs[1] & 15u) == 8);
    CHECK("align-ucs1-fp-0mod16", ((uintptr_t)&swap_ucs[1].__fpregs_mem & 15u) == 0);

    /* Pre-populate swap_ucs[0] with valid FE_TONEAREST state so any dropped FP save in
     * swapcontext leaves a distinct, non-crashing state that fails the checks below. */
    fesetround(FE_TONEAREST);
    feclearexcept(FE_ALL_EXCEPT);
    CHECK("swap-init-main", getcontext(&swap_ucs[0]) == 0);

    /* Capture coroutine context with FE_DOWNWARD. */
    CHECK("swap-set-down", fesetround(FE_DOWNWARD) == 0);
    feclearexcept(FE_ALL_EXCEPT);
    co_mxcsr = get_mxcsr();
    co_fcw = get_fcw();
    memset(&swap_ucs[1], 0xaa, sizeof swap_ucs[1]);
    CHECK("swap-get-co", getcontext(&swap_ucs[1]) == 0);
    CHECK("swap-co-fpregs-ptr", swap_ucs[1].uc_mcontext.fpregs == &swap_ucs[1].__fpregs_mem);
    CHECK("swap-co-saved-cwd", swap_ucs[1].__fpregs_mem.cwd == co_fcw);
    CHECK("swap-co-saved-mxcsr", swap_ucs[1].__fpregs_mem.mxcsr == co_mxcsr);
    CHECK("swap-co-saved-rax", swap_ucs[1].uc_mcontext.gregs[REG_RAX] == 0);

    swap_ucs[1].uc_stack.ss_sp = co_stack;
    swap_ucs[1].uc_stack.ss_size = sizeof co_stack;
    swap_ucs[1].uc_link = &swap_ucs[0];
    makecontext(&swap_ucs[1], co_entry, 0);

    /* Set main to FE_UPWARD + FTZ (bit 15 of MXCSR). */
    CHECK("swap-set-up", fesetround(FE_UPWARD) == 0);
    feclearexcept(FE_ALL_EXCEPT);
    unsigned mx_up_ftz = get_mxcsr() | (1u << 15);
    set_mxcsr(mx_up_ftz);
    main_mxcsr = get_mxcsr();
    main_fcw = get_fcw();
    CHECK("swap-main-ftz-set", (main_mxcsr & (1u << 15)) != 0);

    CHECK("swap-main-1", swapcontext(&swap_ucs[0], &swap_ucs[1]) == 0);
    CHECK("swap-main-step1", co_steps == 1);
    CHECK("swap-main-round", p_fegetround() == FE_UPWARD);
    CHECK("swap-main-mxcsr", get_mxcsr() == main_mxcsr);
    CHECK("swap-main-fcw", get_fcw() == main_fcw);
    volatile double d1 = 1.0, dt = 1e-300;
    volatile double dup = d1 + dt;
    CHECK("swap-main-sse-up", dup > 1.0);
    volatile long double l1 = 1.0L, lt = 1e-300L;
    volatile long double lup = l1 + lt;
    CHECK("swap-main-x87-up", lup > 1.0L);

    feclearexcept(FE_ALL_EXCEPT);
    CHECK("swap-main-2", swapcontext(&swap_ucs[0], &swap_ucs[1]) == 0);
    CHECK("swap-main-step2", co_steps == 2);
    CHECK("swap-main-end-round", p_fegetround() == FE_UPWARD);
    CHECK("swap-main-end-mxcsr", get_mxcsr() == main_mxcsr);
    CHECK("swap-main-end-fcw", get_fcw() == main_fcw);

    set_mxcsr(0x1f80u);
    fesetround(FE_TONEAREST);
    feclearexcept(FE_ALL_EXCEPT);
}

int main(void)
{
    test_signal_frame_setcontext();
    test_external_fpregs();
    test_setcontext_fpregs_null();
    test_getcontext_rax();
    test_swapcontext_fpu_and_alignment();
    return failed ? 1 : 0;
}
