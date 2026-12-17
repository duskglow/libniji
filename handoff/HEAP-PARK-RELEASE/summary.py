"""Median [min-max] per variant, mode and column of counts.sh's raw.tsv."""
import statistics
import sys

COLS = {"hot": ["user instr", "all instr", "faults"], "churn": ["user instr", "all instr", "faults"], "burst": ["kB kept"]}
rows = {}
for line in open(sys.argv[1]):
    f = line.split()
    rows.setdefault((f[1], f[0]), []).append([float(x) for x in f[2:]])
for mode, cols in COLS.items():
    for v in ("base", "head", "glibc"):
        r = rows.get((mode, v), [])
        cells = []
        for c, name in enumerate(cols):
            xs = [x[c] for x in r]
            if xs:
                cells.append(f"{name} {statistics.median(xs):.1f} [{min(xs):.1f}-{max(xs):.1f}]")
        print(f"{mode}\t{v}\tn={len(r)}\t" + "\t".join(cells))
