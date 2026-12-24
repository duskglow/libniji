"""Slice 15 checks: standalone struct mount_attr and enum fsconfig_command in <sys/mount.h>
(header_checks/s15.d/, loaded after s15.py by spec/tools/header_check.py; header_checks/README.md)."""
from header_check import expand

FSCONFIG_COMMANDS = (
    ("FSCONFIG_SET_FLAG", 0),
    ("FSCONFIG_SET_STRING", 1),
    ("FSCONFIG_SET_BINARY", 2),
    ("FSCONFIG_SET_PATH", 3),
    ("FSCONFIG_SET_PATH_EMPTY", 4),
    ("FSCONFIG_SET_FD", 5),
    ("FSCONFIG_CMD_CREATE", 6),
    ("FSCONFIG_CMD_RECONFIGURE", 7),
    ("FSCONFIG_CMD_CREATE_EXCL", 8),
)


def _body(preamble, cxx, expect_macros):
    lines = [
        preamble,
        "struct niji_mount_wrapper {",
        "  struct mount_attr attr;",
        "};",
        "extern struct mount_attr niji_ma_obj;",
        "typedef char niji_ma_sz[sizeof (struct mount_attr) == 32 ? 1 : -1];",
        "typedef char niji_ma_wsz[sizeof (struct niji_mount_wrapper) == 32 ? 1 : -1];",
        "typedef char niji_ma_f0[__builtin_offsetof (struct mount_attr, attr_set) == 0"
        " && sizeof (niji_ma_obj.attr_set) == sizeof (uint64_t) ? 1 : -1];",
        "typedef char niji_ma_f1[__builtin_offsetof (struct mount_attr, attr_clr) == 8"
        " && sizeof (niji_ma_obj.attr_clr) == sizeof (uint64_t) ? 1 : -1];",
        "typedef char niji_ma_f2[__builtin_offsetof (struct mount_attr, propagation) == 16"
        " && sizeof (niji_ma_obj.propagation) == sizeof (uint64_t) ? 1 : -1];",
        "typedef char niji_ma_f3[__builtin_offsetof (struct mount_attr, userns_fd) == 24"
        " && sizeof (niji_ma_obj.userns_fd) == sizeof (uint64_t) ? 1 : -1];",
    ]
    if expect_macros:
        lines += ["#define NIJI_FSTR_(x) #x", "#define NIJI_FSTR(x) NIJI_FSTR_(x)"]
    for i, (name, val) in enumerate(FSCONFIG_COMMANDS):
        if expect_macros:
            lines += [
                f"#ifndef {name}",
                f"# error \"{name} must be defined as a macro\"",
                "#endif",
                f"typedef char niji_fsc_m{i}[sizeof NIJI_FSTR ({name}) == sizeof \"{name}\" ? 1 : -1];",
            ]
        lines.append(f"typedef char niji_fsc_v{i}[({name}) == {val} ? 1 : -1];")
        if cxx:
            lines.append(f"typedef char niji_fsc_e{i}[__is_enum (__typeof__ ({name})) ? 1 : -1];")
    lines += [
        "enum fsconfig_command niji_fsc_ret (void)",
        "{",
        "  return FSCONFIG_CMD_CREATE_EXCL;",
        "}",
        "uint64_t niji_mount_attr_use (struct niji_mount_wrapper *w, enum fsconfig_command cmd)",
        "{",
        "  w->attr.attr_set = 1;",
        "  w->attr.attr_clr = 2;",
        "  w->attr.propagation = 3;",
        "  w->attr.userns_fd = 4;",
        "  if (cmd == FSCONFIG_SET_FLAG)",
        "    return w->attr.attr_set + w->attr.attr_clr + w->attr.propagation + w->attr.userns_fd;",
        "  return (uint64_t) mount_setattr (-1, \"\", 0, &w->attr, sizeof (w->attr))",
        "    + (uint64_t) fsconfig (-1, (unsigned int) cmd, \"\", (const void *) 0, 0);",
        "}",
    ]
    return "\n".join(lines) + "\n"


def units(ctx):
    """No spec clause beyond mount_setattr(2) and fsconfig(2): <sys/mount.h> provides complete struct mount_attr
    (32 bytes, four uint64_t fields) and enum fsconfig_command (FSCONFIG_* 0..8, self-defining macros in the
    fallback) when _LINUX_MOUNT_H is predefined before #include <sys/mount.h>, and coexists without redefinition
    under bare <sys/mount.h> and both include orders with <linux/mount.h>, in C and C++."""
    row = next((r for r in ctx.vis if r["header"] == "sys/mount.h" and r["name"] == "mount_attr"), None)
    if row is None:
        return [(ctx.ids[0], "standalone mount_attr", "#error visibility.tsv does not show mount_attr in sys/mount.h\n")]
    lang = {c["id"]: c["language"] for c in ctx.cfgs}
    shown = expand(row["configs"], ctx.ids)
    cases = (
        ("standalone mount_attr _LINUX_MOUNT_H", "#define _LINUX_MOUNT_H 1\n#include <sys/mount.h>", True),
        ("standalone mount_attr bare", "#include <sys/mount.h>", False),
        ("standalone mount_attr linux/mount.h then sys/mount.h",
         "#include <linux/mount.h>\n#include <sys/mount.h>", False),
        ("standalone mount_attr sys/mount.h then linux/mount.h",
         "#include <sys/mount.h>\n#include <linux/mount.h>", False),
    )
    res = []
    for cid in ctx.ids:
        if cid not in shown:
            continue
        cxx = lang[cid] == "c++"
        for title, preamble, expect_macros in cases:
            res.append((cid, title, _body(preamble, cxx, expect_macros)))
    return res
