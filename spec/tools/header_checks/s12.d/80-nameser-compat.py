"""Slice 12 checks: the BIND 4 compat names of <arpa/nameser_compat.h> (header_checks/s12.d/, header_checks/README.md)."""
import csv
import os

import header_probe as hp
from header_check import expand

COMPAT = "arpa/nameser_compat.h"
# The headers whose units assert the names: both declare the ns_* enumerations the names expand to.
USERS = ("arpa/nameser.h", "resolv.h")


def _tsv(rel):
    with open(os.path.join(hp.ROOT, rel), newline="") as f:
        return list(csv.DictReader((line for line in f if not line.startswith("#")), delimiter="\t", quoting=csv.QUOTE_NONE))


def compat_names(vis, enum_macros):
    """(name, enumerator) of each macro <arpa/nameser_compat.h> shows that enum-macros.tsv maps to an enumerator."""
    em = {r["name"]: r for r in enum_macros}
    out = []
    for r in vis:
        n = r["name"]
        if r["header"] == COMPAT and r["kind"] == "macro" and n in em and COMPAT not in em[n]["not_in"].split(","):
            out.append((n, em[n]["enumerator"]))
    return sorted(out)


NAMES = compat_names(_tsv("spec/abi/visibility.tsv"), _tsv("spec/abi/enum-macros.tsv"))
# Included alone, <arpa/nameser_compat.h> names enumerators it does not declare (as the reference's: black-box probe),
# so its P1 unit cannot evaluate them; compat_units asserts them where <arpa/nameser.h> or <resolv.h> declares them.
p1_skip = {(COMPAT, n) for n, _ in NAMES}


def compat_units(ctx):
    """No spec clause beyond RFC 1035's field values (the form by black-box probe of the reference, libniji#37): per
    configuration that shows them, each compat name of <arpa/nameser_compat.h> (QUERY, NOERROR, T_A, C_IN, ...) expands
    to exactly the identifier of its enum-macros.tsv enumerator and keeps its macros.tsv value, and a C++11 program may
    declare its own `enum class` members with those names after including <arpa/nameser.h>. Defects it catches: a
    name spelled as a literal (`QUERY 0`: `enum class state { QUERY }` stops compiling) or as another enumerator, a
    changed value, a compat name dropped from the header."""
    if len(NAMES) < 100:
        return [(ctx.ids[0], "nameser compat names", f"#error the tables show {len(NAMES)} compat names, expected 111\n")]
    lang = {c["id"]: c["language"] for c in ctx.cfgs}
    enumerators = sorted({e for _, e in NAMES})
    res = []
    for h in USERS:
        shown = {r["name"]: r["configs"] for r in ctx.vis if r["header"] == h and r["kind"] == "macro"}
        for cid in ctx.ids:
            names = [(n, e) for n, e in NAMES if cid in expand(shown.get(n, ""), ctx.ids)]
            if not names:
                continue
            body = [f"#include <{h}>",
                    # NIJI_IS (n) pastes after expanding n: `niji_is_ns_o_query` only when QUERY is that identifier.
                    "#define NIJI_CAT(a, b) a##b", "#define NIJI_IS(n) NIJI_CAT (niji_is_, n)",
                    "enum niji_compat_ids { " + ", ".join(f"niji_is_{e} = 1" for e in enumerators) + " };"]
            for i, (n, _) in enumerate(names):
                v = ctx.macros[n]["value"]
                body.append(f"typedef char niji_compat_{i}[(NIJI_IS ({n}) && ({n}) == ({v})) ? 1 : -1];")
            if lang[cid] == "c++":
                body += ["#if __cplusplus >= 201103L",
                         "enum class niji_own { " + ", ".join(n for n, _ in names) + " };",
                         f"static_assert (static_cast<int> (niji_own::{names[-1][0]}) == {len(names) - 1}, \"own enumerators\");",
                         "#endif"]
            res.append((cid, f"nameser compat names {h}", "\n".join(body) + "\n"))
    return res


def units(ctx):
    return compat_units(ctx)
