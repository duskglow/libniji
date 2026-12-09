"""Summarise the counted probe: per row, median user instructions per call (ctr column 3, instructions; the user-only column reads 0 in the static build) of the 3
libniji and 3 host runs, their spread, the ratio, host allocation calls per call, and whether the
`out` lines (each row's result text) agree. Usage: python3 -I summary.py <work dir>"""
import statistics
import sys
from pathlib import Path

w = Path(sys.argv[1])


def load(side):
    ctr, alloc, out = {}, {}, {}
    for n in (1, 2, 3):
        for line in (w / f"{side}.{n}.err").read_text(errors="replace").splitlines():
            f = line.split("\t")
            if f[0] == "ctr":
                ctr.setdefault(f[1], []).append(float(f[2]))
            elif f[0] == "alloc":
                alloc.setdefault(f[1], []).append(float(f[2]))
            elif f[0] == "out" and n == 1:
                out[f[1]] = "\t".join(f[2:])
    return ctr, alloc, out


nc, _, no = load("niji")
hc, ha, ho = load("host")
print(f"{'row':22} {'niji':>9} {'host':>9} {'ratio':>6} {'spread%':>7} {'h_alloc':>7}")
for row in nc:
    n, h = statistics.median(nc[row]), statistics.median(hc.get(row, [0]))
    spread = max((max(v) - min(v)) / max(min(v), 1) * 100 for v in (nc[row], hc.get(row, [1])))
    a = statistics.median(ha.get(row, [-1]))
    print(f"{row:22} {n:9.1f} {h:9.1f} {n / h if h else 0:6.2f} {spread:7.2f} {a:7.3f}")
for k in no:
    if no[k] != ho.get(k):
        print(f"OUT DIFFERS {k}: niji={no[k]!r} host={ho.get(k)!r}")
print("out lines compared:", len(no))
