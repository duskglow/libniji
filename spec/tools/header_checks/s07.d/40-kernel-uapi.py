"""Slice 7 checks: the kernel's UAPI definitions behind <sys/stat.h>, <sys/prctl.h> and <sys/socket.h>
(header_checks/s07.d/, loaded after s07.py by spec/tools/header_check.py; header_checks/README.md).

No spec clause: black-box probes of the reference with the kernel's 6.8 and 6.12 UAPI headers and with them hidden
(HEADERS-STATX-KERNEL). Where the kernel's header is reachable the reference includes it: <linux/stat.h> from
<sys/stat.h> where statx is declared, <linux/prctl.h> from <sys/prctl.h> in every configuration, <asm/socket.h> from
<sys/socket.h> where __USE_MISC is defined (SOCKET_CONFIGS). Its definitions are then the ones in force, so a newer
kernel's names come through (xfsprogs 6.13 reads stx_atomic_write_unit_min, which 6.12's <linux/stat.h> has). Without
the kernel's header libniji's own definitions stand in (the reference's struct statx then: FALLBACK).
"""
import os
import subprocess

from header_check import deprecation_flags, expand

# The configurations in which the reference's <sys/socket.h> includes <asm/socket.h> (__USE_MISC; probe q0).
SOCKET_CONFIGS = {"bsd", "default", "dynstack", "fob64", "fortify1", "fortify2", "fortify3", "gnu", "gnu17", "gnu2x",
                  "lfs64", "reentrant", "svid", "time64", "cxx98", "cxx11", "cxx14", "cxx17", "cxx20", "cxx23"}
# The reference's struct statx without <linux/stat.h>: member -> (offset, type); 256 bytes, 8-aligned, 42 scalars
# (C++ aggregate initialisation), struct statx_timestamp 16 bytes of 3 scalars (probe p1).
FALLBACK = {"stx_mask": (0, "unsigned int"), "stx_blksize": (4, "unsigned int"), "stx_attributes": (8, "unsigned long"),
            "stx_nlink": (16, "unsigned int"), "stx_uid": (20, "unsigned int"), "stx_gid": (24, "unsigned int"),
            "stx_mode": (28, "unsigned short"), "stx_ino": (32, "unsigned long"), "stx_size": (40, "unsigned long"),
            "stx_blocks": (48, "unsigned long"), "stx_attributes_mask": (56, "unsigned long"),
            "stx_atime": (64, "struct statx_timestamp"), "stx_btime": (80, "struct statx_timestamp"),
            "stx_ctime": (96, "struct statx_timestamp"), "stx_mtime": (112, "struct statx_timestamp"),
            "stx_rdev_major": (128, "unsigned int"), "stx_rdev_minor": (132, "unsigned int"),
            "stx_dev_major": (136, "unsigned int"), "stx_dev_minor": (140, "unsigned int")}
HIDDEN = {"linux": ("stat.h", "prctl.h"), "asm": ("socket.h",), "asm-generic": ()}
# Stand-ins for a newer kernel's headers, with names the build host's kernel headers may lack (6.12's).
STUBS = {
    "linux/stat.h": "#ifndef _LINUX_STAT_H\n#define _LINUX_STAT_H\n"
                    "struct statx_timestamp { long long tv_sec; unsigned int tv_nsec; int __reserved; };\n"
                    "struct statx { unsigned int stx_mask; unsigned int stx_atomic_write_unit_min;\n"
                    "  struct statx_timestamp stx_btime; unsigned long long __spare3[29]; };\n"
                    "#define STATX_TYPE 0x00000001U\n#define STATX_WRITE_ATOMIC 0x00010000U\n#endif\n",
    "linux/prctl.h": "#ifndef _LINUX_PRCTL_H\n#define _LINUX_PRCTL_H\n#define PR_RISCV_SET_ICACHE_FLUSH_CTX 71\n#endif\n",
    "asm/socket.h": "#ifndef __ASM_GENERIC_SOCKET_H\n#define __ASM_GENERIC_SOCKET_H\n#define SO_DEVMEM_LINEAR 78\n#endif\n",
}
problems_title = "kernel uapi without or newer"


def same(cxx, a, b):
    return f"__is_same ({a}, {b})" if cxx else f"__builtin_types_compatible_p ({a}, {b})"


def statx_shown(ctx):
    vis = {r["name"]: r["configs"] for r in ctx.vis if r["header"] == "sys/stat.h" and r["kind"] == "struct"}
    return expand(vis.get("statx", ""), ctx.ids)


def kernel_body(cid, cxx, stat):
    b = ["#include <sys/stat.h>", "#include <sys/prctl.h>", "#include <sys/socket.h>",
         "#ifndef _LINUX_PRCTL_H\n#error the kernel header linux/prctl.h not taken\n#endif",
         "int niji_mm (struct prctl_mm_map *m) { return (int) m->exe_fd + PR_SET_MM_MAP; }"]
    if cid in SOCKET_CONFIGS:
        b.append("#ifndef __ASM_GENERIC_SOCKET_H\n#error the kernel header asm/socket.h not taken\n#endif")
    else:
        b.append("#ifdef __ASM_GENERIC_SOCKET_H\n#error asm/socket.h taken outside __USE_MISC\n#endif")
    if stat:
        b += ["#ifndef _LINUX_STAT_H\n#error the kernel header linux/stat.h not taken\n#endif",
              "typedef char niji_mnt[__builtin_offsetof (struct statx, stx_mnt_id) == 144 ? 1 : -1];",
              f"typedef char niji_ino[{same(cxx, '__typeof__ (((struct statx *) 0)->stx_ino)', 'unsigned long long')} ? 1 : -1];",
              "typedef char niji_uniq[STATX_MNT_ID_UNIQUE == 0x4000 ? 1 : -1];"]
    else:
        b.append("#ifdef _LINUX_STAT_H\n#error linux/stat.h taken where statx is not declared\n#endif")
    return "\n".join(b) + "\n"


def units(ctx):
    """With the kernel's UAPI headers reachable (the build host's 6.8 or $NIJI_UAPI): the kernel's <linux/stat.h> is
    the definition of struct statx where statx is declared (its guard, stx_mnt_id at 144, its __u64 members,
    STATX_MNT_ID_UNIQUE) and is not included elsewhere; <linux/prctl.h> is included in every configuration (struct
    prctl_mm_map complete); <asm/socket.h> exactly in SOCKET_CONFIGS. Defects: libniji's own struct statx in force
    beside the kernel's (a newer kernel's members missing: xfsprogs does not build), the kernel's header taken in a
    strict configuration where the reference does not take it (its names leak), struct prctl_mm_map incomplete."""
    base = os.environ.get("NIJI_UAPI") or "/usr/include"
    if not all(os.path.isfile(os.path.join(base, h)) for h in ("linux/stat.h", "linux/prctl.h", "asm-generic/socket.h")):
        print("skip kernel uapi units: no kernel UAPI headers (linux/stat.h, linux/prctl.h) on this host")
        return []
    lang = {c["id"]: c["language"] for c in ctx.cfgs}
    shown = statx_shown(ctx)
    return [(cid, "kernel uapi taken sys/stat.h sys/prctl.h sys/socket.h", kernel_body(cid, lang[cid] == "c++", cid in shown))
            for cid in ctx.ids]


def fallback_body(cid, cxx, stat):
    b = ["#include <sys/stat.h>", "#include <sys/prctl.h>", "#include <sys/socket.h>",
         "#if defined _LINUX_STAT_H || defined _LINUX_PRCTL_H || defined __ASM_GENERIC_SOCKET_H\n"
         "#error a hidden kernel header taken\n#endif",
         "typedef char niji_pr[PR_SET_NAME == 15 && PR_GET_NAME == 16 ? 1 : -1];",
         "typedef char niji_so[SOL_SOCKET == 1 && SO_REUSEADDR == 2 && SO_KEEPALIVE == 9 ? 1 : -1];"]
    if stat:
        b += ["typedef char niji_sz[sizeof (struct statx) == 256 && __alignof__ (struct statx) == 8 ? 1 : -1];",
              "typedef char niji_tsz[sizeof (struct statx_timestamp) == 16 ? 1 : -1];",
              f"typedef char niji_tsec[{same(cxx, '__typeof__ (((struct statx_timestamp *) 0)->tv_sec)', 'long')} ? 1 : -1];",
              f"typedef char niji_tns[{same(cxx, '__typeof__ (((struct statx_timestamp *) 0)->tv_nsec)', 'unsigned int')} ? 1 : -1];",
              "#ifdef STATX_MNT_ID_UNIQUE\n#error STATX_MNT_ID_UNIQUE without the kernel header\n#endif",
              "typedef char niji_m[STATX_MNT_ID == 0x1000U && STATX_DIOALIGN == 0x2000U && STATX_BASIC_STATS == 0x7ffU ? 1 : -1];"]
        for m, (off, t) in FALLBACK.items():
            b.append(f"typedef char niji_{m}[__builtin_offsetof (struct statx, {m}) == {off} && "
                     f"{same(cxx, f'__typeof__ (((struct statx *) 0)->{m})', t)} ? 1 : -1];")
        if cxx:
            b.append("struct statx niji_x = {" + ", ".join(["0"] * 42) + "};")
            b.append("struct statx_timestamp niji_t = {0, 0, 0};")
    return "\n".join(b) + "\n"


def stub_body(cid, stat, kernel_first):
    k = ["#include <linux/prctl.h>", "#include <asm/socket.h>"] + (["#include <linux/stat.h>"] if stat else [])
    s = ["#include <sys/stat.h>", "#include <sys/prctl.h>", "#include <sys/socket.h>"]
    b = (k + s if kernel_first else s) + ["typedef char niji_pr[PR_RISCV_SET_ICACHE_FLUSH_CTX == 71 && PR_SET_NAME == 15 ? 1 : -1];"]
    if cid in SOCKET_CONFIGS or kernel_first:
        b.append("typedef char niji_so[SO_DEVMEM_LINEAR == 78 && SO_REUSEADDR == 2 ? 1 : -1];")
    else:
        b.append("#ifdef SO_DEVMEM_LINEAR\n#error asm/socket.h taken outside __USE_MISC\n#endif")
    if stat:
        b += ["unsigned niji_xfs (struct statx *s) { return s->stx_atomic_write_unit_min + STATX_WRITE_ATOMIC; }",
              "typedef char niji_sx[sizeof (struct statx) == 256 && STATX_BASIC_STATS == 0x7ffU ? 1 : -1];"]
    if not kernel_first:
        b += k
    return "\n".join(b) + "\n"


def tree(ctx, name, stubs):
    """A kernel UAPI directory `name` under the work directory: the build host's (or $NIJI_UAPI's) linux, asm and
    asm-generic entries as links, without the HIDDEN files, plus `stubs` (path -> text)."""
    src_dir = os.environ.get("NIJI_UAPI")
    kern = os.path.join(ctx.work, name)
    for d, hide in HIDDEN.items():
        os.makedirs(os.path.join(kern, d), exist_ok=True)
        for base in ([src_dir] if src_dir else ["/usr/include", "/usr/include/x86_64-linux-gnu"]):
            src = os.path.join(base, d)
            if os.path.isdir(src):
                for f in os.listdir(src):
                    if f not in hide and not os.path.lexists(os.path.join(kern, d, f)):
                        os.symlink(os.path.join(src, f), os.path.join(kern, d, f))
    for path, text in stubs.items():
        with open(os.path.join(kern, path), "w") as fh:
            fh.write(text)
    return kern


def problems(ctx):
    """With the kernel's <linux/stat.h>, <linux/prctl.h> and <asm/socket.h> hidden (a kernel UAPI directory without
    them; an include directory's own linux, asm and asm-generic entries hidden too), in every configuration, C and C++:
    the three headers compile, take no kernel guard, keep their own PR_*, SO_* and STATX_* values, and struct statx
    has the reference's fallback shape (FALLBACK; exactly 42 scalars in C++; no STATX_MNT_ID_UNIQUE). With stand-ins
    of a newer kernel's headers (STUBS) in either include order, their names come through (stx_atomic_write_unit_min,
    STATX_WRITE_ATOMIC, PR_RISCV_SET_ICACHE_FLUSH_CTX, SO_DEVMEM_LINEAR where __USE_MISC) beside libniji's own
    definitions of the names they lack. Defects: a header that needs the kernel's (a compile failure without it), a
    fallback layout or member type that differs from the reference's, libniji's own struct statx beside a newer
    kernel's (Yohane's xfsprogs failure), a redefinition in either order."""
    gccinc = subprocess.run(["gcc", "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
    hidden = tree(ctx, "kernel-uapi-hidden-s07", {})
    stub = tree(ctx, "kernel-uapi-stub-s07", STUBS)
    inc = ctx.inc
    uapi = [d for d in ("linux", "asm", "asm-generic") if os.path.lexists(os.path.join(ctx.inc, d))]
    if uapi:
        inc = os.path.join(ctx.work, "include-no-kernel-uapi-s07")
        os.makedirs(inc, exist_ok=True)
        for f in os.listdir(ctx.inc):
            if f not in uapi and not os.path.lexists(os.path.join(inc, f)):
                os.symlink(os.path.join(ctx.inc, f), os.path.join(inc, f))
    lang = {c["id"]: c for c in ctx.cfgs}
    shown = statx_shown(ctx)
    # A configuration features.h rejects (levels.tsv `reject`: _TIME_BITS=64 alone) compiles no unit.
    rejected = {r["id"] for r in ctx.rows("headers/levels.tsv") if r["reject"] == "1"}
    out = []
    for cid in (c for c in ctx.ids if c not in rejected):
        cxx = lang[cid]["language"] == "c++"
        stat = cid in shown
        cases = [("without", hidden, fallback_body(cid, cxx, stat), True),
                 ("newer, sys first", stub, stub_body(cid, stat, False), True),
                 ("newer, kernel first", stub, stub_body(cid, stat, True), True)]
        if cxx and stat:
            cases.append(("without, 43 scalars", hidden, "#include <sys/stat.h>\nstruct statx niji_x = {"
                          + ", ".join(["0"] * 43) + "};\n", False))
        for what, kern, text, ok in cases:
            cmd = ["g++" if cxx else "gcc", *lang[cid]["flags"].split(), "-nostdinc", "-isystem", inc, "-isystem", gccinc,
                   "-isystem", kern, "-fsyntax-only", "-Wall", "-Wextra", "-Werror",
                   *deprecation_flags(lang[cid]["flags"].split()), "-x", "c++" if cxx else "c", "-"]
            r = subprocess.run(cmd, input=text, capture_output=True, text=True)
            if (r.returncode == 0) != ok:
                why = " | ".join(r.stderr.strip().splitlines()[:3])[:400] if r.returncode else "compiles, expected to fail"
                out.append(f"kernel uapi {what} {cid}: {why}")
    return out
