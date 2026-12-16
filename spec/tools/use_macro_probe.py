#!/usr/bin/env python3
"""Probe what a program's own `__USE_*` definition, made after <features.h>, changes in each public header.

    python3 spec/tools/use_macro_probe.py [--include DIR] [--out FILE] [--jobs N] [--headers a.h,b.h] [--against FILE]

Run on the reference system to write spec/abi/use-macro-effects.tsv; `--include DIR` probes libniji's headers
(`-nostdinc -isystem DIR ...`, as header_probe.py) and `--against FILE` then prints every row the two disagree on
(exit 1 if any).

Each configuration is a base mode (BASES) plus a `-include` prelude: `#include <features.h>` and, but for the
baseline, `#define <MACRO>` (an empty definition, the form programs write). A row is a (name, kind) that
header_probe.probe() finds after `#include <header>` with the definition and not without it (`+`), or the other way
round (`-`); names reserved to the implementation are left out. Clean room as header_probe.py: only exit statuses and the line numbers of errors in the probe's own
units are read, never header text or preprocessor output.

Candidates (MACROS): the names consumer source defines or tests (the issue #40 report: ipmitool's `__USE_XOPEN`;
Yohane's scan of its release sources for `#define __USE_*`; results/headers-corpus-2026-11-15.tsv `use-__USE` rows) and the rest of the family of
feature_test_macros(7) levels, so the family is probed whole. A name the reference ignores has no rows.
"""
import argparse, csv, os, shutil, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import header_probe as hp  # noqa: E402

MACROS = ["__USE_ISOC95", "__USE_ISOC99", "__USE_ISOC11", "__USE_POSIX", "__USE_POSIX2", "__USE_POSIX199309",
          "__USE_POSIX199506", "__USE_XOPEN", "__USE_XOPEN_EXTENDED", "__USE_UNIX98", "__USE_XOPEN2K",
          "__USE_XOPEN2KXSI", "__USE_XOPEN2K8", "__USE_XOPEN2K8XSI", "__USE_LARGEFILE", "__USE_LARGEFILE64",
          "__USE_FILE_OFFSET64", "__USE_ATFILE", "__USE_MISC", "__USE_GNU", "__USE_BSD", "__USE_SVID", "__USE_ISOC9X",
          "__USE_EXTERN_INLINES", "__USE_STRING_INLINES", "__USE_FORTIFY_LEVEL"]
# The definition a program makes when it is not empty: __USE_FORTIFY_LEVEL is a number, set to 0 to turn checking off.
VALUES = {"__USE_FORTIFY_LEVEL": "0"}
# Strict ISO C (no __USE_ level in force but ISO C's) and the compiler's default mode (POSIX 2008 and MISC on, X/Open
# and GNU off): the modes in which a program would define one of these names to get more.
BASES = [("c17", "-std=c17"), ("gnu17", "-std=gnu17")]
OUT = os.path.join(hp.ABI, "use-macro-effects.tsv")
COLS = ["macro", "base", "header", "name", "kind", "effect"]


def configs(work, macros):
    """(macro or "", header_probe configuration) per base and macro, the baselines first."""
    out = []
    for bid, flags in BASES:
        for m in [""] + macros:
            pre = os.path.join(work, f"pre.{bid}.{m or 'none'}.h")
            with open(pre, "w") as f:
                f.write("#include <features.h>\n" + (f"#undef {m}\n#define {m} {VALUES.get(m, '')}\n" if m else ""))
            out.append((m, (f"{bid}.{m or 'none'}", "c", f"{flags} -include {pre}", "")))
    return out


def reserved(name):
    """Names reserved to the implementation (C 7.1.3: a leading underscore and an uppercase letter or a second
    underscore), such as include guards: not interface a program uses, and spelled differently in each library."""
    return len(name) > 1 and name[0] == "_" and (name[1] == "_" or name[1].isupper())


def run(headers, macros, jobs):
    work = tempfile.mkdtemp(prefix="use_macro_probe.")
    try:
        names, tags = hp.candidates()
        kw = hp.keywords("c", sorted(set(names) | set(tags)), work)
        names, tags = [n for n in names if n not in kw], [t for t in tags if t not in kw]
        cfgs = configs(work, macros)
        units = [(h, m, c) for h in headers for m, c in cfgs]
        with ThreadPoolExecutor(max_workers=jobs) as ex:
            got = list(ex.map(lambda u: hp.probe(u[0], u[2], names, tags, work, sorted(kw)), units))
    finally:
        shutil.rmtree(work, ignore_errors=True)
    seen = {(h, m, c[0].split(".")[0]): g for (h, m, c), g in zip(units, got)}
    rows = set()
    for (h, m, b), g in seen.items():
        if not m:
            continue
        base = seen[(h, "", b)]
        rows |= {(m, b, h, n, k, "+") for n, k in g - base if not reserved(n)}
        rows |= {(m, b, h, n, k, "-") for n, k in base - g if not reserved(n)}
    return sorted(rows)


def read(path):
    with open(path, newline="") as f:
        return {tuple(r[c] for c in COLS) for r in csv.DictReader((l for l in f if not l.startswith("#")), delimiter="\t")}


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--jobs", type=int, default=max(1, (os.cpu_count() or 2) // 2))
    ap.add_argument("--headers", default="")
    ap.add_argument("--macros", default="", help="comma-separated subset of MACROS")
    ap.add_argument("--include", default="")
    ap.add_argument("--out", default=OUT)
    ap.add_argument("--against", default="", help="FILE: print the rows this run and FILE disagree on")
    a = ap.parse_args()
    if a.include:
        gccinc = subprocess.run(["gcc", "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
        hp.BASE.extend(["-nostdinc", "-isystem", os.path.abspath(a.include), "-isystem", gccinc, *hp.uapi_flags()])
    headers = a.headers.split(",") if a.headers else hp.public_headers()
    macros = a.macros.split(",") if a.macros else MACROS
    rows = run(headers, macros, a.jobs)
    with open(a.out, "w", newline="") as f:
        f.write("\t".join(COLS) + "\n")
        for r in rows:
            f.write("\t".join(r) + "\n")
    print(f"headers {len(headers)}  macros {len(macros)}  rows {len(rows)}")
    if a.against:
        ref = {r for r in read(a.against) if r[0] in macros and r[2] in headers}
        mine = set(rows)
        for r in sorted(ref - mine):
            print("missing\t" + "\t".join(r))
        for r in sorted(mine - ref):
            print("extra\t" + "\t".join(r))
        return 1 if ref != mine else 0
    return 0


if __name__ == "__main__":
    sys.exit(main())
