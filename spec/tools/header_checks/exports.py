"""Exported functions and their prototypes (HEADERS-EXPORTED-PROTOTYPES-SWEEP; ruling #9341): each function libniji
exports at a default version is declared by every libniji header whose counterpart in the reference declares it.
Loaded by spec/tools/header_check.py.

spec/abi/export-decls.tsv is the reference's side: spec/tools/export_decl_sweep.py run on the reference system
(black-box; only the exit status and the line numbers of errors in the probe's own unit are read). Per exported name
it lists the public headers where `(void) &name;` compiles under `-std=gnu17 -D_GNU_SOURCE`.

* `units(ctx)`, the declarations: per header the table names that libniji ships, one unit in configuration gnu
  taking the address of each name the reference's header declares, accept list names left out. A missing
  prototype fails the unit `exported prototypes <header>`, the compiler's error naming the function.
* `problems(ctx)`, coverage: the table's names are exactly export_decl_sweep.exported() (spec/abi/versions.tsv,
  default FUNC rows outside GLIBC_PRIVATE). A new export with no row fails until the sweep is rerun on the reference
  system and its table committed; a row whose export is gone fails too. A header the table names that libniji does
  not ship is a FAIL unless validation/headers_unshipped.tsv lists it.
* the accept list only shrinks. Each row must be a name headers-gen leaves out by policy (headers/reserved.tsv, a
  reserved `__x` name: R-H3 and plan/headers.md section 0). A row must still be missing from some header the table
  names; when libniji declares it everywhere the row is stale and fails. The list may hold at most ACCEPT_CEILING
  rows; raising that number needs a ruling.

No spec clause: header tooling (the reference's declarations of exported functions, plan/headers.md section 2.2's
reading rule).
"""
import concurrent.futures
import os
import re
import subprocess
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
import export_decl_sweep as eds  # noqa: E402  (exported(): the candidates, one definition for sweep and check)
import header_probe as hp  # noqa: E402  (Unit: the reading rule)
from header_check import kernel_flags  # noqa: E402  (the units' kernel UAPI directories)

TABLE = "spec/abi/export-decls.tsv"
ACCEPT = "headers/export-decls-accept.tsv"
RESERVED = "headers/reserved.tsv"
UNSHIPPED = "validation/headers_unshipped.tsv"
CONFIG = "gnu"
# The accept list's size when the check began (46 reserved names, ruling #9341). It only goes down.
ACCEPT_CEILING = 46
problems_title = "exported prototypes"


def _rows(root, rel):
    """The data rows of a tab-separated table (`#` lines and the header line dropped), as lists."""
    with open(os.path.join(root, rel)) as f:
        lines = [l.rstrip("\n").split("\t") for l in f if l.strip() and not l.startswith("#")]
    return lines[1:]


def omitted(reserved, name):
    """Whether headers-gen leaves `name` out by policy (xtask/src/headers.rs `omitted`)."""
    policy = reserved.get(name)
    if policy is not None:
        return policy not in ("emit", "emit-once")
    return name.startswith("__") or (name.startswith("_") and (name.endswith("_H") or name.endswith("_H_")))


def _declared(ctx, flags, header, names):
    """(header, names libniji's header declares, or None when the header alone does not compile)."""
    path = os.path.join(ctx.work, "exports-" + re.sub(r"\W", "_", header) + ".c")
    u = hp.Unit(header)
    u.raw("void niji_export_decls (void) {")
    for n in names:
        u.test(n, f"(void) &{n};")
    u.raw("}")
    try:
        _, failed = u.run("c", flags, path)
    except RuntimeError:
        return header, None
    return header, set(names) - failed


def _tables(root):
    """(table: name to the reference's headers, accept list names, header to its names)."""
    table = {r[0]: ([] if r[1] == "-" else r[1].split(",")) for r in _rows(root, TABLE)}
    accept = [r[0] for r in _rows(root, ACCEPT)]
    by_header = {}
    for n, hs in table.items():
        for h in hs:
            by_header.setdefault(h, []).append(n)
    return table, accept, by_header


def units(ctx):
    """One unit per header libniji ships: the address of each name the reference's header declares, accept list
    names left out. A failing unit's line names the first undeclared name (the compiler's error). Deprecation
    warnings are off: a deprecated function is still declared."""
    _, accept, by_header = _tables(ctx.root)
    res = []
    for h in sorted(by_header):
        names = sorted(set(by_header[h]) - set(accept))
        if not names or not os.path.isfile(os.path.join(ctx.inc, h)):
            continue  # an unshipped header: problems()
        body = (f"#include <{h}>\n#pragma GCC diagnostic ignored \"-Wdeprecated-declarations\"\nvoid niji_export_decls (void);\nvoid niji_export_decls (void)\n{{\n"
                + "".join(f"  (void) &{n};\n" for n in names) + "}\n")
        res.append((CONFIG, f"exported prototypes <{h}>", body))
    return res


def problems(ctx):
    root = ctx.root
    out = []
    table, accept, by_header = _tables(root)
    want = set(eds.exported())
    out += [f"exported prototypes: {n} is exported at a default version and has no row in {TABLE} "
            f"(rerun spec/tools/export_decl_sweep.py on the reference system)" for n in sorted(want - set(table))]
    out += [f"exported prototypes: {TABLE} row {n} is no default-version export of spec/abi/versions.tsv"
            for n in sorted(set(table) - want)]
    reserved = {r[0]: r[1] for r in _rows(root, RESERVED)}
    if len(accept) > ACCEPT_CEILING:
        out.append(f"exported prototypes: {ACCEPT} has {len(accept)} rows, more than its ceiling {ACCEPT_CEILING} "
                   f"(the list only shrinks)")
    for n in accept:
        if n not in table:
            out.append(f"exported prototypes: {ACCEPT} row {n} names no row of {TABLE}")
        elif not omitted(reserved, n):
            out.append(f"exported prototypes: {ACCEPT} row {n} is not a name headers/reserved.tsv omits (R-H3)")
    unshipped = {r[0] for r in _rows(root, UNSHIPPED)}
    for h in sorted(by_header):
        if not os.path.isfile(os.path.join(ctx.inc, h)) and h not in unshipped:
            out.append(f"exported prototypes: the reference's <{h}> declares {', '.join(sorted(by_header[h]))}; "
                       f"libniji ships no <{h}> and {UNSHIPPED} does not list it")
    # Staleness: the accept rows' headers, probed line by line (hp.Unit) against the tree under test.
    cfg = next(c for c in ctx.cfgs if c["id"] == CONFIG)
    gccinc = subprocess.run(["gcc", "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
    flags = " ".join([cfg["flags"], "-nostdinc", "-isystem", ctx.inc, "-isystem", gccinc, *kernel_flags(ctx.work)])
    acc = {n for n in accept if n in table}
    todo = sorted({h for n in acc for h in table[n] if os.path.isfile(os.path.join(ctx.inc, h))})
    missing = set()
    with concurrent.futures.ThreadPoolExecutor(8) as ex:
        for h, got in ex.map(lambda h: _declared(ctx, flags, h, sorted(acc & set(by_header[h]))), todo):
            if got is None:
                out.append(f"exported prototypes: <{h}> does not compile alone ({CONFIG})")
                missing |= acc & set(by_header[h])
                continue
            missing |= acc & set(by_header[h]) - got
    for n in sorted(acc - missing):
        if all(os.path.isfile(os.path.join(ctx.inc, h)) for h in table[n]):
            out.append(f"exported prototypes: {ACCEPT} row {n} is stale: libniji declares it in every header the "
                       f"reference does (delete the row)")
    return out
