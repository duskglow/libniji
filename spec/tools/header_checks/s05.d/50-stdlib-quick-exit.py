"""Slice 5 checks: <stdlib.h> exposes at_quick_exit and quick_exit under C++11+ even when _GNU_SOURCE is undefined.

Spec clauses: C11 7.22.4.3, C11 7.22.4.7, ISO C++11 [support.start.term], feature_test_macros(7).
"""
import os
import re
import subprocess
import tempfile

problems_title = "stdlib.h quick_exit cxx11"

CXX11_NO_GNU_STDLIB = """#define _POSIX_C_SOURCE 200809L
#undef _GNU_SOURCE
#include <stdlib.h>
#ifdef __USE_ISOC11
#error "__USE_ISOC11 should not be defined"
#endif
#ifndef __USE_ISOCXX11
#error "__USE_ISOCXX11 must be defined"
#endif
typedef int aligned_alloc;
static void niji_qe_cb () {}
void niji_use_qe (int code);
void niji_use_qe (int code) {
  if (::at_quick_exit (niji_qe_cb) == 0)
    ::quick_exit (code);
}
"""

STRICT_C_HIDDEN = """#include <stdlib.h>
typedef int at_quick_exit;
typedef int quick_exit;
typedef int aligned_alloc;
"""

CXX98_NO_GNU_HIDDEN = """#undef _GNU_SOURCE
#include <stdlib.h>
#ifdef __USE_ISOC11
#error "__USE_ISOC11 should not be defined in C++98 without _GNU_SOURCE"
#endif
#ifdef __USE_ISOCXX11
#error "__USE_ISOCXX11 should not be defined in C++98"
#endif
typedef int at_quick_exit;
typedef int quick_exit;
typedef int aligned_alloc;
"""

C11_VISIBLE = """#include <stdlib.h>
static void niji_qe_cb (void) {}
void *niji_use_c11 (int code);
void *niji_use_c11 (int code) {
  if (at_quick_exit (niji_qe_cb) == 0)
    quick_exit (code);
  return aligned_alloc (16, 64);
}
"""

CXX11_CSTDLIB_REPRO = """#define _POSIX_C_SOURCE 200809L
#undef _GNU_SOURCE
#include <cstdlib>
static void niji_cb () {}
int main () {
  if (0) {
    (void) std::at_quick_exit (niji_cb);
    std::quick_exit (0);
  }
  return 0;
}
"""


def _cxx_search_list():
    o = subprocess.run(["g++", "-x", "c++", "-E", "-v", "-"], input="", capture_output=True, text=True, check=True).stderr
    m = re.search(r"#include <\.\.\.> search starts here:\n(.*?)\nEnd of search list\.", o, re.S)
    return [d.strip() for d in (m.group(1).splitlines() if m else []) if "/c++/" in d]


def units(ctx):
    """C11 7.22.4.3/7.22.4.7, ISO C++11 [support.start.term]: <stdlib.h> declares at_quick_exit and quick_exit under
    C++11+ when _POSIX_C_SOURCE=200809L is defined and _GNU_SOURCE is undefined, does not over-expose aligned_alloc
    there, keeps all three hidden in strict C89/C99 and C++98 without _GNU_SOURCE, and exposes all three in C11+."""
    out = []
    for cid in ("cxx11", "cxx14", "cxx17", "cxx20", "cxx23"):
        if cid in ctx.ids:
            out.append((cid, "stdlib.h quick_exit cxx11 without _GNU_SOURCE", CXX11_NO_GNU_STDLIB))
    for cid in ("c89", "c99", "isoc99"):
        if cid in ctx.ids:
            out.append((cid, "stdlib.h quick_exit hidden in strict C89/C99", STRICT_C_HIDDEN))
    if "cxx98" in ctx.ids:
        out.append(("cxx98", "stdlib.h quick_exit hidden in C++98 without _GNU_SOURCE", CXX98_NO_GNU_HIDDEN))
    for cid in ("c11", "c17", "gnu17"):
        if cid in ctx.ids:
            out.append((cid, "stdlib.h quick_exit visible in C11+", C11_VISIBLE))
    return out


def problems(ctx):
    """C11 7.22.4.3/7.22.4.7, ISO C++11 [support.start.term]: compile the exact `g++ -std=c++11 -c` `<cstdlib>`
    reproducer (and C++14) with `_POSIX_C_SOURCE 200809L` and `#undef _GNU_SOURCE`, plus strict C89/C99 absence and
    C11 presence object builds."""
    from header_check import kernel_flags
    gccinc = subprocess.run(["g++", "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
    cxx_dirs = _cxx_search_list()
    if not cxx_dirs:
        return ["stdlib.h quick_exit cxx11: g++ reported no /c++/ include directories"]
    cxx_inc_flags = [w for p in cxx_dirs for w in ("-isystem", p)]
    fails = []
    with tempfile.TemporaryDirectory(prefix="niji-quick-exit-") as d:
        kflags = kernel_flags(d)
        for std in ("c++11", "c++14"):
            src = os.path.join(d, f"repro_{std.replace('+', 'x')}.cc")
            obj = os.path.join(d, f"repro_{std.replace('+', 'x')}.o")
            with open(src, "w") as f:
                f.write(CXX11_CSTDLIB_REPRO)
            cmd = ["g++", f"-std={std}", "-nostdinc", *cxx_inc_flags, "-isystem", ctx.inc, "-isystem", gccinc,
                   *kflags, "-c", "-o", obj, "-Wall", "-Wextra", "-Werror", src]
            r = subprocess.run(cmd, capture_output=True, text=True, timeout=60)
            if r.returncode != 0:
                err = " | ".join(r.stderr.strip().splitlines()[:3])[:300]
                fails.append(f"stdlib.h quick_exit cxx11 ({std} cstdlib): rc {r.returncode}: {err}")
        c_cases = [
            ("c89-hidden", ["-std=c89"], STRICT_C_HIDDEN + "int main(void) { return 0; }\n"),
            ("c99-hidden", ["-std=c99"], STRICT_C_HIDDEN + "int main(void) { return 0; }\n"),
            ("c11-visible", ["-std=c11"], C11_VISIBLE + "int main(void) { return 0; }\n"),
        ]
        for label, flags, body in c_cases:
            src = os.path.join(d, f"{label}.c")
            obj = os.path.join(d, f"{label}.o")
            with open(src, "w") as f:
                f.write(body)
            cmd = ["gcc", *flags, "-nostdinc", "-isystem", ctx.inc, "-isystem", gccinc,
                   "-c", "-o", obj, "-Wall", "-Wextra", "-Wsystem-headers", "-Werror", src]
            r = subprocess.run(cmd, capture_output=True, text=True, timeout=60)
            if r.returncode != 0:
                err = " | ".join(r.stderr.strip().splitlines()[:3])[:300]
                fails.append(f"stdlib.h quick_exit cxx11 ({label}): rc {r.returncode}: {err}")
    return fails
