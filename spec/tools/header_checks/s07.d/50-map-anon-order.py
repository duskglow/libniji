"""Slice 7 checks: MAP_ANONYMOUS and MAP_ANON in <sys/mman.h> whatever the program defined first (header_checks/s07.d/,
loaded after s07.py by spec/tools/header_check.py; header_checks/README.md).

No spec clause (XSH <sys/mman.h> names MAP_ANONYMOUS only): the reference's verdicts, black-box probe (libniji#33; mesa
25.0.7's rtasm_execmem.c defines MAP_ANONYMOUS as MAP_ANON before the header). Each row is a program's text before
<sys/mman.h>; after the header, and again with <linux/mman.h> after it, both names are 32 in `#if` and in
`_Static_assert` (-std=gnu17 and -std=c11, -w). Without kernel headers, `-Wall -Wextra -Wsystem-headers` gives the
reference's number of warnings: none where the program's text is the header's own spelling (MAP_ANONYMOUS 0x20,
MAP_ANON MAP_ANONYMOUS), one redefinition otherwise. Defects: either name under `#ifndef` (the two expand into each
other, or the program's 99 stays), another spelling (a redefinition warning where the reference has none).
<sys/mman.h> and <linux/mman.h> in one unit, either order, `-Wall -Wextra -Wsystem-headers`: the names redefined are
the reference's, name for name (compared live: the set depends on the host's kernel headers). Defects: a name in
another text than the kernel's where the reference has the kernel's, or under `#ifndef` where the reference's
definition replaces the kernel's. Likewise <fcntl.h> and <asm-generic/fcntl.h> for F_GETLK, F_SETLK and F_SETLKW
(one group under F_GETLK in the reference: the kernel's three first, none is redefined).
"""
import os
import re
import subprocess

import form
from header_check import kernel_dir

problems_title = "map-anon-order"

# (row, program text before the header, warnings under -Wsystem-headers in the reference)
ROWS = [
    ("none", "", 0),
    ("MAP_ANONYMOUS as MAP_ANON", "#define MAP_ANONYMOUS MAP_ANON", 1),
    ("MAP_ANON as MAP_ANONYMOUS", "#define MAP_ANON MAP_ANONYMOUS", 0),
    ("both as each other", "#define MAP_ANON MAP_ANONYMOUS\n#define MAP_ANONYMOUS MAP_ANON", 1),
    ("MAP_ANONYMOUS 0x20", "#define MAP_ANONYMOUS 0x20", 0),
    ("MAP_ANONYMOUS 32", "#define MAP_ANONYMOUS 32", 1),
    ("MAP_ANONYMOUS 99", "#define MAP_ANONYMOUS 99", 1),
    ("MAP_ANON 99", "#define MAP_ANON 99", 1),
    ("MAP_ANON 0x20", "#define MAP_ANON 0x20", 1),
    ("linux/mman.h first", "#include <linux/mman.h>", None),
    ("linux/mman.h, then MAP_ANONYMOUS as MAP_ANON", "#include <linux/mman.h>\n#define MAP_ANONYMOUS MAP_ANON", None),
]
BODY = ("_Static_assert (MAP_ANONYMOUS == 32, \"\");\n_Static_assert (MAP_ANON == 32, \"\");\n"
        "#if MAP_ANONYMOUS != 32 || MAP_ANON != 32\n#error \"not 32\"\n#endif\n")


def problems(ctx):
    gccinc = subprocess.run(["gcc", "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
    kern = kernel_dir(ctx.work)
    src = os.path.join(ctx.work, "map-anon-order.c")
    fails = []
    for row, pre, warns in ROWS:
        for post in ("", "#include <linux/mman.h>\n"):
            for std in ("-std=gnu17", "-std=c11"):
                with open(src, "w") as f:
                    f.write(pre + "\n#include <sys/mman.h>\n" + post + BODY)
                base = ["gcc", std, "-nostdinc", "-isystem", ctx.inc, "-isystem", gccinc, "-isystem", kern,
                        "-fsyntax-only", "-fdiagnostics-plain-output", src]
                p = subprocess.run(base + ["-w"], capture_output=True, text=True, stdin=subprocess.DEVNULL)
                if p.returncode:
                    fails.append(f"map-anon-order: {row}{', linux/mman.h after' if post else ''} {std}: a name is not 32")
                if warns is None or post:
                    continue
                p = subprocess.run(base + ["-Wall", "-Wextra", "-Wsystem-headers"], capture_output=True, text=True,
                                   stdin=subprocess.DEVNULL)
                got = len(re.findall(r"^\S+:\d+:(?:\d+:)? warning:", p.stderr, re.M))
                if got != warns:
                    fails.append(f"map-anon-order: {row} {std}: {got} warnings under -Wsystem-headers, the reference {warns}")
    if not form.reference_compiles(ctx.work):
        print("NOTE map-anon-order: kernel-header pair skipped, the build host's C library headers do not compile")
        return fails
    pairs = [("sys/mman.h", "linux/mman.h", None), ("linux/mman.h", "sys/mman.h", None)]
    pairs += [(a, b, {"F_GETLK", "F_SETLK", "F_SETLKW"}) for a, b in (("fcntl.h", "asm-generic/fcntl.h"),
                                                                     ("asm-generic/fcntl.h", "fcntl.h"))]
    for first, second, only in pairs:
        with open(src, "w") as f:
            f.write(f"#include <{first}>\n#include <{second}>\n")
        flags = ["-D_GNU_SOURCE", "-fsyntax-only", "-fdiagnostics-plain-output", "-Wall", "-Wextra", "-Wsystem-headers", src]
        names = []
        for cmd in (["gcc"], ["gcc", "-nostdinc", "-isystem", ctx.inc, "-isystem", gccinc, "-isystem", kern]):
            p = subprocess.run(cmd + flags, capture_output=True, text=True, stdin=subprocess.DEVNULL)
            found = re.findall(r'^\S+:\d+:(?:\d+:)? warning: "(\w+)" redefined', p.stderr, re.M)
            names.append(sorted(n for n in found if only is None or n in only))
        if names[0] != names[1]:
            extra = sorted(set(names[1]) - set(names[0]))
            missing = sorted(set(names[0]) - set(names[1]))
            fails.append(f"map-anon-order: <{first}> then <{second}>: redefined in libniji only {' '.join(extra) or '-'}, "
                         f"in the reference only {' '.join(missing) or '-'}")
    return fails
