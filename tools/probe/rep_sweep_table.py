#!/usr/bin/env python3
"""rep_sweep_table.py <set.tsv|copy.tsv>: per (place, size), the median over rounds of each threshold's ns paired
with the same round's 1,280 run, as a ratio to 1,280 (below 1 is faster). Columns: thresholds 512, 2048, 4096, never."""
import sys
from collections import defaultdict
from statistics import median

d = defaultdict(dict)
for line in open(sys.argv[1]):
    r, t, mode, place, size, ns = line.split()
    d[(place, int(size), int(r))][int(t)] = float(ns)
keys = sorted({(p, s) for p, s, _ in d})
thr = [512, 2048, 4096, 1 << 40]
print("place size ns@1280 " + " ".join("r%s" % ("never" if t > 1 << 30 else t) for t in thr))
for p, s in keys:
    rounds = [d[(p, s, r)] for (pp, ss, r) in d if (pp, ss) == (p, s)]
    base = median(x[1280] for x in rounds)
    cols = [median(x[t] / x[1280] for x in rounds) for t in thr]
    print(p, s, "%.1f" % base, " ".join("%.3f" % c for c in cols))
