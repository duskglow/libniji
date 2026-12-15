#!/usr/bin/env python3
"""COMPILER-TYPES (HEADERS-SIZE-TYPE-M32): the typedefs the headers take from the compiler's predefined type macros
(`#  ifdef __SIZE_TYPE__` / `typedef __SIZE_TYPE__ size_t;` / `#  else` / the x86-64 spelling) are the compiler's
type in another data model and the same type as before on x86-64.

Spec clauses: C11 7.19 (size_t, ptrdiff_t: the compiler's <stddef.h> defines them, so a libc header that defines
size_t again must name the same type) and 7.20.1 (the exact-width, least-width, pointer-wide and greatest-width
integer types); GCC manual, "Common Predefined Macros" (`__SIZE_TYPE__` and its kin).

* m32: under `gcc -m32 -fsyntax-only`, <stddef.h> then <stdio.h>, <stdint.h>, <sys/types.h> and <wchar.h>:
  `sizeof (size_t) == 4` and size_t is `__SIZE_TYPE__`; then, per header that defines them, every compiler-typed
  typedef is its macro's type. Defect: a hard-coded `unsigned long` (a conflicting size_t beside the compiler's).
  Skipped, with the reason printed, where `gcc -m32` cannot compile (gcc-multilib not installed).
* amd64: in C and C++, every compiler-typed typedef is the type its fallback spells (the ABI's type), so the
  change leaves each x86-64 type, its size and its C++ mangling as they were.

The typedefs are read from the tree under check, so a new one is covered without a list here.
"""
import os
import re
import subprocess

problems_title = "compiler types: typedefs from the compiler's predefined type macros"
# The guarded form, whatever the guarded typedef spells (the m32 units check that it is the macro's type).
FORM = re.compile(r"^#  ifdef (__\w+_TYPE__)\ntypedef [^;\n]+ (\w+);\n#  else\ntypedef ([^;\n]+) \2;\n#  endif$", re.M)
FIRST = ("stddef.h", "stdio.h", "stdint.h", "sys/types.h", "wchar.h")
FLAGS = ["-D_GNU_SOURCE", "-Wall", "-Wextra", "-Wsystem-headers", "-Werror", "-fsyntax-only", "-nostdinc"]


def typed(inc):
    """{name: (macro, fallback, first header defining it)} over the tree's headers, in sorted path order."""
    out = {}
    for d, _, files in sorted(os.walk(inc)):
        for f in sorted(files):
            if not f.endswith(".h"):
                continue
            path = os.path.join(d, f)
            with open(path, encoding="utf-8", errors="replace") as fh:
                text = fh.read()
            for m in FORM.finditer(text):
                out.setdefault(m.group(2), (m.group(1), m.group(3), os.path.relpath(path, inc)))
    return out


def compile_unit(cc, flags, inc, gccinc, text):
    r = subprocess.run([cc, *flags, *FLAGS, "-isystem", inc, "-isystem", gccinc, "-x", "c++" if cc == "g++" else "c", "-"],
                       input=text, capture_output=True, text=True)
    return None if r.returncode == 0 else next((ln for ln in r.stderr.splitlines() if "error" in ln), f"rc {r.returncode}")


def same(cxx, a, b):
    return f"static_assert(__is_same({a}, {b}), \"{a} is {b}\");" if cxx else \
        f"_Static_assert(__builtin_types_compatible_p({a}, {b}), \"{a} is {b}\");"


def problems(ctx):
    gccinc = subprocess.run(["gcc", "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
    names = typed(ctx.inc)
    if "size_t" not in names:
        return ["compiler types m32: no size_t typedef under #ifdef __SIZE_TYPE__ in the tree"]
    by_header = {}
    for n, (m, old, h) in sorted(names.items()):
        by_header.setdefault(h, []).append((n, m, old))
    fails = []
    # amd64: the fallback's type, in C and C++.
    for cc in ("gcc", "g++"):
        for h, rows in sorted(by_header.items()):
            text = f"#include <{h}>\n" + "\n".join(same(cc == "g++", n, old) for n, _, old in rows) + "\n"
            err = compile_unit(cc, [], ctx.inc, gccinc, text)
            if err:
                fails.append(f"compiler types amd64 {cc} {h}: {err}")
    if compile_unit("gcc", ["-m32"], ctx.inc, gccinc, "int niji_m32_probe;\n") is not None:
        print("NOTE compiler types: m32 skipped: gcc -m32 cannot compile here (gcc-multilib not installed)")
        return fails
    lead = "".join(f"#include <{h}>\n" for h in FIRST)
    text = lead + "_Static_assert(sizeof (size_t) == 4, \"size_t is 4 bytes under -m32\");\n" + same(False, "size_t", "__SIZE_TYPE__") + "\n"
    err = compile_unit("gcc", ["-m32"], ctx.inc, gccinc, text)
    if err:
        fails.append(f"compiler types m32 gcc {', '.join(FIRST)}: {err}")
    for h, rows in sorted(by_header.items()):
        text = "#include <stddef.h>\n" + f"#include <{h}>\n" + "\n".join(same(False, n, m) for n, m, _ in rows) + "\n"
        err = compile_unit("gcc", ["-m32"], ctx.inc, gccinc, text)
        if err:
            fails.append(f"compiler types m32 gcc {h}: {err}")
    return fails
