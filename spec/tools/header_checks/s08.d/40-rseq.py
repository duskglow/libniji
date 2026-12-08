"""Slice 8 checks: rseq (header_checks/s08.d/, loaded after s08.py by spec/tools/header_check.py;
header_checks/README.md)."""
import os
import subprocess

from header_check import deprecation_flags, expand

OBJECTS = {"__rseq_offset": "const long", "__rseq_size": "const unsigned int", "__rseq_flags": "const unsigned int"}
VALUES = {"RSEQ_CPU_ID_UNINITIALIZED": -1, "RSEQ_CPU_ID_REGISTRATION_FAILED": -2, "RSEQ_FLAG_UNREGISTER": 1,
          "RSEQ_CS_FLAG_NO_RESTART_ON_PREEMPT_BIT": 0, "RSEQ_CS_FLAG_NO_RESTART_ON_SIGNAL_BIT": 1,
          "RSEQ_CS_FLAG_NO_RESTART_ON_MIGRATE_BIT": 2, "RSEQ_CS_FLAG_NO_RESTART_ON_PREEMPT": 1,
          "RSEQ_CS_FLAG_NO_RESTART_ON_SIGNAL": 2, "RSEQ_CS_FLAG_NO_RESTART_ON_MIGRATE": 4}
# Without <linux/rseq.h>: member -> (offset, type), black-box probe of the reference (HEADERS-STAGE2-GAPS-R).
FALLBACK = {"rseq": {"cpu_id_start": (0, "unsigned int"), "cpu_id": (4, "unsigned int"), "rseq_cs": (8, "unsigned long"),
                     "flags": (16, "unsigned int")},
            "rseq_cs": {"version": (0, "unsigned int"), "flags": (4, "unsigned int"), "start_ip": (8, "unsigned long"),
                        "post_commit_offset": (16, "unsigned long"), "abort_ip": (24, "unsigned long")}}
# `--only` with a regex matching this runs problems() too (header_check.py; the plants' command).
problems_title = "rseq without <linux/rseq.h>"


def body(cxx, kernel):
    same = (lambda a, b: f"__is_same ({a}, {b})") if cxx else (lambda a, b: f"__builtin_types_compatible_p ({a}, {b})")
    b = ["#include <sys/rseq.h>"]
    b += [f"typedef char niji_{o}[{same(f'__typeof__ (&{o})', t + ' *')} ? 1 : -1];" for o, t in OBJECTS.items()]
    b += [f"typedef char niji_{n}[({n}) == {v} ? 1 : -1];" for n, v in VALUES.items()]
    b += [f"#ifdef {n}\n#error {n} is a macro\n#endif" for n in VALUES]
    b += [f"typedef char niji_sz_{t}[sizeof (struct {t}) == 32 && __alignof__ (struct {t}) == 32 ? 1 : -1];" for t in FALLBACK]
    if kernel:
        b += ["#ifndef _LINUX_RSEQ_H\n#error the kernel header linux/rseq.h not taken\n#endif",
              "typedef char niji_k[__builtin_offsetof (struct rseq, mm_cid) == 24 ? 1 : -1];"]
    else:
        b += ["#if defined _LINUX_RSEQ_H || defined __LITTLE_ENDIAN\n#error kernel names without <linux/rseq.h>\n#endif"]
        for tag, ms in FALLBACK.items():
            for m, (off, t) in ms.items():
                b.append(f"typedef char niji_{tag}_{m}[__builtin_offsetof (struct {tag}, {m}) == {off} && "
                         f"{same(f'__typeof__ (((struct {tag} *) 0)->{m})', t)} ? 1 : -1];")
        if cxx:
            b.append("struct rseq niji_r = {0, 0, 0, 0}; struct rseq_cs niji_c = {0, 0, 0, 0, 0};")
    return "\n".join(b) + "\n"


def units(ctx):
    """No spec clause (black-box probe of the reference, HEADERS-STAGE2-GAPS-R; llvm-19's llvm-exegesis reads
    __rseq_size and __rseq_offset and passes RSEQ_FLAG_UNREGISTER): with the kernel's UAPI headers reachable, where
    visibility.tsv shows __rseq_offset in <sys/rseq.h>, (1) the three registration objects are declared with the
    reference's types (const included), (2) the kernel's <linux/rseq.h> is the definition taken (its guard, its
    struct rseq with mm_cid), (3) the rseq enumerators have the kernel's values and are not macros. Defects: an object
    missing or not const (a program that assigns compiles), a struct of libniji's own beside the kernel's (P8 covers
    both include orders), an enumerator value that differs from the kernel's."""
    lang = {c["id"]: c["language"] for c in ctx.cfgs}
    shown = expand({r["name"]: r["configs"] for r in ctx.vis if r["header"] == "sys/rseq.h"}.get("__rseq_offset", ""), ctx.ids)
    return [(cid, "rseq kernel definitions sys/rseq.h", body(lang[cid] == "c++", True)) for cid in ctx.ids if cid in shown]


def problems(ctx):
    """No spec clause (black-box probe, as units): with <linux/rseq.h> not reachable (a kernel UAPI directory without
    it; an include directory's own linux, asm and asm-generic entries hidden), in every configuration that shows __rseq_offset, C and C++: the objects and enumerators as above, struct rseq
    and struct rseq_cs with the reference's fallback members, offsets and types (32 bytes, 32-aligned), and neither
    _LINUX_RSEQ_H nor __LITTLE_ENDIAN defined. Defects: the header needs the kernel's header (a compile failure),
    a fallback layout that differs from the kernel's (the loader's registered area misread), kernel names shown."""
    gccinc = subprocess.run(["gcc", "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
    src_dir = os.environ.get("NIJI_UAPI")
    kern = os.path.join(ctx.work, "kernel-uapi-no-rseq")
    os.makedirs(os.path.join(kern, "linux"), exist_ok=True)
    for d in ("linux", "asm-generic", "asm"):
        for base in ([src_dir] if src_dir else ["/usr/include", "/usr/include/x86_64-linux-gnu"]):
            src = os.path.join(base, d)
            if not os.path.isdir(src):
                continue
            if d != "linux":
                if not os.path.lexists(os.path.join(kern, d)):
                    os.symlink(src, os.path.join(kern, d))
                continue
            for f in os.listdir(src):
                if f != "rseq.h" and not os.path.lexists(os.path.join(kern, d, f)):
                    os.symlink(os.path.join(src, f), os.path.join(kern, d, f))
    # An include directory that carries the kernel's UAPI directories itself (the coexist flavour links linux, asm
    # and asm-generic to the system's) would reach <linux/rseq.h> through them: compile against a view of it
    # without those entries, so the kernel directory above is the only kernel UAPI the header sees.
    inc = ctx.inc
    uapi = [d for d in ("linux", "asm", "asm-generic") if os.path.lexists(os.path.join(ctx.inc, d))]
    if uapi:
        inc = os.path.join(ctx.work, "include-no-kernel-uapi")
        os.makedirs(inc, exist_ok=True)
        for f in os.listdir(ctx.inc):
            if f not in uapi and not os.path.lexists(os.path.join(inc, f)):
                os.symlink(os.path.join(ctx.inc, f), os.path.join(inc, f))
    lang = {c["id"]: c for c in ctx.cfgs}
    shown = expand({r["name"]: r["configs"] for r in ctx.vis if r["header"] == "sys/rseq.h"}.get("__rseq_offset", ""), ctx.ids)
    out = []
    for cid in ctx.ids:
        if cid not in shown:
            continue
        cxx = lang[cid]["language"] == "c++"
        cmd = ["g++" if cxx else "gcc", *lang[cid]["flags"].split(), "-nostdinc", "-isystem", inc, "-isystem", gccinc,
               "-isystem", kern, "-fsyntax-only", "-Wall", "-Wextra", "-Werror",
               *deprecation_flags(lang[cid]["flags"].split()), "-x", "c++" if cxx else "c", "-"]
        r = subprocess.run(cmd, input=body(cxx, False), capture_output=True, text=True)
        if r.returncode:
            out.append(f"rseq without <linux/rseq.h> sys/rseq.h {cid}: {' | '.join(r.stderr.strip().splitlines()[:3])[:400]}")
    return out
