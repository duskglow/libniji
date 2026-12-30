"""Slice 5 checks: <bits/types/struct_iovec.h> standalone, <stddef.h>, <sys/uio.h>, <sys/socket.h>, and C++.

Spec clause: no spec clause (POSIX XSH <sys/uio.h> defines struct iovec; <bits/types/struct_iovec.h> is a glibc ABI
compatibility header).
"""

ORDER_CONFIGS = ("c89", "c99", "c11", "c17", "c2x", "gnu17", "posix200809", "gnu", "cxx98", "cxx17", "cxx23")
COEXIST_CONFIGS = ("c89", "c99", "c11", "c17", "gnu17", "posix200809", "gnu", "cxx98", "cxx17")
CXX_CONFIGS = ("cxx98", "cxx17")

LAYOUT_CHECKS = """#if !defined __iovec_defined || __iovec_defined != 1
# error "__iovec_defined not defined as 1"
#endif
typedef char niji_iov_sz[sizeof (struct iovec) == 16 ? 1 : -1];
typedef char niji_iov_al[__alignof__ (struct iovec) == 8 ? 1 : -1];
typedef char niji_iov_ob[__builtin_offsetof (struct iovec, iov_base) == 0 ? 1 : -1];
typedef char niji_iov_ol[__builtin_offsetof (struct iovec, iov_len) == 8 ? 1 : -1];
typedef char niji_iov_sb[sizeof (((struct iovec *) 0)->iov_base) == sizeof (void *) ? 1 : -1];
typedef char niji_iov_sl[sizeof (((struct iovec *) 0)->iov_len) == sizeof (size_t) ? 1 : -1];
"""

TYPE_CHECKS_C = """typedef char niji_iov_tb[__builtin_types_compatible_p (__typeof__ (((struct iovec *) 0)->iov_base), void *) ? 1 : -1];
typedef char niji_iov_tl[__builtin_types_compatible_p (__typeof__ (((struct iovec *) 0)->iov_len), size_t) ? 1 : -1];
"""

TYPE_CHECKS_CXX = """typedef char niji_iov_tb[__is_same (__typeof__ (((struct iovec *) 0)->iov_base), void *) ? 1 : -1];
typedef char niji_iov_tl[__is_same (__typeof__ (((struct iovec *) 0)->iov_len), size_t) ? 1 : -1];
"""

STANDALONE_HEAD = """#include <bits/types/struct_iovec.h>
#include <bits/types/struct_iovec.h>
"""

STANDALONE_TAIL = """size_t niji_iov_standalone_len = sizeof (struct iovec);
struct iovec niji_iov_standalone_val;
"""

STDDEF_BODY = """typedef char niji_iov_stddef_ob[offsetof (struct iovec, iov_base) == 0 ? 1 : -1];
typedef char niji_iov_stddef_ol[offsetof (struct iovec, iov_len) == 8 ? 1 : -1];
size_t niji_iov_stddef_sz = sizeof (struct iovec);
ptrdiff_t niji_iov_stddef_pd = 0;
void *niji_iov_stddef_null = NULL;
"""

UIO_BODY = """extern ssize_t niji_iov_uio_use (int fd, const struct iovec *v, int n);
ssize_t niji_iov_uio_use (int fd, const struct iovec *v, int n) {
  return readv (fd, v, n) + writev (fd, v, n);
}
"""

SOCKET_BODY = """extern struct iovec *niji_iov_sock_use (struct msghdr *m, struct iovec *v);
struct iovec *niji_iov_sock_use (struct msghdr *m, struct iovec *v) {
  m->msg_iov = v;
  return m->msg_iov;
}
"""

CXX_EXTERN_C_BODY = """extern "C" {
#include <bits/types/struct_iovec.h>
}
#include <sys/uio.h>
#include <sys/socket.h>
""" + LAYOUT_CHECKS + TYPE_CHECKS_CXX + UIO_BODY + SOCKET_BODY


def units(ctx):
    """Spec clause: no spec clause (POSIX XSH <sys/uio.h> defines struct iovec; <bits/types/struct_iovec.h> is a glibc
    ABI compatibility header). Checks standalone inclusion without prior <stddef.h>, exact sizeof/alignof/offsetof and
    field types, bidirectional order with <stddef.h>, <sys/uio.h>, and <sys/socket.h>, and C++ extern "C" inclusion."""
    levels = {r["id"]: r for r in ctx.rows("headers/levels.tsv")}
    cfg_lang = {c["id"]: c["language"] for c in ctx.cfgs}
    out = []
    for c in ctx.cfgs:
        cid = c["id"]
        if levels[cid]["reject"] == "1":
            continue
        tchecks = TYPE_CHECKS_CXX if c["language"] == "c++" else TYPE_CHECKS_C
        out.append((cid, "bits/types/struct_iovec.h standalone", STANDALONE_HEAD + LAYOUT_CHECKS + tchecks + STANDALONE_TAIL))
    for cid in ORDER_CONFIGS:
        if cid not in cfg_lang or levels[cid]["reject"] == "1":
            continue
        tchecks = TYPE_CHECKS_CXX if cfg_lang[cid] == "c++" else TYPE_CHECKS_C
        out.append((cid, "bits/types/struct_iovec.h after stddef.h",
                    "#include <stddef.h>\n#include <bits/types/struct_iovec.h>\n" + LAYOUT_CHECKS + tchecks + STDDEF_BODY))
        out.append((cid, "bits/types/struct_iovec.h before stddef.h",
                    "#include <bits/types/struct_iovec.h>\n#include <stddef.h>\n" + LAYOUT_CHECKS + tchecks + STDDEF_BODY))
    for cid in COEXIST_CONFIGS:
        if cid not in cfg_lang or levels[cid]["reject"] == "1":
            continue
        tchecks = TYPE_CHECKS_CXX if cfg_lang[cid] == "c++" else TYPE_CHECKS_C
        out.append((cid, "bits/types/struct_iovec.h after sys/uio.h",
                    "#include <sys/uio.h>\n#include <bits/types/struct_iovec.h>\n" + LAYOUT_CHECKS + tchecks + UIO_BODY))
        out.append((cid, "bits/types/struct_iovec.h before sys/uio.h",
                    "#include <bits/types/struct_iovec.h>\n#include <sys/uio.h>\n" + LAYOUT_CHECKS + tchecks + UIO_BODY))
        out.append((cid, "bits/types/struct_iovec.h after sys/socket.h",
                    "#include <sys/socket.h>\n#include <bits/types/struct_iovec.h>\n" + LAYOUT_CHECKS + tchecks + SOCKET_BODY))
        out.append((cid, "bits/types/struct_iovec.h before sys/socket.h",
                    "#include <bits/types/struct_iovec.h>\n#include <sys/socket.h>\n" + LAYOUT_CHECKS + tchecks + SOCKET_BODY))
    for cid in CXX_CONFIGS:
        if cid in cfg_lang and levels[cid]["reject"] != "1":
            out.append((cid, "bits/types/struct_iovec.h extern C", CXX_EXTERN_C_BODY))
    return out
