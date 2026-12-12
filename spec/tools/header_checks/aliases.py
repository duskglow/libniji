"""Macro alias probe (HEADERS-STAGE2-GAPS-B; the form rule of 2026-11-24 applied to a macro's spelling): a macro the
reference defines as another macro's name (`AF_INET` as `PF_INET`, `AF_FILE` as `AF_LOCAL`) has that form in libniji's
header too, not only its value. Generators that read a header's macros one step deep (systemd's address-family list,
apparmor's) keep only the names whose definition is such a name.

Black box: for each header and each integer macro Y that shares its value with another macro X of that header, a unit
includes the header, then `#undef Y` / `#define Y <sentinel>`, and asserts `(X) != <sentinel>` for every such X; an
error on X's line means X expands to exactly Y (directly or through other names). A baseline unit first asserts each
X equal to its macros.tsv value (a line that fails there, X undefined or of another value on that side, is not
probed). Only exit status and the line numbers of the probe unit's own errors are read (form.error_lines), never a
header's text. X's direct alias is the name Y it follows whose own followers are all X follows besides Y.

    python3 spec/tools/header_checks/aliases.py table [--headers H,...]   write spec/abi/macro-aliases.tsv (reference)
    python3 spec/tools/header_checks/aliases.py check [--include DIR] [--headers H,...]   compare libniji's tree
    python3 spec/tools/header_checks/aliases.py order [--include DIR]   the definition-order probe below

Definition order (ALIAS-ORDER, libniji#33): for every macro-aliases.tsv pair (X defined as Y), a program that defines
X as Y, or Y as X, before the header must still find both names at their value where the reference's do (mesa defines
MAP_ANONYMOUS as MAP_ANON before <sys/mman.h>). One unit per header, order and group of pairs sharing no name, both
sides, `-w`. A name the reference resolves and libniji does not fails, unless aliases-order-known.tsv lists the row
(shrink-only: a listed row that passes fails too).

As a header_check.py module: compares the two sides for the ENFORCED headers (a difference fails the run), or for
every header with NIJI_ALIAS_ALL=1 (the others report mode: one probe side of every header takes about 4 minutes on
a Zen 1 host, 16 compilers). NIJI_ALIAS_PROBE=0 skips it.
"""
import argparse
import concurrent.futures
import os
import re
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.dirname(HERE))
import form  # noqa: E402

ROOT = form.ROOT
TABLE = os.path.join(ROOT, "spec", "abi", "macro-aliases.tsv")
KNOWN = os.path.join(HERE, "aliases-order-known.tsv")
SENTINEL = "0x7eadbee"
INT = {"int", "unsigned int", "long", "unsigned long"}
LITERAL = re.compile(r"-?(0x[0-9a-fA-F]+|[0-9]+)")
# Headers whose aliases must match (FAIL): systemd's and apparmor's address-family lists read <sys/socket.h>.
ENFORCED = {"sys/socket.h"}
PRE = 3  # the unit's first lines: the include, then the #undef and #define of the probed name (blank in the baseline)


def tables():
    def rows(path):
        with open(os.path.join(ROOT, path)) as f:
            head = f.readline().rstrip("\n").split("\t")
            return [dict(zip(head, line.rstrip("\n").split("\t"))) for line in f]
    macros = {r["name"]: r for r in rows("spec/abi/macros.tsv")}
    by_header = {}
    for r in rows("spec/abi/visibility.tsv"):
        if r["kind"] != "macro" or r["name"].startswith("__"):
            continue
        m = macros.get(r["name"])
        if m and m["type"] in INT and LITERAL.fullmatch(m["value"]):
            by_header.setdefault(r["header"], {})[r["name"]] = int(m["value"], 0)
    return by_header


def groups(names):
    """The probed pairs of one header: value -> the names sharing it (two or more)."""
    by = {}
    for n, v in names.items():
        by.setdefault(v, []).append(n)
    return {v: sorted(ns) for v, ns in by.items() if len(ns) > 1}


def compile_lines(side, header, pre, lines, work, tag):
    src = os.path.join(work, tag + ".c")
    with open(src, "w") as f:
        f.write("\n".join([f"#include <{header}>"] + pre + lines) + "\n")
    p = subprocess.run(side.compiler("c") + side.flags() + ["-D_GNU_SOURCE", "-w", "-fsyntax-only",
                       "-fno-diagnostics-show-caret", src], capture_output=True, text=True, stdin=subprocess.DEVNULL)
    return {ln - PRE - 1 for ln in form.error_lines(p.stderr, src)}


def probe_header(side, header, names, work):
    """{X: direct alias} for one header on one side."""
    gs = groups(names)
    members = sorted(n for ns in gs.values() for n in ns)
    if not members:
        return {}
    d = tempfile.mkdtemp(prefix="alias.", dir=work)
    bad = compile_lines(side, header, ["", ""], [f"_Static_assert (({x}) == ({names[x]}), \"\");" for x in members], d, "base")
    ok = {x for i, x in enumerate(members) if i not in bad}
    follows = {x: set() for x in ok}
    for v, ns in gs.items():
        ns = [n for n in ns if n in ok]
        for y in ns:
            xs = [x for x in ns if x != y]
            if not xs:
                continue
            err = compile_lines(side, header, [f"#undef {y}", f"#define {y} {SENTINEL}"],
                                [f"_Static_assert (({x}) != {SENTINEL}, \"\");" for x in xs], d, "y")
            for i, x in enumerate(xs):
                if i in err:
                    follows[x].add(y)
    out = {}
    for x, fs in follows.items():
        direct = [y for y in fs if follows.get(y, set()) == fs - {y}]
        if len(direct) == 1:
            out[x] = direct[0]
    return out


def sides(inc, work):
    gccinc = subprocess.run(["gcc", "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
    kern = os.path.join(work, "kernel-uapi")
    os.makedirs(kern, exist_ok=True)
    for d in ("linux", "asm-generic", "asm"):
        for base_dir in ("/usr/include", "/usr/include/x86_64-linux-gnu"):
            src = os.path.join(base_dir, d)
            if os.path.isdir(src) and not os.path.lexists(os.path.join(kern, d)):
                os.symlink(src, os.path.join(kern, d))
    return form.Side("reference", None, gccinc, None), form.Side("libniji", inc, gccinc, kern)


def run(side, headers, by_header, work, jobs):
    with concurrent.futures.ThreadPoolExecutor(jobs) as ex:
        futs = {h: ex.submit(probe_header, side, h, by_header.get(h, {}), work) for h in headers}
        return {h: f.result() for h, f in futs.items()}


def compare(inc, work, jobs, only=None, skip=()):
    by_header = tables()
    headers = sorted(h for h in by_header if h not in skip and (not only or h in only)
                     and os.path.exists(os.path.join(inc, h)))
    ref_side, niji_side = sides(inc, work)
    ref = run(ref_side, headers, by_header, work, jobs)
    got = run(niji_side, headers, by_header, work, jobs)
    diffs = []
    for h in headers:
        for x in sorted(set(ref[h]) | set(got[h])):
            if ref[h].get(x) != got[h].get(x):
                diffs.append((h, x, ref[h].get(x, "-"), got[h].get(x, "-")))
    return headers, ref, diffs


def table_pairs():
    """macro-aliases.tsv: header -> [(X, Y)], X defined as Y in the reference's header."""
    out = {}
    with open(TABLE) as f:
        f.readline()
        for line in f:
            h, x, y = line.rstrip("\n").split("\t")
            out.setdefault(h, []).append((x, y))
    return out


def rounds(pairs):
    """The pairs in groups that share no name, one probe unit per group."""
    out = []
    for p in pairs:
        for r in out:
            if not any(n in q for n in p for q in r):
                r.append(p)
                break
        else:
            out.append([p])
    return out


def probe_order(side, header, pairs, names, work):
    """{(X, Y, first): the names not equal to their value}: the program defines X as Y (first `alias`) or Y as X
    (first `target`) before the header, then asserts each name's macros.tsv value."""
    d = tempfile.mkdtemp(prefix="order.", dir=work)
    src = os.path.join(d, "u.c")
    out = {}
    for first in ("alias", "target"):
        for rnd in rounds([p for p in pairs if all(n in names for n in p)]):
            pre = [f"#define {x} {y}" if first == "alias" else f"#define {y} {x}" for x, y in rnd]
            lines = [f"_Static_assert (({n}) == ({names[n]}), \"\");" for p in rnd for n in p]
            with open(src, "w") as f:
                f.write("\n".join(pre + [f"#include <{header}>"] + lines) + "\n")
            p = subprocess.run(side.compiler("c") + side.flags() + ["-D_GNU_SOURCE", "-w", "-fsyntax-only",
                               "-fno-diagnostics-show-caret", src], capture_output=True, text=True, stdin=subprocess.DEVNULL)
            errs = {ln - len(pre) - 2 for ln in form.error_lines(p.stderr, src)}
            for i, (x, y) in enumerate(rnd):
                out[(x, y, first)] = tuple(n for k, n in enumerate((x, y)) if 2 * i + k in errs)
    return out


def compare_order(inc, work, jobs, skip=()):
    """Each reference alias pair, either name defined first by the program as the other: (headers, rows) with a row
    (header, X, Y, first, unresolved in the reference, unresolved in libniji) where either side leaves a name
    without its value."""
    by_header, pairs = tables(), table_pairs()
    headers = sorted(h for h in pairs if h not in skip and os.path.exists(os.path.join(inc, h)))
    got = []
    for side in sides(inc, work):
        with concurrent.futures.ThreadPoolExecutor(jobs) as ex:
            futs = {h: ex.submit(probe_order, side, h, pairs[h], by_header.get(h, {}), work) for h in headers}
            got.append({h: f.result() for h, f in futs.items()})
    ref, niji = got
    rows = [(h, x, y, first, ref[h][k], niji[h].get(k, ()))
            for h in headers for k in ref[h] for x, y, first in [k] if ref[h][k] or niji[h].get(k)]
    return headers, rows


def known_order():
    """aliases-order-known.tsv: the (header, X, Y, first) rows libniji is known to fail (kernel-spelled targets)."""
    with open(KNOWN) as f:
        rows = [line.rstrip("\n").split("\t") for line in f if not line.startswith("#")]
    return {tuple(r) for r in rows[1:]}


def order_lines(rows, headers, known=None):
    """(FAIL lines, NOTE lines) of compare_order's rows: a name the reference resolves and libniji does not fails,
    unless the row is known; a known row of a probed header that no longer fails fails too (the list only shrinks)."""
    known = known_order() if known is None else known
    fails, notes, seen = [], [], set()
    for h, x, y, first, a, b in rows:
        pre = f"{x} defined as {y}" if first == "alias" else f"{y} defined as {x}"
        line = (f"ALIAS-ORDER {h}: with {pre} before it, {' '.join(b) or '-'} without a value in libniji, "
                f"{' '.join(a) or '-'} in the reference")
        bad = bool(set(b) - set(a))
        if bad:
            seen.add((h, x, y, first))
        (fails if bad and (h, x, y, first) not in known else notes).append(line + (" (known)" if bad else ""))
    for h, x, y, first in sorted(known - seen):
        if h in headers:
            fails.append(f"ALIAS-ORDER {h}: {x} {y} {first} passes now; drop its row from {os.path.basename(KNOWN)}")
    return fails, notes


def problems(ctx):
    """header_check.py entry: FAIL lines for the ENFORCED headers' differences and for every alias pair whose name
    keeps its value in the reference but not in libniji after the program defined either name first (ALIAS-ORDER);
    the others are NOTE lines."""
    if os.environ.get("NIJI_ALIAS_PROBE") == "0":
        print("NOTE aliases: skipped (NIJI_ALIAS_PROBE=0)")
        return []
    inc = getattr(ctx, "inc", os.path.join(ROOT, "libc-include"))
    work = tempfile.mkdtemp(prefix="aliases.", dir=getattr(ctx, "work", None))
    if not form.reference_compiles(work):
        print("NOTE aliases: skipped, the build host's own C library headers do not compile (no reference)")
        return []
    jobs = int(os.environ.get("NIJI_FORM_JOBS", min(16, os.cpu_count() or 1)))
    skip = {x for _, mod in ctx.mods for x in getattr(mod, "must_fail", ())} if hasattr(ctx, "mods") else form.must_fail_headers()
    only = None if os.environ.get("NIJI_ALIAS_ALL") == "1" else ENFORCED
    headers, ref, diffs = compare(inc, work, jobs, only=only, skip=skip)
    fails = []
    for h, x, a, b in diffs:
        line = f"ALIAS-DIFF {h}: {x} is {a} in the reference, {b} in libniji (- = not another macro's name)"
        if h in ENFORCED:
            fails.append(line)
        else:
            print("NOTE " + line)
    print(f"NOTE aliases: {len(headers)} headers, {sum(len(r) for r in ref.values())} reference aliases, {len(diffs)} differences")
    oheaders, rows = compare_order(inc, work, jobs, skip)
    ofails, onotes = order_lines(rows, set(oheaders))
    for line in onotes:
        print("NOTE " + line)
    print(f"NOTE aliases: order of {len(oheaders)} headers' pairs, {len(ofails)} failing, {len(onotes)} noted")
    return fails + ofails


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("mode", choices=["table", "check", "order"])
    ap.add_argument("--include", default=os.path.join(ROOT, "libc-include"))
    ap.add_argument("--headers", default="")
    ap.add_argument("--work", default="")
    ap.add_argument("--jobs", type=int, default=min(16, os.cpu_count() or 1))
    args = ap.parse_args()
    work = args.work or tempfile.mkdtemp(prefix="aliases.")
    os.makedirs(work, exist_ok=True)
    only = set(args.headers.split(",")) if args.headers else None
    if args.mode == "table":
        by_header = tables()
        inc = os.path.abspath(args.include)
        headers = sorted(h for h in by_header if (not only or h in only) and os.path.exists(os.path.join(inc, h))
                         and h not in form.must_fail_headers())
        ref = run(sides(inc, work)[0], headers, by_header, work, args.jobs)
        with open(TABLE, "w") as f:
            f.write("header\tname\talias\n")
            for h in headers:
                for x in sorted(ref[h]):
                    f.write(f"{h}\t{x}\t{ref[h][x]}\n")
        print(f"aliases: {len(headers)} headers, {sum(len(r) for r in ref.values())} aliases written to {TABLE}")
        return 0
    if args.mode == "order":
        oheaders, rows = compare_order(os.path.abspath(args.include), work, args.jobs, form.must_fail_headers())
        ofails, onotes = order_lines(rows, set(oheaders))
        for line in ofails:
            print("FAIL " + line)
        for line in onotes:
            print("NOTE " + line)
        print(f"aliases: order of {len(oheaders)} headers' pairs, {len(ofails)} failing, {len(onotes)} noted")
        return 1 if ofails else 0
    headers, ref, diffs = compare(os.path.abspath(args.include), work, args.jobs, only, form.must_fail_headers())
    for h, x, a, b in diffs:
        print(f"{'FAIL' if h in ENFORCED else 'NOTE'} ALIAS-DIFF {h}: {x} is {a} in the reference, {b} in libniji")
    print(f"aliases: {len(headers)} headers, {sum(len(r) for r in ref.values())} reference aliases, {len(diffs)} differences")
    return 1 if any(h in ENFORCED for h, *_ in diffs) else 0


if __name__ == "__main__":
    sys.exit(main())
