"""Summarise ldtime logs: per host, build variant and mode, cycles/call (min over rounds of the
per-run medians) and instr/call for stock, libniji and the prototype rows."""
import re
import sys
from collections import defaultdict

ROWS = ["expl", "P_expl", "sinhl", "P_sinhl", "exp2l", "exp10l", "expm1l", "logl", "log2l",
        "log10l", "log1pl", "coshl", "tanhl"]
for path in sys.argv[1:]:
    cyc = defaultdict(list)
    ins = {}
    head = None
    lib = var = None
    cpu = ""
    for line in open(path):
        if line.startswith("model name"):
            cpu = line.split(":", 1)[1].strip()
        m = re.match(r"## round (\d) (\S+) (\S+)", line)
        if m:
            var, lib = m.group(2), m.group(3)
            continue
        f = line.split()
        if len(f) == 6 and f[1] in ("RN", "RU") and var:
            row = f[0]
            # prototype rows: the libm only serves their (zero-rate) fallback
            key = (var, f[1], row if row.startswith("P_") or row == "loop_id" else f"{row}:{lib}")
            cyc[key].append(float(f[2]))
            ins[key] = float(f[4])
    print(f"# {path}: {cpu}")
    for var in ("fma", "sse2"):
        for mode in ("RN", "RU"):
            if (var, mode, "loop_id") not in cyc:
                continue
            print(f"## {var} {mode}: row  stock  niji  dd-proto   (cycles/call; instr in brackets)")
            for r in ROWS:
                if r.startswith("P_"):
                    continue
                s = cyc.get((var, mode, f"{r}:stock"))
                n = cyc.get((var, mode, f"{r}:niji"))
                p = cyc.get((var, mode, f"P_{r}"))
                fmt = lambda v, k: "-" if not v else f"{min(v):.1f} [{ins[k]:.0f}]"
                print(f"  {r:8} {fmt(s, (var, mode, f'{r}:stock')):>14} {fmt(n, (var, mode, f'{r}:niji')):>14}"
                      f" {fmt(p, (var, mode, f'P_{r}')):>14}")
