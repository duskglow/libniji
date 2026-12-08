"""Slice 9 checks: every system call name of the build's kernel headers has its SYS_ name in sys/syscall.h
(header_checks/s09.d/, loaded after s09.py by spec/tools/header_check.py; header_checks/README.md)."""
import re
import subprocess

from header_check import kernel_flags

# `--only` with a regex matching this runs problems() too (header_check.py; the plants' command).
problems_title = "sys/syscall.h names every kernel __NR_"
NR = re.compile(r"^#define __NR_([A-Za-z0-9_]+) ", re.M)
MISSING = re.compile(r"niji_missing_SYS_([A-Za-z0-9_]+)")


def kernel_names(work):
    """The __NR_ names the kernel UAPI header <asm/unistd.h> of this build defines (its macro list, kernel headers
    only: -nostdinc, no C library directory)."""
    gccinc = subprocess.run(["gcc", "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
    r = subprocess.run(["gcc", "-nostdinc", "-isystem", gccinc, *kernel_flags(work), "-E", "-dM", "-x", "c", "-"],
                       input="#include <asm/unistd.h>\n", capture_output=True, text=True, cwd=work)
    if r.returncode:
        return None, " | ".join(r.stderr.strip().splitlines()[:3])[:400]
    return sorted(set(NR.findall(r.stdout))), None


def body(names):
    """A program that includes <sys/syscall.h> and names, with an #error, each kernel name without its SYS_ name."""
    b = ["#include <sys/syscall.h>"]
    b += [f"#ifndef SYS_{n}\n#error niji_missing_SYS_{n}\n#endif" for n in names]
    return "\n".join(b) + "\nint niji_check_tu;\n"


def problems(ctx):
    """No spec clause (ruling #9187, HEADERS-SYS-SYSCALL-UNCOND: SYS_<name> whenever the kernel headers define
    __NR_<name>; HEADERS-LSEEK-AND-SYSCALL-NAMES): with the kernel UAPI headers the units use ($NIJI_UAPI, else the
    build host's), each __NR_<name> <asm/unistd.h> defines has SYS_<name> after <sys/syscall.h>, C and C++. A name the
    generator's table (spec/abi/syscalls.tsv) lacks fails here, with the command that adds it."""
    names, err = kernel_names(ctx.work)
    if names is None:
        return [f"{problems_title}: the kernel's <asm/unistd.h> did not preprocess: {err}"]
    if not names:
        return [f"{problems_title}: the kernel's <asm/unistd.h> defines no __NR_ name"]
    gccinc = subprocess.run(["gcc", "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
    text = body(names)
    out = []
    for cc, lang in (("gcc", "c"), ("g++", "c++")):
        cmd = [cc, "-nostdinc", "-isystem", ctx.inc, "-isystem", gccinc, *kernel_flags(ctx.work),
               "-fsyntax-only", "-Wall", "-Werror", "-x", lang, "-"]
        r = subprocess.run(cmd, input=text, capture_output=True, text=True, cwd=ctx.work)
        missing = sorted(set(MISSING.findall(r.stderr)))
        if missing:
            out.append(f"{problems_title} ({lang}): the kernel headers define __NR_ for {len(missing)} name(s) "
                       f"<sys/syscall.h> gives no SYS_: {', '.join(missing)[:400]}; add them with "
                       "`python3 spec/tools/syscall_table.py --uapi <kernel include dir>`, then `cargo xtask headers-gen`")
        elif r.returncode or r.stderr.strip():
            out.append(f"{problems_title} ({lang}): rc {r.returncode}: {' | '.join(r.stderr.strip().splitlines()[:3])[:400]}")
    return out
