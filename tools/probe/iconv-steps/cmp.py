# cmp.py REF NIJI [MAX]: the first differing call of each differing case line (steps.c output).
import re
import sys

g = open(sys.argv[1]).read().splitlines()
n = open(sys.argv[2]).read().splitlines()
limit = int(sys.argv[3]) if len(sys.argv) > 3 else 10
shown = 0
for a, b in zip(g, n):
    if a == b:
        continue
    case, ra = a.split(" => ", 1)
    rb = b.split(" => ", 1)[1]
    ca, cb = re.findall(r"\[[^\]]*\]", ra), re.findall(r"\[[^\]]*\]", rb)
    k = next((i for i, (x, y) in enumerate(zip(ca, cb)) if x != y), min(len(ca), len(cb)))
    x = ca[k] if k < len(ca) else "-"
    y = cb[k] if k < len(cb) else "-"
    j = next((i for i, (p, q) in enumerate(zip(x, y)) if p != q), 0)
    lo = max(0, j - 40)
    f = case.split()
    print("%s %s %s %s %s | call %d" % (f[0], f[1], f[2], f[3], f[4][:60], k))
    print("  g:", x[:4], "...", x[lo:lo + 90])
    print("  n:", y[:4], "...", y[lo:lo + 90])
    shown += 1
    if shown >= limit:
        break
