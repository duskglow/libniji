"""Slice 13 checks: stage2-gaps-t (header_checks/s13.d/, loaded after s13.py by spec/tools/header_check.py;
header_checks/README.md). A C++ unit including a public header compiles, bare and inside the program's own
`extern "C" { }`, wherever the reference's does, and defines the same C++ symbols (spec/abi/cxx-linkage.tsv, from
black-box probes of the reference: whether a unit compiles and the `_Z` names `nm` shows; spec/tools/cxx_linkage.py).
"""
import contextlib
import io
import os
import sys
import tempfile

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
import cxx_linkage  # noqa: E402

# A <math.h> whose C++ overloads end the header's own C block instead of taking C++ linkage: alone it compiles,
# inside a program's extern "C" the overloads are two C functions of one name. The sweep must report that form.
REOPENED = ('extern "C" {\nint niji_c (void);\n} /* extern "C" */\ninline int issignaling (double) { return 0; }\n'
            'inline int issignaling (float) { return 0; }\nextern "C" {\n}\n')
# A <strings.h> whose non-const index and rindex are inline bodies: the object defines C++ symbols the reference's
# does not (it declares the C functions). The sweep must report the symbols of call:strings.h.
DEFINED = ('extern "C++" {\nextern const char *index (const char *, int) __asm__ ("index");\n'
           'extern const char *rindex (const char *, int) __asm__ ("rindex");\n'
           "inline char *index (char *__s, int __c) { return const_cast<char *> (index (static_cast<const char *> (__s), __c)); }\n"
           "inline char *rindex (char *__s, int __c) { return const_cast<char *> (rindex (static_cast<const char *> (__s), __c)); }\n}\n")
# `header_check.py --only "cxx linkage"` runs `problems` and the unit below (a plant's command).
problems_title = "cxx linkage"
# Yohane's R-H7 repro (jemalloc's src/jemalloc_cpp.cpp includes <math.h> inside an extern "C" block of its own).
REPRO = ('extern "C" {\n#include <math.h>\n}\n'
         "int niji_t (void) { return issignaling (1.0) + iscanonical (1.0L) + iszero (0.0) + iseqsig (1.0, 2); }\n")


def units(ctx):
    """No spec clause beyond the reference's headers and C++'s linkage rules (HEADERS-STAGE2-GAPS-T): <math.h>
    included inside a program's `extern "C"` declares issignaling, iscanonical, iszero and iseqsig in C++ as it does
    bare. Defect: the overloads taking C linkage there ("conflicting declaration of C function")."""
    return [(cid, "cxx linkage: math.h inside extern \"C\" (R-H7)", REPRO) for cid in ("cxx98", "cxx17", "cxx23")
            if cid in ctx.ids]


def problems(ctx, units=None):
    """No spec clause beyond the reference's headers (HEADERS-STAGE2-GAPS-T): every header libniji's tree ships, and
    the units calling the C++-only functions of <math.h>, <string.h>, <strings.h>, <wchar.h> and <stdbit.h>, in C++
    from C++98 to C++23 with the usual feature-macro sets, bare and inside `extern "C" { }`, with the C++ library's
    directories and without: each compiles wherever the reference's does, and a call unit defines the same `_Z`
    symbols (`units`: those only); and the sweep reports a <math.h> whose overloads end the header's own C block
    and a <strings.h> whose overloads are inline bodies (C++ symbols of the object).
    Defects: a C++ declaration with C linkage inside a program's extern "C" (jemalloc), an overload defined as a C++
    symbol of the program's object where the reference's declares the C function."""
    if not ctx.inc:
        return []
    table = os.path.join(cxx_linkage.ROOT, cxx_linkage.TABLE)
    with contextlib.redirect_stdout(io.StringIO()), tempfile.TemporaryDirectory(prefix="niji-gaps-t-") as bad:
        diffs, n, _ = cxx_linkage.sweep(ctx.inc, table, units)
        with open(os.path.join(bad, "math.h"), "w") as f:
            f.write(REOPENED)
        control, _, _ = cxx_linkage.sweep(bad, table, ["math.h"])
        os.remove(os.path.join(bad, "math.h"))
        with open(os.path.join(bad, "strings.h"), "w") as f:
            f.write(DEFINED)
        defined, _, _ = cxx_linkage.sweep(bad, table, ["call:strings.h"])
    out = [f"GAPS-T cxx linkage: {d}" for d in diffs]
    if not n:
        out.append("GAPS-T cxx linkage: no unit compared (spec/abi/cxx-linkage.tsv empty?)")
    if not any(d.startswith("math.h c extern-c:") for d in control) or any(d.startswith("math.h c bare:") for d in control):
        out.append(f"GAPS-T cxx linkage: a <math.h> ending its own C block not reported in extern \"C\" alone: {control}")
    if not any("C++ symbols" in d for d in defined) or any("does not compile" in d for d in defined):
        out.append(f"GAPS-T cxx linkage: a <strings.h> defining its overloads as C++ symbols not reported: {defined}")
    return out


if __name__ == "__main__":
    import types
    root = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "..", "..")
    ctx = types.SimpleNamespace(inc=os.path.abspath(os.path.join(root, "libc-include")))
    a = sys.argv[1:]
    fails = problems(ctx, [a[i + 1] for i, x in enumerate(a[:-1]) if x == "--unit"] or None)
    for f in fails:
        print(f"FAIL {f}")
    sys.exit(1 if fails else 0)
