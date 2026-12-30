"""Slice 8 checks: <sched.h> defines __CPU_SETSIZE as 1024 unconditionally across all FTM modes.

Spec clause: no spec clause (POSIX XSH <sched.h>; __CPU_SETSIZE is a GNU/Linux extension alongside CPU_SETSIZE).
"""
import os
import subprocess
import tempfile

from header_check import expand, kernel_flags

problems_title = "sched.h __CPU_SETSIZE"

CONFIGS = (
    "c89", "c99", "c11", "c17", "posix200809", "xopen700",
    "default", "gnu17", "gnu", "cxx98", "cxx11", "cxx17", "cxx23",
)

HEADERS = ("sched.h", "pthread.h", "spawn.h")

BASE_BODY = """#ifndef __CPU_SETSIZE
#error "__CPU_SETSIZE not defined"
#endif
#if __CPU_SETSIZE != 1024
#error "__CPU_SETSIZE != 1024"
#endif
typedef char niji_cpu_setsize[__CPU_SETSIZE == 1024 ? 1 : -1];
"""

GNU_EXTRA = """#ifndef CPU_SETSIZE
#error "CPU_SETSIZE not defined"
#endif
#if __CPU_SETSIZE != CPU_SETSIZE
#error "__CPU_SETSIZE != CPU_SETSIZE"
#endif
typedef char niji_cpu_setsize_eq[__CPU_SETSIZE == CPU_SETSIZE ? 1 : -1];
typedef char niji_cpu_set_bits[sizeof (cpu_set_t) * 8 == __CPU_SETSIZE ? 1 : -1];
"""

STRICT_EXTRA = """#ifdef CPU_SETSIZE
#error "CPU_SETSIZE unexpectedly defined outside _GNU_SOURCE"
#endif
"""

FTM_MODES = (
    ("default", [], False, False),
    ("c89", ["-std=c89"], False, False),
    ("c99", ["-std=c99"], False, True),
    ("c11", ["-std=c11"], False, True),
    ("posix2008", ["-std=c11", "-D_POSIX_C_SOURCE=200809L"], False, True),
    ("xopen700", ["-std=c11", "-D_XOPEN_SOURCE=700"], False, True),
    ("default_source", ["-std=c11", "-D_DEFAULT_SOURCE"], False, True),
    ("gnu", ["-std=gnu17", "-D_GNU_SOURCE"], True, True),
)


def units(ctx):
    """No spec clause (POSIX XSH <sched.h>; __CPU_SETSIZE is a GNU/Linux extension alongside CPU_SETSIZE):
    <sched.h>, <pthread.h>, and <spawn.h> define __CPU_SETSIZE == 1024 in every FTM mode, equal to
    CPU_SETSIZE under _GNU_SOURCE, while keeping CPU_SETSIZE hidden in strict non-GNU modes."""
    cpu_vis = next((r["configs"] for r in ctx.vis if r["header"] == "sched.h" and r["name"] == "CPU_SETSIZE"), "")
    gnu_ids = expand(cpu_vis, ctx.ids) if cpu_vis else set()
    out = []
    for cid in CONFIGS:
        if cid not in ctx.ids:
            continue
        for hdr in HEADERS:
            extra = GNU_EXTRA if cid in gnu_ids else (STRICT_EXTRA if hdr == "sched.h" else "")
            body = f"#include <{hdr}>\n" + BASE_BODY + extra + "int niji_cpu_setsize_tu;\n"
            out.append((cid, f"sched.h __CPU_SETSIZE ({hdr})", body))
    return out


def problems(ctx):
    """No spec clause (POSIX XSH <sched.h>; __CPU_SETSIZE is a GNU/Linux extension alongside CPU_SETSIZE):
    compile and execute __CPU_SETSIZE checks across default, c89, c99, c11, POSIX.1-2008, XOPEN 700,
    _DEFAULT_SOURCE, and _GNU_SOURCE modes (with -pedantic on C99+), and confirm `gcc -dM -E` emits
    `#define __CPU_SETSIZE 1024`."""
    gccinc = subprocess.run(["gcc", "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
    inc_flags = ["-nostdinc", "-isystem", ctx.inc, "-isystem", gccinc, *kernel_flags(ctx.work)]
    fails = []
    with tempfile.TemporaryDirectory(prefix="niji-sched-cpu-setsize-") as d:
        for label, flags, has_gnu, check_pedantic in FTM_MODES:
            src = os.path.join(d, f"repro_{label}.c")
            exe = os.path.join(d, f"repro_{label}")
            gnu_stmt = "if (__CPU_SETSIZE != CPU_SETSIZE) return 2;\n" if has_gnu else ""
            repro = (
                "#include <sched.h>\n"
                "int main(void) {\n"
                "  if (__CPU_SETSIZE != 1024) return 1;\n"
                f"  {gnu_stmt}"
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
                fails.append(f"sched.h __CPU_SETSIZE ({label} build): rc {build.returncode}: {err}")
                continue
            run = subprocess.run([exe], capture_output=True, text=True, timeout=30)
            if run.returncode != 0:
                fails.append(f"sched.h __CPU_SETSIZE ({label} run): rc {run.returncode}")
            if check_pedantic:
                ped = subprocess.run(
                    ["gcc", *flags, "-pedantic", "-Werror", *inc_flags, "-fsyntax-only", src],
                    capture_output=True, text=True, timeout=60,
                )
                if ped.returncode != 0:
                    err = " | ".join(ped.stderr.strip().splitlines()[:3])[:300]
                    fails.append(f"sched.h __CPU_SETSIZE ({label} -pedantic): rc {ped.returncode}: {err}")
            dm = subprocess.run(
                ["gcc", *flags, *inc_flags, "-dM", "-E", src],
                capture_output=True, text=True, timeout=60,
            )
            if dm.returncode != 0 or "#define __CPU_SETSIZE 1024" not in dm.stdout.splitlines():
                fails.append(f"sched.h __CPU_SETSIZE ({label} -dM -E): missing `#define __CPU_SETSIZE 1024`")
    return fails
