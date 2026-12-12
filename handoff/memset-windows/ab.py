#!/usr/bin/env python3
# LAB-ONLY: analysis of tools/probe/rep_window.sh output, not needed to build or test libniji.
"""ab.py <out.tsv>: per (mode, place, size), medians over rounds (paired within a round) of
new.def/base.def with p10/p90, and for each binary whether "def" ran the faster kernel.
best: vec if p90(vec/rep) < 1, rep if p10(vec/rep) > 1, else tie (median over both binaries' rounds).
pick: which setting def is closer to (|def-rep| vs |def-vec|, medians)."""
import sys
from collections import defaultdict
from statistics import median, quantiles

d = defaultdict(lambda: defaultdict(dict))
for line in open(sys.argv[1]):
    r, b, c, mode, place, size, ns = line.split()
    d[(mode, place, int(size))][int(r)][(b, c)] = float(ns)

print("mode place size  new/base p10 p90 | vec/rep p10 p90 best | pick_base pick_new | verdict")
bad = 0
for k in sorted(d):
    rounds = [x for x in d[k].values() if len(x) == 6]
    if len(rounds) < 3:
        continue
    nb = sorted(x[("new", "def")] / x[("base", "def")] for x in rounds)
    vr = sorted(x[(b, "vec")] / x[(b, "rep")] for x in rounds for b in ("base", "new"))
    qn, qv = quantiles(nb, n=10), quantiles(vr, n=10)
    best = "vec" if qv[-1] < 1 else "rep" if qv[0] > 1 else "tie"

    def pick(b):
        dd = median(x[(b, "def")] for x in rounds)
        rr = median(x[(b, "rep")] for x in rounds)
        vv = median(x[(b, "vec")] for x in rounds)
        return "rep" if abs(dd - rr) <= abs(dd - vv) else "vec"

    pb, pn = pick("base"), pick("new")
    ok = best == "tie" or pn == best
    slower = qn[0] > 1
    verdict = "ok" if ok and not slower else "SLOWER" if slower else "MISS"
    bad += verdict != "ok"
    print(*k, "%.3f %.3f %.3f" % (median(nb), qn[0], qn[-1]), "| %.3f %.3f %.3f %s" % (median(vr), qv[0], qv[-1], best),
          "|", pb, pn, "|", verdict)
print("rows not ok:", bad)
