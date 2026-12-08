"""Slice 7 checks: <bits/poll.h> (header_checks/s07.d/, loaded after s07.py by spec/tools/header_check.py;
header_checks/README.md).

No spec clause (the header is not a standard one): the reference's compile verdicts, black-box probe of the
configurations of spec/abi/ftm-configs.tsv (HEADERS-ALWAYS-INLINE-BITS-POLL). rpcbind's rpcb_svc_com.c includes
<bits/poll.h> right after <poll.h>; the reference accepts that, and the same after <sys/poll.h>, in every
configuration that accepts <poll.h>, and rejects <bits/poll.h> included first.

* `must_fail`: alone, the header must fail with libniji's own #error ("is not provided"), not a missing file;
* after <poll.h> or <sys/poll.h>, and twice, it compiles under -Werror with the event bits still usable (a definition
  that differed from <poll.h>'s, or a missing file in the multiarch staging, fails the unit).
"""

must_fail = ["bits/poll.h"]


def units(ctx):
    levels = {r["id"]: r for r in ctx.rows("headers/levels.tsv")}
    out = []
    for c in ctx.cfgs:
        if levels[c["id"]]["reject"] == "1":
            continue
        out.append((c["id"], "P5 bits/poll.h must fail", "#include <bits/poll.h>\n"))
        for first in ("poll.h", "sys/poll.h"):
            body = (f"#include <{first}>\n#include <bits/poll.h>\n#include <bits/poll.h>\n"
                    "int niji_bits_poll[] = { POLLIN, POLLPRI, POLLOUT, POLLERR, POLLHUP, POLLNVAL };\n")
            out.append((c["id"], f"bits/poll.h after {first}", body))
    return out
