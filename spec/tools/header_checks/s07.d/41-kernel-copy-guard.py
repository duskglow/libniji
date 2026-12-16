"""Kernel UAPI fallbacks keyed on what the kernel's header defines, not on its include guard (header_checks/s07.d/,
loaded after s07.py by spec/tools/header_check.py; header_checks/README.md).

No spec clause: black-box probes of the reference (D-X.117). <sys/stat.h>, <sys/rseq.h> and <netinet/in.h> define a
structure of their own only where the kernel's <linux/stat.h>, <linux/rseq.h> or <linux/in6.h> has not defined it.
A copy of the kernel's header outside the installed tree (the kernel source tree's tools/include/uapi, which the
kernel's tools put on the include path before the C library's headers) keeps the kernel's source guard
(_UAPI_LINUX_STAT_H), so a test on the installed guard name misses it and both definitions arrive (libbpf: redefinition
of struct statx). The keys: STATX_TYPE (every <linux/stat.h> that defines struct statx defines it; the reference's key,
probe), the result of <sys/rseq.h>'s own __has_include include (<linux/rseq.h> defines no macro; the reference's key,
probe), s6_addr (<linux/in6.h> defines it with struct in6_addr).
"""
import os
import re
import subprocess

from header_check import deprecation_flags, kernel_flags

problems_title = "kernel copy guard"
# Preprocessor conditionals that name a kernel header's include guard (_LINUX_STAT_H, _UAPI_LINUX_STAT_H,
# __ASM_GENERIC_SOCKET_H, _ASM_X86_STAT_H, __LINUX_..._H).
GUARD = re.compile(r"^\s*#\s*(?:if|ifdef|ifndef|elif)\b.*?\b(_{1,2}(?:UAPI_)?(?:LINUX|ASM)_[A-Z0-9_]*_H)\b")
CONFIGS = ("c17", "gnu17", "gnu", "cxx17")
TYPES = "#include <linux/types.h>\n"
# Minimal stand-ins of the kernel's headers as its source tree spells them (the UAPI layouts; guards _UAPI_*).
COPIES = {
    "linux/stat.h": "#ifndef _UAPI_LINUX_STAT_H\n#define _UAPI_LINUX_STAT_H\n" + TYPES +
    "struct statx_timestamp { __s64 tv_sec; __u32 tv_nsec; __s32 __reserved; };\n"
    "struct statx { __u32 stx_mask; __u32 stx_blksize; __u64 stx_attributes; __u32 stx_nlink; __u32 stx_uid;\n"
    "  __u32 stx_gid; __u16 stx_mode; __u16 __spare0[1]; __u64 stx_ino; __u64 stx_size; __u64 stx_blocks;\n"
    "  __u64 stx_attributes_mask; struct statx_timestamp stx_atime, stx_btime, stx_ctime, stx_mtime;\n"
    "  __u32 stx_rdev_major; __u32 stx_rdev_minor; __u32 stx_dev_major; __u32 stx_dev_minor; __u64 stx_mnt_id;\n"
    "  __u32 stx_dio_mem_align; __u32 stx_dio_offset_align; __u64 __spare3[12]; };\n"
    "#define STATX_TYPE 0x00000001U\n#define STATX_MODE 0x00000002U\n#define STATX_BASIC_STATS 0x000007ffU\n#endif\n",
    "linux/rseq.h": "#ifndef _UAPI_LINUX_RSEQ_H\n#define _UAPI_LINUX_RSEQ_H\n" + TYPES +
    "enum rseq_cpu_id_state { RSEQ_CPU_ID_UNINITIALIZED = -1, RSEQ_CPU_ID_REGISTRATION_FAILED = -2 };\n"
    "enum rseq_flags { RSEQ_FLAG_UNREGISTER = (1 << 0) };\n"
    "enum rseq_cs_flags_bit { RSEQ_CS_FLAG_NO_RESTART_ON_PREEMPT_BIT = 0, RSEQ_CS_FLAG_NO_RESTART_ON_SIGNAL_BIT = 1,\n"
    "  RSEQ_CS_FLAG_NO_RESTART_ON_MIGRATE_BIT = 2 };\n"
    "enum rseq_cs_flags { RSEQ_CS_FLAG_NO_RESTART_ON_PREEMPT = (1U << 0), RSEQ_CS_FLAG_NO_RESTART_ON_SIGNAL = (1U << 1),\n"
    "  RSEQ_CS_FLAG_NO_RESTART_ON_MIGRATE = (1U << 2) };\n"
    "struct rseq_cs { __u32 version; __u32 flags; __u64 start_ip; __u64 post_commit_offset; __u64 abort_ip; }\n"
    "  __attribute__ ((aligned (4 * sizeof (__u64))));\n"
    "struct rseq { __u32 cpu_id_start; __u32 cpu_id; __u64 rseq_cs; __u32 flags; __u32 node_id; __u32 mm_cid;\n"
    "  char end[]; } __attribute__ ((aligned (4 * sizeof (__u64))));\n#endif\n",
    "linux/in6.h": "#ifndef _UAPI_LINUX_IN6_H\n#define _UAPI_LINUX_IN6_H\n" + TYPES + "#include <linux/libc-compat.h>\n"
    "#if __UAPI_DEF_IN6_ADDR\nstruct in6_addr { union { __u8 u6_addr8[16];\n#if __UAPI_DEF_IN6_ADDR_ALT\n"
    "  __be16 u6_addr16[8]; __be32 u6_addr32[4];\n#endif\n  } in6_u;\n#define s6_addr in6_u.u6_addr8\n"
    "#if __UAPI_DEF_IN6_ADDR_ALT\n#define s6_addr16 in6_u.u6_addr16\n#define s6_addr32 in6_u.u6_addr32\n#endif\n};\n#endif\n"
    "#if __UAPI_DEF_SOCKADDR_IN6\nstruct sockaddr_in6 { unsigned short int sin6_family; __be16 sin6_port;\n"
    "  __be32 sin6_flowinfo; struct in6_addr sin6_addr; __u32 sin6_scope_id; };\n#endif\n"
    "#if __UAPI_DEF_IPV6_MREQ\nstruct ipv6_mreq { struct in6_addr ipv6mr_multiaddr; int ipv6mr_ifindex; };\n#endif\n"
    "#if __UAPI_DEF_IPV6_OPTIONS\n#define IPV6_ADD_MEMBERSHIP 20\n#define IPV6_DROP_MEMBERSHIP 21\n#endif\n#endif\n",
}
GNU = "#ifndef _GNU_SOURCE\n# define _GNU_SOURCE\n#endif\n"
# libniji header first: it includes the copy itself (stat, rseq) or keeps its own definitions (in6).
STAT_USE = ("int niji_probe (void)\n{\n  struct statx sx;\n  if (statx (AT_FDCWD, \"/\", 0, STATX_TYPE, &sx) != 0)\n    return 1;\n"
            "  return S_ISDIR (sx.stx_mode);\n}\n"
            "typedef char niji_mnt[__builtin_offsetof (struct statx, stx_mnt_id) == 144 && STATX_TYPE == 1 ? 1 : -1];\n")
RSEQ_USE = ("typedef char niji_cid[__builtin_offsetof (struct rseq, mm_cid) == 24 && sizeof (struct rseq) == 32 ? 1 : -1];\n"
            "typedef char niji_st[RSEQ_CPU_ID_UNINITIALIZED == -1 && RSEQ_CS_FLAG_NO_RESTART_ON_MIGRATE == 4 ? 1 : -1];\n")
IN6_KERNEL = ("int niji_in6 (struct sockaddr_in6 *s, struct ipv6_mreq *m)\n{\n  m->ipv6mr_ifindex = 0;\n"
              "  return s->sin6_addr.s6_addr[0] + IN6_IS_ADDR_LOOPBACK (&s->sin6_addr);\n}\n"
              "typedef char niji_mem[IPV6_ADD_MEMBERSHIP == 20 && IPV6_DROP_MEMBERSHIP == 21 ? 1 : -1];\n")
IN6_OWN = ("int niji_in6 (struct sockaddr_in6 *s, struct ipv6_mreq *m)\n{\n  m->ipv6mr_interface = 0;\n"
           "  return s->sin6_addr.s6_addr[0] + IN6_IS_ADDR_LOOPBACK (&s->sin6_addr);\n}\n")
STAT_INC = "#include <sys/stat.h>\n#include <fcntl.h>\n"
UNITS = [
    ("stat, copy first", GNU + "#include <linux/stat.h>\n" + STAT_INC + STAT_USE),
    ("stat, sys/stat.h first", GNU + STAT_INC + "#include <linux/stat.h>\n" + STAT_USE),
    ("rseq, copy first", "#include <linux/rseq.h>\n#include <sys/rseq.h>\n" + RSEQ_USE),
    ("rseq, sys/rseq.h first", "#include <sys/rseq.h>\n#include <linux/rseq.h>\n" + RSEQ_USE),
    ("in6, copy first", "#include <linux/in6.h>\n#include <netinet/in.h>\n" + IN6_KERNEL),
    ("in6, netinet/in.h first", "#include <netinet/in.h>\n#include <linux/in6.h>\n" + IN6_OWN),
]


def guard_keys(root):
    """(path:line, guard) for every conditional under `root` that names a kernel header's include guard."""
    out = []
    for d, _, files in os.walk(root):
        for f in sorted(files):
            p = os.path.join(d, f)
            with open(p, errors="replace") as fh:
                for n, line in enumerate(fh, 1):
                    m = GUARD.match(line)
                    if m:
                        out.append((f"{os.path.relpath(p, root)}:{n}", m.group(1)))
    return out


def problems(ctx):
    """No shipped header keys a definition on a kernel header's include guard (the guard differs between copies of
    the same header). With _UAPI_-guarded copies of <linux/stat.h>, <linux/rseq.h> and <linux/in6.h> first on the
    include path (-I, as the kernel's tools put tools/include/uapi), in either include order, C and C++, -Wall -Wextra
    -Werror: each unit compiles and the copy's definitions are the ones in force (stx_mnt_id, mm_cid, ipv6mr_ifindex
    and the copy's IPV6_ADD_MEMBERSHIP where the copy came first). Defects: a fallback keyed on a guard name (a
    redefinition of struct statx, enum rseq_cpu_id_state or struct in6_addr), a key that misses the copy."""
    out = [f"kernel copy guard {where}: conditional on the kernel include guard {g}" for where, g in guard_keys(ctx.inc)]
    if not os.path.isfile(os.path.join(os.environ.get("NIJI_UAPI") or "/usr/include", "linux/libc-compat.h")):
        print("skip kernel copy guard units: no kernel UAPI headers (linux/types.h, linux/libc-compat.h) on this host")
        return out
    copy = os.path.join(ctx.work, "kernel-copy-guard-s07")
    os.makedirs(os.path.join(copy, "linux"), exist_ok=True)
    for path, text in COPIES.items():
        with open(os.path.join(copy, path), "w") as fh:
            fh.write(text)
    gccinc = subprocess.run(["gcc", "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
    lang = {c["id"]: c for c in ctx.cfgs}
    for cid in (c for c in CONFIGS if c in ctx.ids):
        cxx = lang[cid]["language"] == "c++"
        flags = lang[cid]["flags"].split()
        for what, text in UNITS:
            cmd = ["g++" if cxx else "gcc", *flags, "-nostdinc", "-I", copy, "-isystem", ctx.inc, "-isystem", gccinc,
                   *kernel_flags(ctx.work), "-fsyntax-only", "-Wall", "-Wextra", "-Werror", *deprecation_flags(flags),
                   "-x", "c++" if cxx else "c", "-"]
            r = subprocess.run(cmd, input=text, capture_output=True, text=True)
            if r.returncode:
                why = " | ".join(r.stderr.strip().splitlines()[:3])[:400]
                out.append(f"kernel copy guard {what} {cid}: {why}")
    return out
