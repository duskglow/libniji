"""Slice 13 checks: stage2-gaps-s (header_checks/s13.d/, loaded after s13.py by spec/tools/header_check.py;
header_checks/README.md). The order in which libniji's public headers define their macros, against the reference's
(spec/abi/macro-order.tsv, from `cc -E -dD` probes of the reference's headers: names and their order only).
"""
import contextlib
import io
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
import macro_order  # noqa: E402


def problems(ctx):
    """No spec clause beyond the reference's headers and the builds that read `cc -E -dD` as data
    (HEADERS-STAGE2-GAPS-S): every public header alone, in every accepted configuration of ftm-configs.tsv, C and
    C++, defines the names of one family (`IPPROTO_`, `SIG`, `_SC_`; macro_order.family) in the reference's order,
    a name after the names its definition mentions. Defect: libapparmor's protocol table, which keeps the first
    `IPPROTO_*` name of each value from `<netinet/in.h>`'s `-dD` output, naming protocol 0 `hopopts` instead of `ip`."""
    if not ctx.inc:
        return []
    with contextlib.redirect_stdout(io.StringIO()):
        n, lines = macro_order.sweep(ctx.inc, os.path.join(macro_order.ROOT, macro_order.TABLE), False,
                                     show=0)
    return [f"GAPS-S {ln}" for ln in lines] + ([f"GAPS-S macro order: {n} differences within a family"] if n and not lines else [])


if __name__ == "__main__":
    import types
    root = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "..", "..")
    ctx = types.SimpleNamespace(inc=os.path.abspath(os.path.join(root, "libc-include")))
    for f in problems(ctx):
        print(f"FAIL {f}")
