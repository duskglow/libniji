/* Oracle for crates/boundary/tests/dl_tls_threads.rs: the register convention of the TLS
 * descriptor functions in csys/src/machine/tlsdesc.S (A. Oliva, "Thread-Local Storage Descriptors
 * for IA32 and AMD64/EM64T"). Linked with that file and tlsdesc_harness.S.
 *
 * Each function is called directly (the variant is chosen here, not by a loader), with the stack
 * aligned and misaligned by 8 at the call, and with every general register, xmm0-15 (plus ymm0-15
 * on AVX hosts and zmm0-31/k0-k7 on AVX-512F hosts), MXCSR and the x87 control word in a known
 * state. After the call %rax must hold the expected offset from the thread pointer and everything
 * else must be unchanged. The dynamic and on-demand slow-path functions are tried with resolvers
 * that clobber every caller-saved register, vector registers (including vzeroupper), and the
 * floating-point controls, as well as a plain C resolver. Prints one line per difference; exits 0
 * when there is none. */
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

struct state {
    uint64_t g[13]; /* rbx rcx rdx rsi rdi r8 r9 r10 r11 r12 r13 r14 r15 */
    uint64_t rax;
    unsigned char xmm[16][16];
    uint32_t mxcsr;
    uint16_t fcw;
    uint16_t pad;
};
_Static_assert(offsetof(struct state, rax) == 104, "harness layout");
_Static_assert(offsetof(struct state, xmm) == 112, "harness layout");
_Static_assert(offsetof(struct state, mxcsr) == 368, "harness layout");
_Static_assert(offsetof(struct state, fcw) == 372, "harness layout");

struct avx_state {
    uint64_t g[13]; /* rbx rcx rdx rsi rdi r8 r9 r10 r11 r12 r13 r14 r15 */
    uint64_t rax;
    unsigned char ymm[16][32];
    uint32_t mxcsr;
    uint16_t fcw;
    uint16_t pad;
};
_Static_assert(offsetof(struct avx_state, rax) == 104, "avx harness layout");
_Static_assert(offsetof(struct avx_state, ymm) == 112, "avx harness layout");
_Static_assert(offsetof(struct avx_state, mxcsr) == 624, "avx harness layout");
_Static_assert(offsetof(struct avx_state, fcw) == 628, "avx harness layout");

struct avx512_state {
    uint64_t g[13]; /* rbx rcx rdx rsi rdi r8 r9 r10 r11 r12 r13 r14 r15 */
    uint64_t rax;
    unsigned char zmm[32][64];
    uint16_t k[8];
    uint32_t mxcsr;
    uint16_t fcw;
    uint16_t pad;
};
_Static_assert(offsetof(struct avx512_state, rax) == 104, "avx512 harness layout");
_Static_assert(offsetof(struct avx512_state, zmm) == 112, "avx512 harness layout");
_Static_assert(offsetof(struct avx512_state, k) == 2160, "avx512 harness layout");
_Static_assert(offsetof(struct avx512_state, mxcsr) == 2176, "avx512 harness layout");
_Static_assert(offsetof(struct avx512_state, fcw) == 2180, "avx512 harness layout");

extern void niji_machine_ld_tlsdesc_static(void);
extern void niji_machine_ld_tlsdesc_dynamic(void);
extern void niji_machine_ld_tlsdesc_ondemand(void);
extern void tlsdesc_call(const uintptr_t *desc, const struct state *in, struct state *out, long misalign);
extern void tlsdesc_call_avx(const uintptr_t *desc, const struct avx_state *in, struct avx_state *out, long misalign);
extern void tlsdesc_call_avx512(
    const uintptr_t *desc, const struct avx512_state *in, struct avx512_state *out, long misalign);
extern uintptr_t clobber_resolver(const uintptr_t *rec);
extern uintptr_t avx_clobber_resolver(const uintptr_t *rec);
extern uintptr_t avx512_clobber_resolver(const uintptr_t *rec);

/* A resolver as the loader's would be: ordinary compiled code. */
static uintptr_t c_resolver(const uintptr_t *rec) {
    volatile double d = (double)rec[1] * 1.5;
    (void)d;
    return rec[1];
}

static uintptr_t thread_pointer(void) {
    uintptr_t v;
    __asm__ volatile("movq %%fs:0, %0" : "=r"(v));
    return v;
}

static void cpuid_leaf(
    uint32_t leaf, uint32_t subleaf, uint32_t *eax, uint32_t *ebx, uint32_t *ecx, uint32_t *edx) {
    __asm__ volatile("cpuid" : "=a"(*eax), "=b"(*ebx), "=c"(*ecx), "=d"(*edx) : "a"(leaf), "c"(subleaf));
}

static uint64_t xgetbv0(void) {
    uint32_t eax, edx;
    __asm__ volatile("xgetbv" : "=a"(eax), "=d"(edx) : "c"(0));
    return ((uint64_t)edx << 32) | eax;
}

static int cpu_has_avx(void) {
    uint32_t eax, ebx, ecx, edx;
    cpuid_leaf(1, 0, &eax, &ebx, &ecx, &edx);
    if ((ecx & ((1u << 27) | (1u << 28))) != ((1u << 27) | (1u << 28))) {
        return 0;
    }
    return (xgetbv0() & 0x6u) == 0x6u;
}

static int cpu_has_avx512f(void) {
    uint32_t eax, ebx, ecx, edx;
    if (!cpu_has_avx()) {
        return 0;
    }
    cpuid_leaf(0, 0, &eax, &ebx, &ecx, &edx);
    if (eax < 7) {
        return 0;
    }
    cpuid_leaf(7, 0, &eax, &ebx, &ecx, &edx);
    if ((ebx & (1u << 16)) == 0) {
        return 0;
    }
    return (xgetbv0() & 0xe6u) == 0xe6u;
}

static const char *const names[13] = {
    "rbx", "rcx", "rdx", "rsi", "rdi", "r8", "r9", "r10", "r11", "r12", "r13", "r14", "r15",
};

static int compare_common(
    const char *what, long mis, const uint64_t in_g[13], const uint64_t out_g[13], uint64_t out_rax,
    uint64_t want, uint32_t in_mxcsr, uint32_t out_mxcsr, uint16_t in_fcw, uint16_t out_fcw) {
    int bad = 0;
    for (int i = 0; i < 13; i++) {
        if (in_g[i] != out_g[i]) {
            printf(
                "%s (stack off by %ld): %s changed: %#llx -> %#llx\n",
                what, mis, names[i], (unsigned long long)in_g[i], (unsigned long long)out_g[i]);
            bad = 1;
        }
    }
    if (out_rax != want) {
        printf(
            "%s (stack off by %ld): rax %#llx, want %#llx\n",
            what, mis, (unsigned long long)out_rax, (unsigned long long)want);
        bad = 1;
    }
    if (in_mxcsr != out_mxcsr) {
        printf("%s (stack off by %ld): mxcsr changed: %#x -> %#x\n", what, mis, in_mxcsr, out_mxcsr);
        bad = 1;
    }
    if (in_fcw != out_fcw) {
        printf(
            "%s (stack off by %ld): x87 control word changed: %#x -> %#x\n",
            what, mis, (unsigned int)in_fcw, (unsigned int)out_fcw);
        bad = 1;
    }
    return bad;
}

static int compare(const char *what, long mis, const struct state *in, const struct state *out, uint64_t want) {
    int bad = compare_common(
        what, mis, in->g, out->g, out->rax, want, in->mxcsr, out->mxcsr, in->fcw, out->fcw);
    for (int i = 0; i < 16; i++) {
        if (memcmp(in->xmm[i], out->xmm[i], 16) != 0) {
            printf("%s (stack off by %ld): xmm%d changed\n", what, mis, i);
            bad = 1;
        }
    }
    return bad;
}

static int compare_avx(
    const char *what, long mis, const struct avx_state *in, const struct avx_state *out, uint64_t want) {
    int bad = compare_common(
        what, mis, in->g, out->g, out->rax, want, in->mxcsr, out->mxcsr, in->fcw, out->fcw);
    for (int i = 0; i < 16; i++) {
        if (memcmp(in->ymm[i], out->ymm[i], 32) != 0) {
            printf("%s (stack off by %ld): ymm%d changed\n", what, mis, i);
            bad = 1;
        }
    }
    return bad;
}

static int compare_avx512(
    const char *what, long mis, const struct avx512_state *in, const struct avx512_state *out, uint64_t want) {
    int bad = compare_common(
        what, mis, in->g, out->g, out->rax, want, in->mxcsr, out->mxcsr, in->fcw, out->fcw);
    for (int i = 0; i < 32; i++) {
        if (memcmp(in->zmm[i], out->zmm[i], 64) != 0) {
            printf("%s (stack off by %ld): zmm%d changed\n", what, mis, i);
            bad = 1;
        }
    }
    for (int i = 0; i < 8; i++) {
        if (in->k[i] != out->k[i]) {
            printf(
                "%s (stack off by %ld): k%d changed: %#x -> %#x\n",
                what, mis, i, (unsigned int)in->k[i], (unsigned int)out->k[i]);
            bad = 1;
        }
    }
    return bad;
}

int main(void) {
    struct state in;
    memset(&in, 0, sizeof in);
    for (int i = 0; i < 13; i++) {
        in.g[i] = 0x0101010101010101ULL * (uint64_t)(i + 1) ^ 0x8000000000000000ULL;
    }
    for (int i = 0; i < 16; i++) {
        for (int j = 0; j < 16; j++) {
            in.xmm[i][j] = (unsigned char)(i * 16 + j + 1);
        }
    }
    in.mxcsr = 0x3f80; /* round down, every exception masked */
    in.fcw = 0x0b7f;   /* round up, extended precision */
    int bad = 0;
    uintptr_t tp = thread_pointer();
    for (long mis = 0; mis <= 8; mis += 8) {
        struct state out;
        uintptr_t off = (uintptr_t)-0x1238;
        const uintptr_t sdesc[2] = {(uintptr_t)niji_machine_ld_tlsdesc_static, off};
        memset(&out, 0, sizeof out);
        tlsdesc_call(sdesc, &in, &out, mis);
        bad |= compare("static", mis, &in, &out, off);

        const uintptr_t rec1[2] = {(uintptr_t)clobber_resolver, tp - 0x40};
        const uintptr_t ddesc1[2] = {(uintptr_t)niji_machine_ld_tlsdesc_dynamic, (uintptr_t)rec1};
        memset(&out, 0, sizeof out);
        tlsdesc_call(ddesc1, &in, &out, mis);
        bad |= compare("dynamic, clobbering resolver", mis, &in, &out, (uintptr_t)-0x40);

        const uintptr_t rec2[2] = {(uintptr_t)c_resolver, tp + 0x88};
        const uintptr_t ddesc2[2] = {(uintptr_t)niji_machine_ld_tlsdesc_dynamic, (uintptr_t)rec2};
        memset(&out, 0, sizeof out);
        tlsdesc_call(ddesc2, &in, &out, mis);
        bad |= compare("dynamic, C resolver", mis, &in, &out, 0x88);
    }

    if (cpu_has_avx()) {
        struct avx_state ain;
        memset(&ain, 0, sizeof ain);
        memcpy(ain.g, in.g, sizeof ain.g);
        for (int i = 0; i < 16; i++) {
            for (int j = 0; j < 32; j++) {
                /* Distinct non-zero bytes avoiding 0x5a (clobber pattern). */
                unsigned char v = (unsigned char)((i * 37 + j * 3 + 1) & 0xff);
                if (v == 0 || v == 0x5a) {
                    v ^= 0x33;
                }
                ain.ymm[i][j] = v;
            }
        }
        ain.mxcsr = in.mxcsr;
        ain.fcw = in.fcw;
        uint64_t mismatch_gen = 0xdeadbeefcafe0001ULL;
        for (long mis = 0; mis <= 8; mis += 8) {
            struct avx_state aout;
            uintptr_t off = (uintptr_t)-0x2468;
            const uintptr_t sdesc[2] = {(uintptr_t)niji_machine_ld_tlsdesc_static, off};
            memset(&aout, 0, sizeof aout);
            tlsdesc_call_avx(sdesc, &ain, &aout, mis);
            bad |= compare_avx("static (AVX)", mis, &ain, &aout, off);

            const uintptr_t rec_dyn[2] = {(uintptr_t)avx_clobber_resolver, tp - 0x60};
            const uintptr_t ddesc[2] = {(uintptr_t)niji_machine_ld_tlsdesc_dynamic, (uintptr_t)rec_dyn};
            memset(&aout, 0, sizeof aout);
            tlsdesc_call_avx(ddesc, &ain, &aout, mis);
            bad |= compare_avx("dynamic, AVX clobbering resolver", mis, &ain, &aout, (uintptr_t)-0x60);

            const uintptr_t rec_on[4] = {
                (uintptr_t)avx_clobber_resolver, tp + 0x120, 0, (uintptr_t)&mismatch_gen,
            };
            const uintptr_t odesc[2] = {(uintptr_t)niji_machine_ld_tlsdesc_ondemand, (uintptr_t)rec_on};
            memset(&aout, 0, sizeof aout);
            tlsdesc_call_avx(odesc, &ain, &aout, mis);
            bad |= compare_avx("ondemand slow path, AVX clobbering resolver", mis, &ain, &aout, 0x120);
        }
    }

    if (cpu_has_avx512f()) {
        struct avx512_state zin;
        memset(&zin, 0, sizeof zin);
        memcpy(zin.g, in.g, sizeof zin.g);
        for (int i = 0; i < 32; i++) {
            for (int j = 0; j < 64; j++) {
                unsigned char v = (unsigned char)((i * 53 + j * 5 + 3) & 0xff);
                if (v == 0 || v == 0x5a) {
                    v ^= 0x33;
                }
                zin.zmm[i][j] = v;
            }
        }
        for (int i = 0; i < 8; i++) {
            zin.k[i] = (uint16_t)(0x1235u + (uint16_t)(i * 0x1111u));
        }
        zin.mxcsr = in.mxcsr;
        zin.fcw = in.fcw;
        for (long mis = 0; mis <= 8; mis += 8) {
            struct avx512_state zout;
            const uintptr_t rec_z[2] = {(uintptr_t)avx512_clobber_resolver, tp - 0x90};
            const uintptr_t ddesc[2] = {(uintptr_t)niji_machine_ld_tlsdesc_dynamic, (uintptr_t)rec_z};
            memset(&zout, 0, sizeof zout);
            tlsdesc_call_avx512(ddesc, &zin, &zout, mis);
            bad |= compare_avx512("dynamic, AVX-512 clobbering resolver", mis, &zin, &zout, (uintptr_t)-0x90);
        }
    }

    if (!bad) {
        puts("tlsdesc: ok");
    }
    return bad;
}
