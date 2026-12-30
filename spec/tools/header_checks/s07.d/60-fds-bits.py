"""Slice 7 checks: <sys/select.h> and sibling fd_set headers define __FDS_BITS(set).

Spec clause: no spec clause (POSIX XSH <sys/select.h> defines fd_set and FD_SET; __FDS_BITS is a GNU/Linux accessor macro).
"""
import os
import subprocess
import tempfile

from header_check import expand, kernel_flags

problems_title = "sys/select.h __FDS_BITS"

CONFIGS = (
    "c89", "c99", "c11", "posix200809", "xopen700",
    "default", "gnu17", "gnu", "cxx11", "cxx17",
)

ALL_HEADERS = (
    "sys/select.h",
    "sys/types.h",
    "sys/time.h",
    "stdlib.h",
    "sys/procfs.h",
    "utmp.h",
    "utmpx.h",
)

MISC_ONLY_HEADERS = ("sys/types.h", "stdlib.h")

VISIBLE_BODY = """#ifndef __FDS_BITS
#error "__FDS_BITS not defined"
#endif
/* Mirror <X11/Xpoll.h>'s fallback: must be skipped when __FDS_BITS is defined. */
#ifndef __FDS_BITS
# define __FDS_BITS(p) ((p)->__fds_bits)
#endif
long niji_fds_bits_rw (fd_set *s, const fd_set *cs);
long niji_fds_bits_rw (fd_set *s, const fd_set *cs) {
  long v;
  FD_ZERO (s);
  __FDS_BITS (s)[0] = 0x5L;
  v = __FDS_BITS (s)[0];
  FD_SET (3, s);
  return v + __FDS_BITS (s)[0] + __FDS_BITS (cs)[0];
}
int niji_fds_bits_tu;
"""

HIDDEN_BODY = """#ifdef __FDS_BITS
#error "__FDS_BITS unexpectedly defined without fd_set"
#endif
int niji_fds_bits_hidden_tu;
"""

FTM_MODES = (
    ("default", [], True),
    ("c99", ["-std=c99"], False),
    ("posix2008", ["-std=c11", "-D_POSIX_C_SOURCE=200809L"], False),
    ("xopen700", ["-std=c11", "-D_XOPEN_SOURCE=700"], False),
    ("default_xopen700", ["-std=c11", "-D_DEFAULT_SOURCE", "-D_XOPEN_SOURCE=700"], True),
    ("gnu", ["-std=gnu17", "-D_GNU_SOURCE"], True),
)


def units(ctx):
    """No spec clause (POSIX XSH <sys/select.h> defines fd_set and FD_SET; __FDS_BITS is a GNU/Linux accessor macro):
    __FDS_BITS(set) is defined and usable as an lvalue and rvalue in <sys/select.h> and every sibling fd_set header
    in every mode where FD_SET is exposed, hidden where FD_SET is absent, and free of duplicate-definition warnings
    when all sibling headers are included together."""
    fd_vis = {
        r["header"]: expand(r["configs"], ctx.ids)
        for r in ctx.vis
        if r["header"] in ALL_HEADERS and r["name"] == "FD_SET" and r["kind"] == "macro"
    }
    out = []
    for cid in CONFIGS:
        if cid not in ctx.ids:
            continue
        for hdr in ALL_HEADERS:
            shown = cid in fd_vis.get(hdr, set())
            body = f"#include <{hdr}>\n" + (VISIBLE_BODY if shown else HIDDEN_BODY)
            out.append((cid, f"sys/select.h __FDS_BITS ({hdr})", body))
        # Include <sys/types.h> first (which hides fd_set in strict modes), then all other siblings: no redefinition.
        all_inc = "".join(f"#include <{h}>\n" for h in ("sys/types.h", "stdlib.h", "sys/select.h", "sys/time.h", "sys/procfs.h", "utmp.h", "utmpx.h"))
        out.append((cid, "sys/select.h __FDS_BITS (all siblings)", all_inc + VISIBLE_BODY))
    return out


def problems(ctx):
    """No spec clause (POSIX XSH <sys/select.h> defines fd_set and FD_SET; __FDS_BITS is a GNU/Linux accessor macro):
    compile and execute __FDS_BITS(s)[0] lvalue/rvalue and <X11/Xpoll.h> fallback checks across <sys/select.h> and
    all sibling fd_set headers under default, -std=c99, -D_POSIX_C_SOURCE=200809L, -D_XOPEN_SOURCE=700,
    -D_DEFAULT_SOURCE -D_XOPEN_SOURCE=700, and -D_GNU_SOURCE."""
    gccinc = subprocess.run(["gcc", "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
    inc_flags = ["-nostdinc", "-isystem", ctx.inc, "-isystem", gccinc, *kernel_flags(ctx.work)]
    fails = []
    with tempfile.TemporaryDirectory(prefix="niji-fds-bits-") as d:
        for label, flags, misc_visible in FTM_MODES:
            for hdr in ALL_HEADERS:
                tag = hdr.replace("/", "_").replace(".", "_")
                src = os.path.join(d, f"repro_{tag}_{label}.c")
                if hdr in MISC_ONLY_HEADERS and not misc_visible:
                    with open(src, "w") as f:
                        f.write(f"#include <{hdr}>\n" + HIDDEN_BODY)
                    res = subprocess.run(
                        ["gcc", *flags, *inc_flags, "-Wall", "-Wextra", "-Wsystem-headers", "-Werror", "-fsyntax-only", src],
                        capture_output=True, text=True, timeout=60,
                    )
                    if res.returncode != 0:
                        err = " | ".join(res.stderr.strip().splitlines()[:3])[:300]
                        fails.append(f"sys/select.h __FDS_BITS ({hdr} {label} hidden): rc {res.returncode}: {err}")
                    continue

                exe = os.path.join(d, f"repro_{tag}_{label}")
                repro = (
                    f"#include <{hdr}>\n"
                    "#ifndef __FDS_BITS\n"
                    "# define __FDS_BITS(p) ((p)->__fds_bits)\n"
                    "#endif\n"
                    "int main(void) {\n"
                    "  fd_set s;\n"
                    "  const fd_set *cs = &s;\n"
                    "  FD_ZERO(&s);\n"
                    "  if (__FDS_BITS(cs)[0] != 0L) return 1;\n"
                    "  __FDS_BITS(&s)[0] = 1L << 5;\n"
                    "  if (!FD_ISSET(5, &s)) return 2;\n"
                    "  FD_SET(2, &s);\n"
                    "  if ((__FDS_BITS(cs)[0] & ((1L << 5) | (1L << 2))) != ((1L << 5) | (1L << 2))) return 3;\n"
                    "  FD_CLR(5, &s);\n"
                    "  if (__FDS_BITS(cs)[0] != (1L << 2)) return 4;\n"
                    "  return 0;\n"
                    "}\n"
                )
                with open(src, "w") as f:
                    f.write(repro)
                build = subprocess.run(
                    ["gcc", *flags, *inc_flags, "-Wall", "-Wextra", "-Wsystem-headers", "-Werror", src, "-o", exe],
                    capture_output=True, text=True, timeout=60,
                )
                if build.returncode != 0:
                    err = " | ".join(build.stderr.strip().splitlines()[:3])[:300]
                    fails.append(f"sys/select.h __FDS_BITS ({hdr} {label} build): rc {build.returncode}: {err}")
                    continue
                run = subprocess.run([exe], capture_output=True, text=True, timeout=30)
                if run.returncode != 0:
                    fails.append(f"sys/select.h __FDS_BITS ({hdr} {label} run): rc {run.returncode}")
    return fails
