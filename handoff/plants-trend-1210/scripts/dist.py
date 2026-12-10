import os
import csv, collections
S = os.path.expanduser('~/w/.scratch/PLANTS-TREND-1210/')
B = [0, 2, 5, 10, 20, 30, 45, 60, 1e9]
def per(s):
    if '2026-10-19' <= s < '2026-10-26': return '0 anchor 10-19..25'
    if '2026-11-02' <= s < '2026-11-09': return '1 11-02..08'
    if '2026-11-09' <= s < '2026-11-20': return '2 11-09..19'
    if '2026-11-20' <= s < '2026-11-27': return '3 11-20..26'
    if '2026-11-27' <= s < '2026-12-08': return '4 11-27..12-07'
    if s >= '2026-12-08': return '5 12-08..10'
    return None
g = collections.defaultdict(list); hosts = collections.defaultdict(collections.Counter)
for r in csv.reader(open(S + 'jobs_all.tsv'), delimiter='\t'):
    if r[11] != 'plants' or not r[6] or float(r[6]) <= 60:
        continue
    p = per(r[5])
    if p:
        g[p].append(float(r[6]) / 60); hosts[p][r[2]] += 1
print('| period | n | <2 | 2-5 | 5-10 | 10-20 | 20-30 | 30-45 | 45-60 | >60 | p25 | median | p90 | hosts |')
print('|---|---|---|---|---|---|---|---|---|---|---|---|---|---|')
for p in sorted(g):
    v = sorted(g[p]); n = len(v)
    c = [sum(1 for x in v if B[i] <= x < B[i + 1]) for i in range(len(B) - 1)]
    print('| %s | %d | %s | %.1f | %.1f | %.1f | %s |' % (p[2:], n, ' | '.join('%d%%' % round(100 * k / n) for k in c),
          v[n // 4], v[n // 2] if n % 2 else (v[n // 2 - 1] + v[n // 2]) / 2, v[int(0.9 * (n - 1) + 0.5)],
          ' '.join('%s %d' % kv for kv in sorted(hosts[p].items()))))
