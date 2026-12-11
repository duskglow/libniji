#!/usr/bin/env python3
"""rep_window_table.py <out.tsv>: per (binary, mode, place, size), the median over rounds of each setting's ns
paired with the same round's "rep" run, as a ratio to "rep" (below 1: faster than the rep string), with the
10-90% range of vec/rep. Columns: ns@rep, vec/rep [p10 p90], def/rep; a "best" column names the faster of rep and
vec when the medians differ by more than the vec/rep range allows."""
import sys
from collections import defaultdict
from statistics import median, quantiles

d = defaultdict(dict)
for line in open(sys.argv[1]):
    r, b, c, mode, place, size, ns = line.split()
    d[(b, mode, place, int(size))].setdefault(int(r), {})[c] = float(ns)
print("bin mode place size ns@rep vec/rep p10 p90 def/rep best")
for k in sorted(d):
    rounds = [x for x in d[k].values() if {"rep", "vec", "def"} <= x.keys()]
    if len(rounds) < 3:
        continue
    vr = sorted(x["vec"] / x["rep"] for x in rounds)
    q = quantiles(vr, n=10)
    m = median(vr)
    best = "vec" if q[-1] < 1 else "rep" if q[0] > 1 else "tie"
    print(*k, "%.1f" % median(x["rep"] for x in rounds), "%.3f" % m, "%.3f" % q[0], "%.3f" % q[-1],
          "%.3f" % median(x["def"] / x["rep"] for x in rounds), best)
