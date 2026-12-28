"""Slice 10 checks: <fnmatch.h> GNU flag visibility under -std=c11 -pthread and explicit _POSIX_C_SOURCE.

Spec clauses: POSIX XSH <fnmatch.h>, fnmatch(3), feature_test_macros(7).
"""
import os
import subprocess
import tempfile

problems_title = "fnmatch.h -std=c11 -pthread"

GNU_FLAGS_PRESENT = """#if !defined FNM_FILE_NAME || FNM_FILE_NAME != FNM_PATHNAME
#error "FNM_FILE_NAME"
#endif
#if !defined FNM_LEADING_DIR || FNM_LEADING_DIR != 8
#error "FNM_LEADING_DIR"
#endif
#if !defined FNM_CASEFOLD || FNM_CASEFOLD != 16
#error "FNM_CASEFOLD"
#endif
#if !defined FNM_EXTMATCH || FNM_EXTMATCH != 32
#error "FNM_EXTMATCH"
#endif
#ifdef FNM_NOSYS
#error "FNM_NOSYS should not be defined without _XOPEN_SOURCE"
#endif
int niji_fnm_casefold = FNM_CASEFOLD;
"""

GNU_FLAGS_HIDDEN = """#if defined FNM_FILE_NAME || defined FNM_LEADING_DIR || defined FNM_CASEFOLD || defined FNM_EXTMATCH || defined FNM_NOSYS
#error "GNU/XSI fnmatch flags must stay hidden under explicit _POSIX_C_SOURCE >= 2"
#endif
int niji_fnm_ok = FNM_PATHNAME | FNM_NOESCAPE | FNM_PERIOD;
"""

XSI_FLAGS_PRESENT = """#if !defined FNM_NOSYS || FNM_NOSYS != -1
#error "FNM_NOSYS"
#endif
#if !defined FNM_CASEFOLD || FNM_CASEFOLD != 16
#error "FNM_CASEFOLD under _XOPEN_SOURCE"
#endif
int niji_fnm_xsi = FNM_NOSYS;
"""


def units(ctx):
    """POSIX XSH <fnmatch.h>, fnmatch(3), feature_test_macros(7): _REENTRANT (as set by -pthread) in strict C11 must
    keep FNM_FILE_NAME, FNM_LEADING_DIR, FNM_CASEFOLD and FNM_EXTMATCH visible (alone or after <stdlib.h>), explicit
    _POSIX_C_SOURCE >= 2 must still hide them, and _XOPEN_SOURCE must expose FNM_NOSYS."""
    out = [
        ("c11", "fnmatch.h c11 _REENTRANT standalone", "#define _REENTRANT 1\n#include <fnmatch.h>\n" + GNU_FLAGS_PRESENT),
        ("c11", "fnmatch.h c11 _REENTRANT after stdlib.h", "#define _REENTRANT 1\n#include <stdlib.h>\n#include <fnmatch.h>\n" + GNU_FLAGS_PRESENT),
        ("c11", "fnmatch.h c11 _REENTRANT explicit posix2", "#define _REENTRANT 1\n#define _POSIX_C_SOURCE 2\n#include <stdlib.h>\n#include <fnmatch.h>\n" + GNU_FLAGS_HIDDEN),
    ]
    for cid in ("posix2", "posix199506", "posix200809"):
        out.append((cid, "fnmatch.h explicit _POSIX_C_SOURCE hides GNU flags", "#include <fnmatch.h>\n" + GNU_FLAGS_HIDDEN))
        out.append((cid, "fnmatch.h explicit _POSIX_C_SOURCE with _REENTRANT hides GNU flags", "#define _REENTRANT 1\n#include <stdlib.h>\n#include <fnmatch.h>\n" + GNU_FLAGS_HIDDEN))
    for cid in ("gnu17", "gnu", "cxx17"):
        body = '#include <stdlib.h>\n#include <fnmatch.h>\n#if !defined FNM_CASEFOLD || FNM_CASEFOLD != 16 || !defined FNM_FILE_NAME || !defined FNM_LEADING_DIR || !defined FNM_EXTMATCH\n#error "GNU fnmatch flags after stdlib.h"\n#endif\nint niji_fnm_gnu = FNM_CASEFOLD;\n'
        out.append((cid, "fnmatch.h GNU flags after stdlib.h", body))
    for cid in ("xopen", "xopen700"):
        out.append((cid, "fnmatch.h XSI FNM_NOSYS", "#include <fnmatch.h>\n" + XSI_FLAGS_PRESENT))
    return out


def problems(ctx):
    """POSIX XSH <fnmatch.h>, fnmatch(3), feature_test_macros(7): compile the exact -std=c11 -pthread reproducer
    (both standalone and after <stdlib.h>) and verify explicit -D_POSIX_C_SOURCE=200809L still hides the GNU flags."""
    gccinc = subprocess.run(["gcc", "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
    cases = [
        ("standalone", ["-std=c11", "-pthread"], "#include <fnmatch.h>\n" + GNU_FLAGS_PRESENT),
        ("after-stdlib", ["-std=c11", "-pthread"], "#include <stdlib.h>\n#include <fnmatch.h>\n" + GNU_FLAGS_PRESENT),
        ("posix2008", ["-std=c11", "-D_POSIX_C_SOURCE=200809L"], "#include <fnmatch.h>\n" + GNU_FLAGS_HIDDEN),
        ("posix2008-pthread", ["-std=c11", "-pthread", "-D_POSIX_C_SOURCE=200809L"], "#include <stdlib.h>\n#include <fnmatch.h>\n" + GNU_FLAGS_HIDDEN),
    ]
    fails = []
    with tempfile.TemporaryDirectory(prefix="niji-fnmatch-pthread-") as d:
        for label, flags, body in cases:
            src = os.path.join(d, f"{label}.c")
            with open(src, "w") as f:
                f.write(body)
            cmd = ["gcc", *flags, "-nostdinc", "-isystem", ctx.inc, "-isystem", gccinc,
                   "-fsyntax-only", "-Wall", "-Wextra", "-Wsystem-headers", "-Werror", src]
            r = subprocess.run(cmd, capture_output=True, text=True, timeout=60)
            if r.returncode != 0:
                err = " | ".join(r.stderr.strip().splitlines()[:3])[:300]
                fails.append(f"fnmatch.h -std=c11 -pthread ({label}): rc {r.returncode}: {err}")
    return fails
