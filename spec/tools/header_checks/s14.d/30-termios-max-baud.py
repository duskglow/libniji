"""Slice 14 checks: <termios.h> defines __MAX_BAUD as B4000000 across all feature-test modes.

Spec clause: no spec clause (POSIX XSH <termios.h> defines B* baud constants; __MAX_BAUD is a glibc/Linux extension).
"""
import os
import subprocess
import tempfile

problems_title = "termios.h __MAX_BAUD"

CHECK_BODY = """#ifndef __MAX_BAUD
#error "__MAX_BAUD not defined"
#endif
#if __MAX_BAUD != B4000000 || __MAX_BAUD != 4111
#error "__MAX_BAUD != B4000000"
#endif
typedef char niji_max_baud[__MAX_BAUD == B4000000 ? 1 : -1];
int niji_max_baud_tu;
"""

OVERRIDE_BODY = """#define __MAX_BAUD B115200
#include <termios.h>
#if __MAX_BAUD != B115200
#error "caller __MAX_BAUD override not preserved"
#endif
typedef char niji_max_baud_override[__MAX_BAUD == B115200 ? 1 : -1];
int niji_max_baud_override_tu;
"""

CONFIGS = ("c89", "c99", "c11", "posix200809", "xopen700", "default", "gnu17", "gnu", "cxx11", "cxx17")
FTM_MODES = (
    ("c89", ["-std=c89"]),
    ("c99", ["-std=c99"]),
    ("c11", ["-std=c11"]),
    ("posix2008", ["-std=c11", "-D_POSIX_C_SOURCE=200809L"]),
    ("xopen700", ["-std=c11", "-D_XOPEN_SOURCE=700"]),
    ("default", ["-std=c11", "-D_DEFAULT_SOURCE"]),
    ("gnu11", ["-std=gnu11"]),
)


def units(ctx):
    """No spec clause (POSIX XSH <termios.h> defines B* baud constants; __MAX_BAUD is a glibc/Linux extension):
    <termios.h>, <sys/termios.h>, <termio.h>, and <pty.h> expose __MAX_BAUD == B4000000 across all feature-test
    modes, and a caller's prior #define __MAX_BAUD is preserved."""
    out = []
    for cid in CONFIGS:
        if cid not in ctx.ids:
            continue
        for hdr in ("termios.h", "sys/termios.h", "termio.h", "pty.h"):
            out.append((cid, f"termios.h __MAX_BAUD ({hdr})", f"#include <{hdr}>\n" + CHECK_BODY))
        out.append((cid, "termios.h __MAX_BAUD caller override", OVERRIDE_BODY))
    return out


def problems(ctx):
    """No spec clause (POSIX XSH <termios.h> defines B* baud constants; __MAX_BAUD is a glibc/Linux extension):
    compile and execute the __MAX_BAUD == B4000000 reproducer via <termios.h> and <sys/termios.h> across strict
    C89, C99, C11, POSIX.1-2008, XOPEN 700, DEFAULT, and GNU modes, check caller override preservation, and verify
    `gcc -dM -E` defines `#define __MAX_BAUD B4000000`."""
    gccinc = subprocess.run(["gcc", "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
    inc_flags = ["-nostdinc", "-isystem", ctx.inc, "-isystem", gccinc]
    fails = []
    with tempfile.TemporaryDirectory(prefix="niji-termios-max-baud-") as d:
        for hdr in ("termios.h", "sys/termios.h"):
            tag = hdr.replace("/", "_").replace(".", "_")
            repro = f"#include <{hdr}>\nint main(void) {{ return __MAX_BAUD == B4000000 ? 0 : 1; }}\n"
            for label, flags in FTM_MODES:
                src = os.path.join(d, f"repro_{tag}_{label}.c")
                exe = os.path.join(d, f"repro_{tag}_{label}")
                with open(src, "w") as f:
                    f.write(repro)
                build = subprocess.run(
                    ["gcc", *flags, *inc_flags, "-Wall", "-Wextra", "-Wsystem-headers", "-Werror", src, "-o", exe],
                    capture_output=True, text=True, timeout=60,
                )
                if build.returncode != 0:
                    err = " | ".join(build.stderr.strip().splitlines()[:3])[:300]
                    fails.append(f"termios.h __MAX_BAUD ({hdr} {label} build): rc {build.returncode}: {err}")
                    continue
                run = subprocess.run([exe], capture_output=True, text=True, timeout=30)
                if run.returncode != 0:
                    fails.append(f"termios.h __MAX_BAUD ({hdr} {label} run): rc {run.returncode}")
                if hdr == "termios.h":
                    dm = subprocess.run(
                        ["gcc", *flags, *inc_flags, "-dM", "-E", src],
                        capture_output=True, text=True, timeout=60,
                    )
                    if dm.returncode != 0 or "#define __MAX_BAUD B4000000" not in dm.stdout.splitlines():
                        fails.append(f"termios.h __MAX_BAUD ({hdr} {label} -dM -E): missing `#define __MAX_BAUD B4000000`")
        override = "#define __MAX_BAUD B115200\n#include <termios.h>\nint main(void) { return __MAX_BAUD == B115200 ? 0 : 1; }\n"
        for label, flags in (("c11", ["-std=c11"]), ("gnu11", ["-std=gnu11"])):
            src = os.path.join(d, f"override_{label}.c")
            exe = os.path.join(d, f"override_{label}")
            with open(src, "w") as f:
                f.write(override)
            build = subprocess.run(
                ["gcc", *flags, *inc_flags, "-Wall", "-Wextra", "-Wsystem-headers", "-Werror", src, "-o", exe],
                capture_output=True, text=True, timeout=60,
            )
            if build.returncode != 0:
                err = " | ".join(build.stderr.strip().splitlines()[:3])[:300]
                fails.append(f"termios.h __MAX_BAUD (override {label} build): rc {build.returncode}: {err}")
                continue
            run = subprocess.run([exe], capture_output=True, text=True, timeout=30)
            if run.returncode != 0:
                fails.append(f"termios.h __MAX_BAUD (override {label} run): rc {run.returncode}")
    return fails
