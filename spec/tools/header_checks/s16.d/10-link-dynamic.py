"""Slice 16 checks: <link.h> declaration of the linker-provided `_DYNAMIC` array.

Spec clause: ELF gABI Dynamic Linking (`_DYNAMIC`); no POSIX clause.
"""


def units(ctx):
    """ELF gABI Dynamic Linking (`_DYNAMIC`); no POSIX clause: across every non-rejected C and C++ configuration,
    `<link.h>` declares `extern ElfW(Dyn) _DYNAMIC[];` with C linkage, decaying cleanly to `void *` and `ElfW(Dyn) *`."""
    rejected = {r["id"] for r in ctx.rows("headers/levels.tsv") if r["reject"] == "1"}
    out = []
    for c in ctx.cfgs:
        cid = c["id"]
        if cid in rejected:
            continue
        cxx = c["language"] == "c++"
        lines = ["#include <link.h>"]
        if cxx:
            lines += [
                'extern "C" ElfW(Dyn) _DYNAMIC[];',
                "template <class A, class B> struct niji_dyn_same { enum { v = 0 }; };",
                "template <class A> struct niji_dyn_same<A, A> { enum { v = 1 }; };",
                "typedef char niji_dyn_ty[niji_dyn_same<__typeof__ (_DYNAMIC), Elf64_Dyn[]>::v ? 1 : -1];",
            ]
        else:
            lines += [
                "extern ElfW(Dyn) _DYNAMIC[];",
                "typedef char niji_dyn_ty[__builtin_types_compatible_p (__typeof__ (_DYNAMIC), Elf64_Dyn[]) ? 1 : -1];",
            ]
        lines += [
            "void *niji_dyn_vp = _DYNAMIC;",
            "ElfW(Dyn) *niji_dyn_dp = _DYNAMIC;",
            "long niji_dyn_tag (void);",
            "long niji_dyn_tag (void) { return _DYNAMIC[0].d_tag; }",
        ]
        out.append((cid, "S16 link.h _DYNAMIC", "\n".join(lines) + "\n"))
    return out
