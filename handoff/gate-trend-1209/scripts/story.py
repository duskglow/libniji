import os
import sqlite3, statistics as st, collections
c = sqlite3.connect('file:' + os.path.expanduser('~') + '/state/ops.db?mode=ro', uri=True)
gate_ids = set(r[0] for r in c.execute('select gate_job from ci_trains where gate_job is not null'))
print('kinds since 11-20:', c.execute("select kind, count(*) from jobs where started>='2026-11-20' group by kind").fetchall())
def per(start):
    s = start[:10]
    if s <= '2026-12-03': return 'A 11-27..12-03' if s >= '2026-11-27' else None
    if s >= '2026-12-08' and start < '2026-12-08T06:21': return 'B 12-08 pre'
    if s >= '2026-12-08': return 'C 12-08..09'
    return 'X 12-04..07'
def q(t):
    return [r for r in c.execute("select id,host,label,kind,started,wall_s,coalesce(cpu_tree_s,cpu_s),rc from jobs where started>='2026-11-27' and wall_s is not null and rc=0 and " + t) if r[0] not in gate_ids]
for name, cond in (('story gate', "(label like '%gate%' and label not like 'ci-gate%')"), ('plants', "label like '%plant%'")):
    rows = q(cond)
    g = collections.defaultdict(list)
    for r in rows:
        p = per(r[4])
        if p: g[(p, r[1])].append(r); g[(p, 'ALL')].append(r)
    print('\n%s jobs (rc 0): period host n | wall min p25/med/p75 | cpu min med' % name)
    for k in sorted(g):
        v = g[k]; w = sorted(x[5] / 60 for x in v); cp = [x[6] / 60 for x in v if x[6]]
        n = len(w)
        print('%-14s %-6s %3d | %5.1f/%5.1f/%5.1f | %s' % (k[0], k[1], n, w[n // 4], st.median(w), w[3 * n // 4], ('%.0f' % st.median(cp)) if cp else '-'))
    kinds = collections.Counter((per(r[4]), r[3]) for r in rows)
    print('kinds:', sorted((k, v) for k, v in kinds.items() if k[0]))
