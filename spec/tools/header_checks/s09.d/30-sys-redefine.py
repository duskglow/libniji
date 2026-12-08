"""Slice 9 checks: sys/syscall.h over a program's own SYS_ definitions (header_checks/s09.d/, loaded after s09.py by
spec/tools/header_check.py; header_checks/README.md)."""
import subprocess

from header_check import deprecation_flags, kernel_flags

# `--only` with a regex matching this runs problems() too (header_check.py; the plants' command).
problems_title = "sys/syscall.h over a program's SYS_ definitions"


def body(rows):
    """A program that defines every SYS_<name> first, as an undeclared name (boost 1.83's fiber/detail/futex.hpp:
    `#define SYS_futex SYS_futex_time64`), then includes <sys/syscall.h> and asserts each is the kernel's number."""
    b = [f"#define SYS_{r['name']} niji_user_{r['name']}" for r in rows]
    b.append("#include <sys/syscall.h>")
    b.append("#ifndef __NR_futex\n#error the kernel header asm/unistd.h not taken\n#endif")
    b += [f"#ifdef __NR_{r['name']}\ntypedef char niji_sys_{r['name']}[(SYS_{r['name']}) == {r['number']} ? 1 : -1];\n#endif"
          for r in rows]
    return "\n".join(b) + "\nint niji_check_tu;\n"


def problems(ctx):
    """No spec clause (black-box probe of the reference, HEADERS-SYS-SYSCALL-UNCOND: `#define SYS_futex 999999` then
    `#include <sys/syscall.h>` gives 202, no diagnostic at the default level or with -Wall, C and C++): in every
    configuration levels.tsv accepts, compiled with a program's flags (`-Wall -Wextra -Werror`, no -Wsystem-headers),
    each SYS_<name> the program defined before the include is the kernel's number afterwards and the compile is
    silent. Defects: a definition kept under `#ifndef SYS_<name>` (the program's own value wins; boost calls an
    undeclared SYS_futex_time64), for any one name; a redefinition that reaches the program as a warning."""
    gccinc = subprocess.run(["gcc", "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
    text = body(ctx.rows("spec/abi/syscalls.tsv"))
    reject = {r["id"] for r in ctx.rows("headers/levels.tsv") if r["reject"] == "1"}
    kern = kernel_flags(ctx.work)
    out = []
    for c in ctx.cfgs:
        if c["id"] in reject:
            continue
        cxx = c["language"] == "c++"
        cmd = ["g++" if cxx else "gcc", *c["flags"].split(), "-nostdinc", "-isystem", ctx.inc, "-isystem", gccinc, *kern,
               "-fsyntax-only", "-Wall", "-Wextra", "-Werror", *deprecation_flags(c["flags"].split()),
               "-x", "c++" if cxx else "c", "-"]
        r = subprocess.run(cmd, input=text, capture_output=True, text=True, cwd=ctx.work)
        if r.returncode or r.stderr.strip():
            out.append(f"{problems_title} {c['id']}: rc {r.returncode}: "
                       f"{' | '.join(r.stderr.strip().splitlines()[:3])[:400]}")
    return out
