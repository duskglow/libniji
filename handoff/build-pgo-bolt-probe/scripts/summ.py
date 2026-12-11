#!/usr/bin/env python3
"""summ.py TSV BASE VARIANT... : the decision-rule numbers of BUILD-PGO-BOLT-PROBE from meas.sh rows
(variant kind name instructions faults). Prints a summary per variant and, with --rows, every row."""
import math
import statistics
import sys

args = [a for a in sys.argv[1:] if not a.startswith("--")]
rows_too = "--rows" in sys.argv
path, base, variants = args[0], args[1], args[2:]
d = {}
for line in open(path):
    p = line.rstrip("\n").split("\t")
    if len(p) != 5:
        continue
    try:
        d[(p[0], p[1], p[2])] = (float(p[3]), float(p[4]))
    except ValueError:
        pass
for v in variants:
    print(f"== {v} vs {base}")
    for kind in ("start", "wl", "call"):
        names = sorted(n for (vv, k, n) in d if vv == base and k == kind and (v, k, n) in d)
        ratios, fdel, out = [], [], []
        for n in names:
            bi, bf = d[(base, kind, n)]
            vi, vf = d[(v, kind, n)]
            if bi <= 0 or vi <= 0:
                out.append(f"  {kind} {n}: base {bi} {v} {vi} (not used)")
                continue
            r = vi / bi
            ratios.append((r, n))
            fdel.append((vf - bf, n))
            out.append(f"  {kind:5} {n:40} {bi:14.2f} {vi:14.2f} {100 * (r - 1):+7.2f}%  faults {bf:.0f} -> {vf:.0f}")
        if not ratios:
            continue
        gm = math.exp(sum(math.log(r) for r, _ in ratios) / len(ratios))
        med = statistics.median(r for r, _ in ratios)
        worst = max(ratios)
        best = min(ratios)
        over1 = sum(1 for r, _ in ratios if r > 1.01)
        fd_med = statistics.median(f for f, _ in fdel)
        fd_max = max(fdel)
        print(f" {kind:5} n={len(ratios):3} geomean {100 * (gm - 1):+6.2f}%  median {100 * (med - 1):+6.2f}%  "
              f"best {100 * (best[0] - 1):+6.2f}% ({best[1]})  worst {100 * (worst[0] - 1):+6.2f}% ({worst[1]})  "
              f">+1%: {over1}" + (f"  faults median {fd_med:+.0f} max {fd_max[0]:+.0f} ({fd_max[1]})" if kind != "call" else ""))
        if rows_too:
            print("\n".join(out))
