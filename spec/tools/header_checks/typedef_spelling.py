#!/usr/bin/env python3
"""TYPEDEF-SPELLING: a function declaration spells a typedef name where the reference's does, and a base type where
the reference's does (libniji#35; no spec clause: C treats a typedef and its type alike, but a tool that reads the
declarations by name does not: bindgen maps only a spelled `size_t` to Rust `usize`).

spec/abi/prototypes.tsv records each function's declaration as `gcc -aux-info` prints it for the reference's headers
(spec/tools/abi_extract.py). For each C configuration of spec/abi/ftm-configs.tsv that headers/levels.tsv does not
reject, every header of the slice tables (except the `must_fail` ones) is compiled alone with `-aux-info` against the
tree under check (`-nostdinc`, as every header_check unit), and each declaration of a function that lies in the tree
and has a prototypes.tsv row is compared with that row, position by position (the return type, then each parameter),
or with spec/abi/prototype-spellings.tsv's row where the reference spells that configuration differently (`__off64_t`
under _FILE_OFFSET_BITS=64): the typedef names a position spells (identifiers other than keywords and tags) must be
the reference's. A FAIL per
(function, position, spellings): `base` where one side spells only keywords and the other a typedef name, `name`
where both spell typedef names but different ones.

Known differences: headers/typedef-spelling-listed.tsv (name, position, niji, reference, why: `scope: ...` where the
header under check does not show the reference's name in a configuration that shows the function, so the declaration
spells a reserved twin or the base type; `reference: ...` where a black-box probe shows the reference's own headers
spell it that way in that configuration; `twin: ...` where libniji spells the reserved twin of the same type, as
prototypes.tsv does, in configurations where the reference spells the standard name). A listed row that no longer differs, or whose why is neither, fails (the
list only shrinks).

    python3 spec/tools/header_checks/typedef_spelling.py [--include DIR] [--system] [--rows]

`--include DIR --system` probes another tree (the reference's, a black-box probe: `-isystem DIR` and the multiarch
directory, no `-nostdinc`); `--rows` prints every difference as a typedef-spelling-listed.tsv row.
"""
import os
import re
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor

LISTED = "headers/typedef-spelling-listed.tsv"
SPELLINGS = "spec/abi/prototype-spellings.tsv"
# `--only` with a regex matching this runs problems() too (header_check.py; the plants' command).
problems_title = "typedef spelling: declarations spell the reference's typedef names"
AUX = re.compile(r"^/\* (.*?):\d+:[NO]([CF]) \*/ (.*);$")
WORD = re.compile(r"[A-Za-z_]\w*")
KEYWORDS = {
    "extern", "static", "inline", "__inline", "__inline__", "const", "volatile", "restrict", "__restrict", "__restrict__",
    "signed", "unsigned", "short", "int", "long", "char", "float", "double", "void", "_Bool", "bool", "__int128",
    "_Complex", "__complex__", "_Noreturn", "_Float16", "_Float32", "_Float64", "_Float128", "_Float32x", "_Float64x",
    "__extension__", "struct", "union", "enum", "__attribute__", "__typeof__",
}


def split_params(text):
    """The parameters of a parameter list's text (without the parentheses), split at top-level commas."""
    out, depth, cur = [], 0, ""
    for ch in text:
        if ch in "([":
            depth += 1
        elif ch in ")]":
            depth -= 1
        elif ch == "," and depth == 0:
            out.append(cur)
            cur = ""
            continue
        cur += ch
    return [p.strip() for p in out + [cur]]


def names_of(text):
    """The typedef names a type's text spells: its identifiers other than keywords and structure, union and enum tags."""
    words = WORD.findall(text)
    return tuple(w for i, w in enumerate(words) if w not in KEYWORDS and not (i and words[i - 1] in ("struct", "union", "enum")))


def positions(decl, name):
    """{position: typedef names} of the declaration of `name` (`return`, `1`, `2`, ...), or None when it is not a plain
    prototype `RET NAME (PARAMS)`."""
    m = re.search(r"(?<![\w])\(?" + re.escape(name) + r"\)? \(", decl)
    if not m or not decl.endswith(")"):
        return None
    ret = decl[:m.start()]
    params = decl[m.end():-1]
    out = {"return": names_of(ret)}
    if params.strip() != "void":
        for i, p in enumerate(split_params(params), 1):
            out[str(i)] = names_of(p)
    return out


def aux_lines(cfg, flags, header, work, tree):
    """The `-aux-info` declarations (file, text) one compile of `header` alone prints for the files under `tree`."""
    out = os.path.join(work, f"tds-{cfg['id']}-{header.replace('/', '_')}.aux")
    cmd = ["gcc", *cfg["flags"].split(), *flags, "-fsyntax-only", "-aux-info", out, "-x", "c", "-"]
    r = subprocess.run(cmd, input=f"#include <{header}>\n", capture_output=True, text=True)
    if r.returncode != 0 or not os.path.exists(out):
        return []
    lines = []
    with open(out, errors="replace") as fh:
        for raw in fh:
            m = AUX.match(raw.rstrip("\n"))
            if m and m.group(2) == "C" and m.group(1).startswith(tree):
                lines.append(m.group(3))
    os.unlink(out)
    return lines


def flags_for(inc, system, kern):
    gccinc = subprocess.run(["gcc", "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
    if system:
        multi = subprocess.run(["gcc", "-print-multiarch"], capture_output=True, text=True).stdout.strip()
        extra = ["-isystem", os.path.join(inc, multi)] if multi else []
        return ["-nostdinc", "-isystem", gccinc, *extra, "-isystem", inc]
    return ["-nostdinc", "-isystem", inc, "-isystem", gccinc, "-isystem", kern]


def find(ctx, system=False):
    """{(name, position, niji names, reference names): [config ids]} over every C configuration and header."""
    sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
    from samedef import kernel_dir
    protos = {r["name"]: r["declaration"] for r in ctx.rows("spec/abi/prototypes.tsv")}
    ref = {}
    for n, d in protos.items():
        d = d[len("extern "):] if d.startswith("extern ") else d
        ref[n] = positions(d, n)
    rejected = {r["id"] for r in ctx.rows("headers/levels.tsv") if r["reject"] == "1"}
    cfgs = [c for c in ctx.cfgs if c["id"] not in rejected and c["language"] == "c"]
    headers = [r["header"] for r in ctx.slice_rows if r["header"] not in ctx.must_fail]
    flags = flags_for(ctx.inc, system, kernel_dir(ctx.work))
    tree = ctx.inc.rstrip("/") + "/"
    jobs = [(c, h) for c in cfgs for h in headers]
    with ThreadPoolExecutor(max_workers=min(16, os.cpu_count() or 1)) as pool:
        outs = list(pool.map(lambda j: (j[0]["id"], aux_lines(j[0], flags, j[1], ctx.work, tree)), jobs))
    # The reference's own spelling where a configuration's differs from the prototypes.tsv row (empty when probing
    # the reference itself: then the dump is that table's rows).
    modes = {}
    if not system:
        for r in ctx.rows(SPELLINGS):
            for c in r["configs"].split(","):
                modes[(r["name"], r["position"], c)] = tuple(() if r["spelling"] == "-" else r["spelling"].split())
    found = {}
    for cid, lines in outs:
        for decl in set(lines):
            m = re.search(r"\(?([A-Za-z_]\w*)\)? \(", decl)
            name = next((w for w in re.findall(r"\(?([A-Za-z_]\w*)\)? \(", decl) if w not in KEYWORDS), None) if m else None
            if name not in ref or ref[name] is None:
                continue
            have = positions(decl[len("extern "):] if decl.startswith("extern ") else decl, name)
            if have is None or have.keys() != ref[name].keys():
                continue
            for pos, want in ref[name].items():
                want = modes.get((name, pos, cid), want)
                if have[pos] != want:
                    ids = found.setdefault((name, pos, " ".join(have[pos]) or "-", " ".join(want) or "-"), [])
                    if cid not in ids:
                        ids.append(cid)
    return found


def listed(rows):
    known, bad = {}, []
    for r in rows(LISTED):
        known[(r["name"], r["position"], r["niji"], r["reference"])] = r["why"]
        if not re.match(r"(scope|reference|twin): \S", r.get("why") or ""):
            bad.append(f"TYPEDEF-SPELLING {r['name']}: {LISTED} gives no reason (why: 'scope: ...', 'reference: ...' or 'twin: ...')")
    return known, bad


def report(found, known, all_ids):
    lines = []
    for (name, pos, niji, want), ids in sorted(found.items()):
        if (name, pos, niji, want) in known:
            continue
        kind = "base" if "-" in (niji, want) else "name"
        cfgs = "every C configuration" if len(ids) == len(all_ids) else ", ".join(ids)
        lines.append(f"TYPEDEF-SPELLING {name} {pos}: {kind}: spelled `{niji}`, the reference `{want}` ({cfgs})")
    for k in sorted(set(known) - set(found)):
        lines.append(f"TYPEDEF-SPELLING {k[0]} {k[1]}: {LISTED} lists `{k[2]}` for `{k[3]}`, but it agrees now: remove the row")
    return lines


def problems(ctx):
    found = find(ctx, getattr(ctx, "system", False))
    rejected = {r["id"] for r in ctx.rows("headers/levels.tsv") if r["reject"] == "1"}
    ids = [c["id"] for c in ctx.cfgs if c["id"] not in rejected and c["language"] == "c"]
    if getattr(ctx, "dump_rows", False):
        for (name, pos, niji, want), cids in sorted(found.items()):
            print(f"{name}\t{pos}\t{niji}\t{want}\t{','.join(cids)}")
    known, bad = listed(ctx.rows)
    return bad + report(found, known, ids)


def main():
    import argparse
    import tempfile
    import types
    sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    import header_check as hc
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--include", default=os.path.join(hc.ROOT, "libc-include"))
    ap.add_argument("--system", action="store_true")
    ap.add_argument("--rows", action="store_true")
    args = ap.parse_args()
    srows, _ = hc.slice_rows()
    must_fail = {x for _, mod in hc.slice_checks() for x in getattr(mod, "must_fail", ())}
    ctx = types.SimpleNamespace(rows=hc.rows, cfgs=hc.rows("spec/abi/ftm-configs.tsv"), slice_rows=srows,
                                must_fail=must_fail, inc=os.path.abspath(args.include), system=args.system,
                                work=tempfile.mkdtemp(prefix="typedef_spelling."), dump_rows=args.rows)
    lines = problems(ctx)
    for p in lines:
        print(f"FAIL {p}", file=sys.stderr if args.rows else sys.stdout)
    print(f"typedef_spelling: {len(lines)} failed", file=sys.stderr)
    return 1 if lines else 0


if __name__ == "__main__":
    sys.exit(main())
