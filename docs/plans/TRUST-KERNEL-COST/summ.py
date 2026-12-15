import sys, collections, statistics as st
# usage: summ.py <out> [ref]: per combo mean/median kernel+user; paired per-round kernel delta vs ref (median, IQR)
u = collections.defaultdict(dict); k = collections.defaultdict(dict); f = collections.defaultdict(dict)
order = []
for line in open(sys.argv[1]):
    p = line.split()
    if len(p) < 3 or not p[1].startswith('r') or not p[1][1:].isdigit():
        continue
    c, r = p[0], int(p[1][1:])
    vals = {}
    for x in p[2:]:
        a = x.split(',')
        if len(a) >= 2:
            try: vals[a[1]] = float(a[0])
            except ValueError: pass
    if c not in order:
        order.append(c)
    u[c][r] = vals.get('instructions:u', 0); k[c][r] = vals.get('instructions:k', 0); f[c][r] = vals.get('page-faults', 0)
ref = sys.argv[2] if len(sys.argv) > 2 else order[0]
def q(xs):
    xs = sorted(xs); n = len(xs)
    return xs[n // 4], st.median(xs), xs[(3 * n) // 4]
for c in order:
    rs = sorted(set(k[c]) & set(k[ref]))
    dk = [k[c][r] - k[ref][r] for r in rs]; du = [u[c][r] - u[ref][r] for r in rs]
    lo, med, hi = q(dk)
    print(f"{c:10s} n={len(rs):2d} kernel med={st.median(k[c].values()):9.0f} user med={st.median(u[c].values()):8.0f} "
          f"faults={st.mean(f[c].values()):5.1f} | paired dk vs {ref}: median {med:+7.0f} IQR [{lo:+7.0f},{hi:+7.0f}] mean {st.mean(dk):+7.0f}; du median {st.median(du):+5.0f}")
