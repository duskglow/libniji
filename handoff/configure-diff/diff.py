#!/usr/bin/env python3
"""CONFIGURE-DIFF diff: compare <run>/probes/<pkg>.{stockA,stockB,niji}.tsv per probe.

  noisy      stockA != stockB (the stock-vs-stock control): the probe is not deterministic, never counted as a
             libniji difference (listed in noise.tsv so a later normalisation can remove it)
  differing  stockA == stockB != niji (a missing key counts as "<absent>")
Writes <run>/diff.tsv (pkg, class, key, stock, libniji), <run>/noise.tsv, <run>/summary.txt; prints the summary.
Class is a first guess from the probe's name (header / decl / func / type / lib / other); the report says what each
libniji row really is after reading the probe's test program.
Two stock sides (cdiff.sh -s): stockA/stockB are stock 2.41 (trixie), s239 is stock 2.39 (Ubuntu noble, installed
after the niji run). diff.tsv then has two more columns, stock239 and vs: every differing row (libniji != 2.41) is
  libniji-vs-both  libniji also differs from 2.39 (a libniji difference to explain or fix)
  2.41-only        libniji answers as 2.39 (the difference is 2.41 versus libniji's 2.39 base)
  no-s239          the package has no s239 run (swap failed or the run predates -s): not classed
Rows where libniji answers as 2.41 but 2.39 differs (2.41 behaviour libniji already has) go to as241.tsv.
Rerun (cdiff.sh, signals.py): a differing package whose check's conftest ended by a signal on a side is configured
once more on every side in <run>/rerun; with --rerun a row of such a package stays only if the rerun still differs
on that probe, rerun.tsv says what became of each of its rows, and summary.txt ends with "cdiff: RESULT rerun=..".
Usage: diff.py <run dir> [--sides A,B] [--rerun]   (--sides stockA,stockB = the stock-vs-stock run, expected 0)
"""
import os
import re
import sys

ABSENT = "<absent>"
VOLATILE = re.compile(r"^(ac:[^:]*:ac_cv_env_|ac:[^:]*:(ac_cv_build|ac_cv_host|ac_cv_target)$)")


def load(path):
    d = {}
    if not os.path.exists(path):
        return None
    with open(path, encoding="utf-8", errors="replace") as f:
        for line in f:
            k, _, v = line.rstrip("\n").partition("\t")
            d[k] = v
    return d


def klass(key):
    var = key.rsplit(":", 1)[-1]
    lk = key.lower()
    if re.search(r"ac_cv_header_|has header|_h$|^have_.*_h$", lk) or re.search(r"HAVE_\w+_H$", var):
        return "header"
    if re.search(r"have_decl_|has symbol|value of define|_decl$|decl_", lk):
        return "decl"
    if re.search(r"ac_cv_type_|sizeof|size of|alignment of|ac_cv_member_|has member|_type$|type \"|alignof", lk):
        return "type"
    if re.search(r"ac_cv_lib_|ac_cv_search_|^acout:|library ", lk):
        return "lib"
    if re.search(r"ac_cv_func_|checking for function|have_[a-z0-9_]+$|^perl:.*:d_", lk) or var.startswith("HAVE_"):
        return "func"
    return "other"


def status(run, p):
    st = {}
    path = os.path.join(run, "pkgs", p, "out", "status.txt")
    if os.path.exists(path):
        for line in open(path, errors="replace"):
            m = re.match(r"cdiff: configure (\w+) rc=(\d+) files=(\d+)", line)
            if m:
                st[m.group(1)] = "rc=%s files=%s" % (m.group(2), m.group(3))
            m = re.match(r"cdiff: source .* got=(\S*)", line)
            if m:
                st["version"] = m.group(1)
            if line.startswith("cdiff: swap rc="):
                st["swap"] = line.split()[2]
    return st


def package(run, p, sides, two):
    """One package's comparison: None when it has no data, else (rows, noise, as241, probes, noisy, differing)."""
    A, B, N = (load(os.path.join(run, "probes", "%s.%s.tsv" % (p, s))) for s in sides)
    S = load(os.path.join(run, "probes", "%s.s239.tsv" % p)) if two else None
    if A is None or N is None:
        return None
    B = B if B is not None else A
    keys = sorted(set(A) | set(B) | set(N))
    rows, noise, as241 = [], [], []
    nn = nd = 0
    for k in keys:
        if VOLATILE.match(k):
            continue
        a, b, n = A.get(k, ABSENT), B.get(k, ABSENT), N.get(k, ABSENT)
        if a != b:
            nn += 1
            noise.append((p, k, a, b))
        elif n != a:
            nd += 1
            if not two:
                rows.append((p, klass(k), k, a, n))
                continue
            s = S.get(k, ABSENT) if S is not None else "-"
            v = "no-s239" if S is None else ("2.41-only" if n == s else "libniji-vs-both")
            rows.append((p, klass(k), k, a, n, s, v))
        elif S is not None and S.get(k, ABSENT) != n:
            as241.append((p, klass(k), k, a, n, S.get(k, ABSENT)))
    return rows, noise, as241, len(keys), nn, nd


def rerun_rows(p, first, again):
    """The rows a package keeps after its one rerun: a first-run row stays only if the rerun has the same probe
    differing (with the rerun's values: its conftests were not killed). A rerun without data keeps the first run's
    rows. Returns (kept rows, [(pkg, probe, kept|dropped, why)])."""
    if again is None:
        return first, [(p, r[2], "kept", "rerun-nodata") for r in first]
    later = {r[2]: r for r in again[0]}
    kept, report = [], []
    for r in first:
        if r[2] in later:
            kept.append(later[r[2]])
            report.append((p, r[2], "kept", "still-differs"))
        else:
            report.append((p, r[2], "dropped", "rerun-agrees"))
    return kept, report


def main():
    run = sys.argv[1]
    sides = ("stockA", "stockB", "niji")
    tag = ""
    if "--sides" in sys.argv:
        a, b = sys.argv[sys.argv.index("--sides") + 1].split(",")
        sides = (a, a, b)
        tag = "-%s-%s" % (a, b)
    # --rerun: <run>/rerun holds the one rerun of the packages signals.py listed (cdiff.sh); there is never a second.
    again_dir = os.path.join(run, "rerun") if "--rerun" in sys.argv and not tag else None
    again_pkgs = set()
    if again_dir and os.path.isdir(os.path.join(again_dir, "pkgs")):
        again_pkgs = set(os.listdir(os.path.join(again_dir, "pkgs")))
    pkgs = sorted(os.listdir(os.path.join(run, "pkgs")))
    rows, noise, summ, as241, report = [], [], [], [], []
    tot = [0, 0, 0, 0]
    two = not tag and any(f.endswith(".s239.tsv") for f in os.listdir(os.path.join(run, "probes")))
    vs = {"libniji-vs-both": 0, "2.41-only": 0, "no-s239": 0}
    for p in pkgs:
        st = status(run, p)
        got = package(run, p, sides, two)
        if got is None:
            summ.append("%-28s NODATA %s" % (p, " ".join("%s:%s" % kv for kv in sorted(st.items()))))
            continue
        prow, pnoise, pas241, nk, nn, nd = got
        note = ""
        if p in again_pkgs:
            prow, lines = rerun_rows(p, prow, package(again_dir, p, sides, two))
            report += lines
            nd = len(prow)
            note = " rerun:kept=%d,dropped=%d" % (sum(1 for x in lines if x[2] == "kept"),
                                                  sum(1 for x in lines if x[2] == "dropped"))
        rows += prow
        noise += pnoise
        as241 += pas241
        if two:
            for r in prow:
                vs[r[6]] += 1
        prim = sum(1 for r in prow if r[2].split(":", 1)[0] in ("ac", "meson", "cmake", "perl"))
        tot[0] += 1; tot[1] += nk; tot[2] += nn; tot[3] += nd
        summ.append("%-28s probes=%-6d noisy=%-4d differing=%-4d primary=%-4d %s%s" % (
            p, nk, nn, nd, prim, " ".join("%s:%s" % kv for kv in sorted(st.items())), note))
    with open(os.path.join(run, "diff%s.tsv" % tag), "w") as f:
        f.write("pkg\tclass\tprobe\tstock\tlibniji" + ("\tstock239\tvs" if two else "") + "\n")
        for r in rows:
            f.write("\t".join(r) + "\n")
    if two:
        with open(os.path.join(run, "as241.tsv"), "w") as f:
            f.write("pkg\tclass\tprobe\tstock\tlibniji\tstock239\n")
            for r in as241:
                f.write("\t".join(r) + "\n")
    with open(os.path.join(run, "noise%s.tsv" % tag), "w") as f:
        for r in noise:
            f.write("\t".join(r) + "\n")
    if again_dir is not None:
        with open(os.path.join(run, "rerun.tsv"), "w") as f:
            f.write("pkg\tprobe\trow\twhy\n")
            for r in report:
                f.write("\t".join(r) + "\n")
    summ.append("TOTAL packages=%d probes=%d noisy=%d differing=%d" % tuple(tot))
    if two:
        summ.append("TWO-SIDE " + " ".join("%s=%d" % kv for kv in sorted(vs.items())) + " as241=%d" % len(as241))
    if again_dir is not None:
        # A summary line, not a compared one (the cdiff step's `results` is ^TWO-SIDE): the verdict shows it.
        summ.append("cdiff: RESULT rerun=%d rerun-kept=%d rerun-dropped=%d" % (
            len(again_pkgs), sum(1 for x in report if x[2] == "kept"), sum(1 for x in report if x[2] == "dropped")))
    with open(os.path.join(run, "summary%s.txt" % tag), "w") as f:
        f.write("\n".join(summ) + "\n")
    print("\n".join(summ[-60:]))


if __name__ == "__main__":
    main()
