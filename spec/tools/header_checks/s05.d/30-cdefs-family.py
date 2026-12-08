"""Slice 5 checks: the <sys/cdefs.h> declaration vocabulary of D-X.189 (header_checks/s05.d/, loaded after s05.py by
spec/tools/header_check.py; header_checks/README.md).

No spec clause (reserved names; black-box probe of the reference's -dM output for <sys/cdefs.h> in every
configuration of spec/abi/ftm-configs.tsv, HEADERS-ALWAYS-INLINE-BITS-POLL). One unit per configuration that uses
each name the way programs do, under -Wall -Wextra -Wsystem-headers -Werror. Defects each line targets:

* a name missing (btrfs-progs' `static __always_inline struct rb_node *` failed with "expected ';' before 'struct'"),
  or __always_inline without the always_inline attribute (GCC 9 and later: __builtin_has_attribute);
* __extern_inline / __extern_always_inline without GNU inline semantics where C99 or C++ needs the attribute: the
  later ordinary definition of the same function is then a redefinition;
* the asm label and the exception specification in the wrong order for the language (__REDIRECT_NTH(NL), __NTHNL);
* an attribute macro spelled so the compiler rejects or warns about it (each is used where GCC accepts it);
* __attribute_maybe_unused__ empty (the unused local variable then warns; a local, since under -fsyntax-only GCC
  reports an unused file-scope static only after the front end), __STRING, __CONCAT, __ASMNAME2 with the wrong text,
  a word size other than the psABI's, _Static_assert missing in C before C11;
* in C++11 and later, __THROWNL and __NTHNL not giving a non-throwing function.
"""

C_ONLY = """
_Static_assert (sizeof (int) >= 2, "int has at least 16 bits");
_Static_assert (__HAVE_GENERIC_SELECTION, "C has generic selection");
_Static_assert (1.0 > 0.5, "a floating comparison the compiler folds");
int niji_cd_sa (void) { int n = 1; _Static_assert (sizeof n == sizeof (int), "in a block, after a declaration"); return n; }
"""

CXX11 = """
static_assert (noexcept (niji_tnl ()), "__THROWNL is non-throwing in C++");
static_assert (noexcept (niji_nthnl ()), "__NTHNL is non-throwing in C++");
static_assert (!__HAVE_GENERIC_SELECTION, "C++ has no generic selection");
"""

# <bits/wordsize.h> included directly (SL-HEADERS-1 corpus: two packages), before anything else: the psABI word
# size and nothing of <sys/cdefs.h> (the reference's shows only the three word-size names).
WORDSIZE = """#include <bits/wordsize.h>
#if __WORDSIZE != 64 || __SYSCALL_WORDSIZE != 64 || __WORDSIZE_TIME64_COMPAT32 != 1
# error "x86-64 word size"
#endif
#if defined __TIMESIZE || defined __always_inline || defined __BEGIN_DECLS
# error "bits/wordsize.h shows more than the word size"
#endif
int niji_cd_ws;
"""

BODY = """#include <sys/cdefs.h>
#if __WORDSIZE != 64 || __SYSCALL_WORDSIZE != 64 || __TIMESIZE != 64 || __WORDSIZE_TIME64_COMPAT32 != 1
# error "x86-64 word and time_t sizes"
#endif
#if !defined __KERNEL_STRICT_NAMES || !__glibc_c99_flexarr_available
# error "__KERNEL_STRICT_NAMES, __glibc_c99_flexarr_available"
#endif
#if !__glibc_has_attribute (__nonnull__) || !__glibc_has_builtin (__builtin_expect) || __glibc_has_extension (niji_none)
# error "__glibc_has_attribute, __glibc_has_builtin, __glibc_has_extension"
#endif
#if !defined __glibc_macro_warning || !defined __glibc_macro_warning1
# error "__glibc_macro_warning"
#endif
typedef char niji_cd_string[sizeof (__STRING (ab)) == 3 ? 1 : -1];
typedef char niji_cd_asmname2[sizeof (__ASMNAME2 (__USER_LABEL_PREFIX__, "x")) == 2 ? 1 : -1];
int __CONCAT (niji_cd_, cat) = 1;
__ptr_t niji_cd_ptr = &niji_cd_cat;
extern int niji_cd_pmt __PMT ((int));

struct niji_cd_node { struct niji_cd_node *next; };
static __always_inline struct niji_cd_node *niji_cd_next (struct niji_cd_node *n) { return n->next; }
static __always_inline __attribute_artificial__ int niji_cd_art (int x) { return x; }
__extern_inline int niji_cd_ei (int x) { return x + 1; }
int niji_cd_ei (int x) { return x + 2; }
__extern_always_inline int niji_cd_eai (int x) { return x + 1; }
int niji_cd_eai (int x) { return x + 2; }
extern int niji_cd_vp (const char *, ...);
__extern_always_inline int niji_cd_vp2 (const char *f, ...) { return niji_cd_vp (f, __va_arg_pack ()) + __va_arg_pack_len (); }
struct niji_cd_node *niji_cd_use (struct niji_cd_node *n) { return niji_cd_art (0) ? n : niji_cd_next (n); }
#if defined __GNUC__ && __GNUC__ >= 9 && !defined __clang__
typedef char niji_cd_ai_attr[__builtin_has_attribute (niji_cd_next, __always_inline__) ? 1 : -1];
#endif

extern int niji_tnl (void) __THROWNL;
extern int niji_nthnl (void) __THROWNL;
int __NTHNL (niji_nthnl (void)) { return 0; }
extern int __REDIRECT (niji_cd_r0, (int), niji_cd_target);
extern int __REDIRECT_NTH (niji_cd_r1, (int), niji_cd_target);
extern int __REDIRECT_NTHNL (niji_cd_r2, (int), niji_cd_target);
extern int niji_cd_leaf (void) __attribute__ ((__nothrow__ __LEAF));
extern int niji_cd_leaf2 (void) __LEAF_ATTR;
extern void niji_cd_cold (void) __COLD;
__errordecl (niji_cd_err, "never called");
extern void niji_cd_warn (void) __warnattr ("never called");

extern void niji_cd_free (void *);
extern void *niji_cd_m (unsigned long) __attribute_malloc__ __attribute_alloc_size__ ((1)) __attr_dealloc (niji_cd_free, 1);
extern void *niji_cd_m2 (unsigned long) __attribute_malloc__ __attr_dealloc_free;
extern void *niji_cd_aa (unsigned long) __attribute_alloc_align__ ((1));
extern void *niji_cd_cp (unsigned long) __attribute_copy__ (niji_cd_m);
extern void *niji_cd_rn (void) __returns_nonnull;
extern int niji_cd_pure (const char *) __attribute_pure__ __attribute_nonnull__ ((1));
extern int niji_cd_const (int) __attribute_const__;
extern int niji_cd_noinl (int) __attribute_noinline__;
extern int niji_cd_twice (void) __attribute_returns_twice__;
extern const char *niji_cd_fa (const char *) __attribute_format_arg__ (1);
extern long niji_cd_fm (char *, unsigned long, const char *, ...) __attribute_format_strfmon__ (3, 4);
extern int niji_cd_old (void) __attribute_deprecated__;
extern int niji_cd_old2 (void) __attribute_deprecated_msg__ ("use niji_cd_const");
extern int niji_cd_ro (const char *) __attr_access ((__read_only__, 1));
extern int niji_cd_none (void *) __attr_access_none (1);
int niji_cd_mu (void) { int niji_cd_unused __attribute_maybe_unused__; return 0; }
static int niji_cd_used __attribute_used__ = 1;
char niji_cd_tag[4] __attribute_nonstring__;
struct niji_cd_flex { int n; char d __flexarr; };
extern void niji_cd_ra (int n, int a[__restrict_arr]);

unsigned long niji_cd_sizes (void) {
  char b[8];
  b[0] = 0;
  return __bos (b) + __bos0 (b) + __glibc_objsize (b) + __glibc_objsize0 (b) + (unsigned long) b[0];
}
"""


def units(ctx):
    levels = {r["id"]: r for r in ctx.rows("headers/levels.tsv")}
    out = []
    for c in ctx.cfgs:
        if levels[c["id"]]["reject"] == "1":
            continue
        cxx = c["language"] == "c++"
        body = BODY + ((CXX11 if c["id"] != "cxx98" else "") if cxx else C_ONLY)
        out.append((c["id"], "sys/cdefs.h declaration vocabulary", body))
        out.append((c["id"], "bits/wordsize.h alone", WORDSIZE))
    return out
