"""Slice 5 checks: <stdlib.h> and <time.h> C11 / C++11 / C++17 visibility without _GNU_SOURCE.

Spec clauses: C11 7.22.3.1, C11 7.22.4.3, C11 7.22.4.7, C11 7.27.2.5, ISO C++11 [support.start.term],
ISO C++17 [cstdlib.syn], ISO C++17 [ctime.syn], feature_test_macros(7).
"""
import os
import re
import subprocess
import tempfile

problems_title = "stdlib.h quick_exit cxx11"

CXX11_NO_GNU_STDLIB = """#define _POSIX_C_SOURCE 200809L
#undef _GNU_SOURCE
#include <stdlib.h>
#include <time.h>
#ifdef __USE_ISOC11
#error "__USE_ISOC11 should not be defined"
#endif
#ifndef __USE_ISOCXX11
#error "__USE_ISOCXX11 must be defined"
#endif
#ifdef TIME_UTC
#error "TIME_UTC should not be defined"
#endif
typedef int aligned_alloc;
typedef int timespec_get;
static void niji_qe_cb () {}
void niji_use_qe (int code);
void niji_use_qe (int code) {
  if (::at_quick_exit (niji_qe_cb) == 0)
    ::quick_exit (code);
}
"""

CXX17_NO_GNU_ISOC11 = """#define _POSIX_C_SOURCE 200809L
#undef _GNU_SOURCE
#include <stdlib.h>
#include <time.h>
#ifndef __USE_ISOC11
#error "__USE_ISOC11 must be defined in C++17+"
#endif
#ifndef __USE_ISOCXX11
#error "__USE_ISOCXX11 must be defined in C++17+"
#endif
#ifndef TIME_UTC
#error "TIME_UTC must be defined in C++17+"
#endif
static void niji_qe_cb () {}
void *niji_use_cxx17 (int code);
void *niji_use_cxx17 (int code) {
  struct timespec ts = {};
  if (::timespec_get (&ts, TIME_UTC) == 0 && ::at_quick_exit (niji_qe_cb) == 0)
    ::quick_exit (code);
  return ::aligned_alloc (16, 64);
}
"""

STRICT_C_HIDDEN = """#include <stdlib.h>
#include <time.h>
typedef int at_quick_exit;
typedef int quick_exit;
typedef int aligned_alloc;
typedef int timespec_get;
"""

CXX98_NO_GNU_HIDDEN = """#undef _GNU_SOURCE
#include <stdlib.h>
#include <time.h>
#ifdef __USE_ISOC11
#error "__USE_ISOC11 should not be defined in C++98 without _GNU_SOURCE"
#endif
#ifdef __USE_ISOCXX11
#error "__USE_ISOCXX11 should not be defined in C++98"
#endif
typedef int at_quick_exit;
typedef int quick_exit;
typedef int aligned_alloc;
typedef int timespec_get;
"""

C11_VISIBLE = """#include <stdlib.h>
#include <time.h>
static void niji_qe_cb (void) {}
void *niji_use_c11 (int code);
void *niji_use_c11 (int code) {
  struct timespec ts;
  if (timespec_get (&ts, TIME_UTC) == 0 && at_quick_exit (niji_qe_cb) == 0)
    quick_exit (code);
  return aligned_alloc (16, 64);
}
"""

CXX11_CSTDLIB_REPRO = """#define _POSIX_C_SOURCE 200809L
#undef _GNU_SOURCE
#include <cstdlib>
#include <ctime>
#ifdef __USE_ISOC11
#error "__USE_ISOC11 should not be defined in C++11/C++14 without _GNU_SOURCE"
#endif
#ifndef __USE_ISOCXX11
#error "__USE_ISOCXX11 must be defined in C++11/C++14"
#endif
typedef int aligned_alloc;
typedef int timespec_get;
static void niji_cb () {}
int main () {
  if (0) {
    (void) std::at_quick_exit (niji_cb);
    std::quick_exit (0);
  }
  return 0;
}
"""

CXX17_CSTDLIB_REPRO = """#define _POSIX_C_SOURCE 200809L
#undef _GNU_SOURCE
#include <cstdlib>
#include <ctime>
#ifndef __USE_ISOC11
#error "__USE_ISOC11 must be defined in C++17+ without _GNU_SOURCE"
#endif
#ifndef __USE_ISOCXX11
#error "__USE_ISOCXX11 must be defined in C++17+"
#endif
#ifndef TIME_UTC
#error "TIME_UTC must be defined in C++17+"
#endif
static void niji_cb () {}
int main () {
  if (0) {
    (void) std::at_quick_exit (niji_cb);
    std::quick_exit (0);
    void *p = std::aligned_alloc (16, 64);
    (void) p;
    std::timespec ts = {};
    (void) std::timespec_get (&ts, TIME_UTC);
  }
  return 0;
}
"""


def _cxx_search_list():
    o = subprocess.run(["g++", "-x", "c++", "-E", "-v", "-"], input="", capture_output=True, text=True, check=True).stderr
    m = re.search(r"#include <\.\.\.> search starts here:\n(.*?)\nEnd of search list\.", o, re.S)
    return [d.strip() for d in (m.group(1).splitlines() if m else []) if "/c++/" in d]


def units(ctx):
    """C11 7.22.3.1/7.22.4.3/7.22.4.7/7.27.2.5, ISO C++11 [support.start.term], ISO C++17 [cstdlib.syn]/[ctime.syn]:
    with _POSIX_C_SOURCE=200809L and #undef _GNU_SOURCE, C++11/C++14 declare at_quick_exit and quick_exit without
    exposing __USE_ISOC11/aligned_alloc/timespec_get, C++17+ exposes __USE_ISOC11, aligned_alloc and timespec_get,
    strict C89/C99 and C++98 without _GNU_SOURCE hide all four, and C11+ exposes all four."""
    out = []
    for cid in ("cxx11", "cxx14"):
        if cid in ctx.ids:
            out.append((cid, "stdlib.h quick_exit cxx11 without _GNU_SOURCE", CXX11_NO_GNU_STDLIB))
    for cid in ("cxx17", "cxx20", "cxx23"):
        if cid in ctx.ids:
            out.append((cid, "stdlib.h isoc11 cxx17 without _GNU_SOURCE", CXX17_NO_GNU_ISOC11))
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
    """C11 7.22.3.1/7.22.4.3/7.22.4.7/7.27.2.5, ISO C++11 [support.start.term], ISO C++17 [cstdlib.syn]/[ctime.syn]:
    compile <cstdlib> and <ctime> under c++11/c++14 (no __USE_ISOC11, aligned_alloc/timespec_get hidden) and
    c++17/c++20/c++23 (__USE_ISOC11, aligned_alloc and timespec_get visible) with _POSIX_C_SOURCE=200809L and
    #undef _GNU_SOURCE, plus strict C89/C99 absence and C11 presence object builds."""
    from header_check import kernel_flags
    gccinc = subprocess.run(["g++", "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
    cxx_dirs = _cxx_search_list()
    if not cxx_dirs:
        return ["stdlib.h quick_exit cxx11: g++ reported no /c++/ include directories"]
    cxx_inc_flags = [w for p in cxx_dirs for w in ("-isystem", p)]
    fails = []
    with tempfile.TemporaryDirectory(prefix="niji-quick-exit-") as d:
        kflags = kernel_flags(d)
        cxx_cases = [
            ("c++11", CXX11_CSTDLIB_REPRO),
            ("c++14", CXX11_CSTDLIB_REPRO),
            ("c++17", CXX17_CSTDLIB_REPRO),
            ("c++20", CXX17_CSTDLIB_REPRO),
            ("c++23", CXX17_CSTDLIB_REPRO),
        ]
        for std, body in cxx_cases:
            src = os.path.join(d, f"repro_{std.replace('+', 'x')}.cc")
            obj = os.path.join(d, f"repro_{std.replace('+', 'x')}.o")
            with open(src, "w") as f:
                f.write(body)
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
