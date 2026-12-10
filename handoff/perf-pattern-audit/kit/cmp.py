#!/usr/bin/env python3
"""Compare tailcost runs from a jobrun log.

Usage: cmp.py <log> <glibc section> <niji section> [<glibc section 2> <niji section 2>]
A section is the text after '== ' (e.g. 'glibc run 1'). With a second pair, prints the largest
difference between the pairs (determinism). Rows with several inputs get slopes per 1000 units.
"""
import sys

runs, cur = {}, None
for line in open(sys.argv[1], encoding='utf-8', errors='replace'):
    line = line.rstrip('\n')
    if line.startswith('== '):
        cur = line[3:]
        runs[cur] = {}
        continue
    if cur and line.count('\t') == 2:
        name, t, v = line.split('\t')
        try:
            runs[cur][(name, int(t))] = float(v)
        except ValueError:
            pass
g, n = runs.get(sys.argv[2], {}), runs.get(sys.argv[3], {})
if len(sys.argv) > 5:
    g2, n2 = runs.get(sys.argv[4], {}), runs.get(sys.argv[5], {})
    dg = max((abs(g[k] - g2[k]) for k in g if k in g2), default=0)
    dn = max((abs(n[k] - n2[k]) for k in n if k in n2), default=0)
    print(f'drift (max abs per call): glibc {dg:.2f}, libniji {dn:.2f}')
names = []
for (m, _t) in n:
    if m not in names:
        names.append(m)
print('| row | glibc by input | libniji by input | glibc /1000 | libniji /1000 | libniji-glibc (2nd input) |')
print('|---|---|---|---:|---:|---:|')
for m in names:
    ts = sorted(t for (x, t) in n if x == m)
    gv = [g.get((m, t), float('nan')) for t in ts]
    nv = [n[(m, t)] for t in ts]
    span = (ts[-1] - ts[0]) / 1000.0
    gs = f'{(gv[-1] - gv[0]) / span:.0f}' if span else '-'
    ns = f'{(nv[-1] - nv[0]) / span:.0f}' if span else '-'
    i = 1 if len(ts) > 1 else 0
    fmt = lambda xs: ' / '.join(f'{x:.2f}' if x < 10 else f'{x:.0f}' for x in xs)
    print(f'| {m} | {fmt(gv)} | {fmt(nv)} | {gs} | {ns} | {nv[i] - gv[i]:+.1f} |')
