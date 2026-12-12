#!/usr/bin/env python3
"""IQUOTE (HEADERS-H2PH-TRANSLATABLE): which file <sys/stat.h>, <sys/prctl.h>, <sys/rseq.h> and <sys/socket.h> take
for their kernel UAPI header when an -iquote directory holds one of that name.

No spec clause: the expectations are black-box probes of the reference system (`-iquote` directory of stand-ins
that `#error`, `_GNU_SOURCE`, gcc and g++; HEADERS-H2PH-TRANSLATABLE):

* A, kernel headers reachable through the system directories: <sys/stat.h> takes the -iquote linux/stat.h; the
  other three take the system's (the stand-in is not read);
* B, kernel headers only in the -iquote directory: <sys/stat.h> takes it; the other three stop with the kernel
  header's "No such file or directory".

libniji's headers test for the kernel header with `__has_include ("...")` (perl's h2ph translates a string operand),
which searches the -iquote directories; <sys/stat.h> then includes it in the same form, the other three in angle
brackets. A is skipped, with the reason printed, where the build host has no kernel UAPI headers; B is skipped, with
the reason printed, where the include directory ships them itself (a coexist tree: its linux/prctl.h), since there the
kernel headers are never only in the -iquote directory.
"""
import os
import subprocess

problems_title = "kernel header via -iquote"
KERNEL = {"sys/stat.h": "linux/stat.h", "sys/prctl.h": "linux/prctl.h", "sys/rseq.h": "linux/rseq.h",
          "sys/socket.h": "asm/socket.h"}
QUOTED = {"sys/stat.h"}  # takes the -iquote file


def outcome(cc, lang, inc, extra, quote, header):
    src = f"#include <{header}>\n"
    r = subprocess.run([cc, "-D_GNU_SOURCE", "-x", lang, "-fsyntax-only", "-nostdinc", "-isystem", inc, *extra,
                        "-iquote", quote, "-"], input=src, capture_output=True, text=True)
    if "IQUOTE_TAKEN" in r.stderr:
        return "taken"
    if r.returncode == 0:
        return "system"
    if f"{KERNEL[header]}: No such file or directory" in r.stderr:
        return "missing"
    return "error: " + next((ln for ln in r.stderr.splitlines() if "error" in ln), f"rc {r.returncode}")


def problems(ctx):
    from header_check import kernel_dir
    quote = os.path.join(ctx.work, "iquote-standins")
    for h in KERNEL.values():
        os.makedirs(os.path.dirname(os.path.join(quote, h)), exist_ok=True)
        with open(os.path.join(quote, h), "w") as f:
            f.write(f"#error IQUOTE_TAKEN {h}\n")
    gccinc = subprocess.run(["gcc", "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
    kern = kernel_dir(ctx.work)
    host_kernel = os.path.isfile(os.path.join(kern, "linux", "prctl.h"))
    cases = []
    if os.path.isfile(os.path.join(ctx.inc, "linux", "prctl.h")):
        # The tree ships the kernel UAPI headers itself (a coexist include tree): they are always reachable through
        # the system directories, so only case A applies; B would find the tree's own kernel header, rightly.
        cases.append(("A", ["-isystem", kern] if host_kernel else []))
        print(f"NOTE iquote: case B skipped: {ctx.inc} ships the kernel UAPI headers (linux/prctl.h)")
    elif host_kernel:
        cases = [("A", ["-isystem", kern]), ("B", [])]
    else:
        cases = [("B", [])]
        print("NOTE iquote: case A skipped: the build host has no kernel UAPI headers (linux/prctl.h)")
    fails = []
    for case, kflags in cases:
        for cc, lang in (("gcc", "c"), ("g++", "c++")):
            for header in KERNEL:
                want = "taken" if header in QUOTED else ("system" if case == "A" else "missing")
                got = outcome(cc, lang, ctx.inc, ["-isystem", gccinc, *kflags], quote, header)
                if got != want:
                    fails.append(f"kernel header via -iquote {case} {cc} {header}: {got}, expected {want}")
    return fails
