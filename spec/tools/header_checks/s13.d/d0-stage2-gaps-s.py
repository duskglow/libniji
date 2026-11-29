"""Slice 13 checks: stage2-gaps-s (header_checks/s13.d/, loaded after s13.py by spec/tools/header_check.py;
header_checks/README.md). The order in which libniji's public headers define their macros, against the reference's
(spec/abi/macro-order.tsv, from `cc -E -dD` probes of the reference's headers: names and their order only).
"""
import contextlib
import io
import os
import sys
import tempfile

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
import macro_order  # noqa: E402

# A header that defines protocol 0's names the other way round from the reference: the sweep must report it.
MISORDERED = "#define IPPROTO_HOPOPTS 0\n#define IPPROTO_IP 0\n"
# `header_check.py --only "macro order"` runs `problems` and the unit below (a plant's command).
problems_title = "macro order"


def units(ctx):
    """No spec clause beyond the reference's headers: protocol 0's first `IPPROTO_*` name in <netinet/in.h> is
    `IPPROTO_IP` (the name libapparmor's table keeps), and the two are the same number."""
    return [("gnu", "macro order: IPPROTO_IP is protocol 0",
             "#include <netinet/in.h>\ntypedef char niji_s_ip[(IPPROTO_IP == 0 && IPPROTO_HOPOPTS == 0) ? 1 : -1];\n")]


def problems(ctx, headers=None):
    """No spec clause beyond the reference's headers and the builds that read `cc -E -dD` as data
    (HEADERS-STAGE2-GAPS-S): every public header alone (`headers`: those only), in every accepted configuration of
    ftm-configs.tsv, C and C++, defines the names of one family (`IPPROTO_`, `SIG`, `_SC_`; macro_order.family) in the
    reference's order, a name after the names its definition mentions; and the sweep reports a <netinet/in.h> that
    defines IPPROTO_HOPOPTS before IPPROTO_IP. Defect: libapparmor's protocol table, which keeps the first
    `IPPROTO_*` name of each value from `<netinet/in.h>`'s `-dD` output, naming protocol 0 `hopopts` instead of `ip`."""
    if not ctx.inc:
        return []
    table = os.path.join(macro_order.ROOT, macro_order.TABLE)
    with contextlib.redirect_stdout(io.StringIO()), tempfile.TemporaryDirectory(prefix="niji-gaps-s-") as bad:
        n, lines = macro_order.sweep(ctx.inc, table, False, show=0, headers=headers)
        os.makedirs(os.path.join(bad, "netinet"))
        with open(os.path.join(bad, "netinet", "in.h"), "w") as f:
            f.write(MISORDERED)
        control, _ = macro_order.sweep(bad, table, False, show=0, headers=["netinet/in.h"])
    out = [f"GAPS-S {ln}" for ln in lines]
    if n and not lines:
        out.append(f"GAPS-S macro order: {n} differences within a family")
    if not control:
        out.append("GAPS-S macro order: no difference reported for a <netinet/in.h> defining IPPROTO_HOPOPTS before IPPROTO_IP")
    return out


if __name__ == "__main__":
    import types
    root = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "..", "..")
    ctx = types.SimpleNamespace(inc=os.path.abspath(os.path.join(root, "libc-include")))
    a = sys.argv[1:]
    fails = problems(ctx, [a[i + 1] for i, x in enumerate(a[:-1]) if x == "--header"] or None)
    for f in fails:
        print(f"FAIL {f}")
    sys.exit(1 if fails else 0)
