import sqlite3, os, re, statistics as st, datetime as dt, csv, collections
S = os.path.expanduser('~/w/.scratch/PLANTS-TREND-1210/')
c = sqlite3.connect('file:' + os.path.expanduser('~/state/ops.db') + '?mode=ro', uri=True)
rows = c.execute("select id,story,host,label,kind,started,wall_s,cpu_s,cpu_tree_s,rc,run from jobs where kind='named' and started>='2026-10-12' and label like '%plant%'").fetchall()
def role(story, label):
    s = (story or '').lower()
    rest = label[len(s):] if s and label.lower().startswith(s) else label
    return 'plants' if 'plant' in rest else 'other(' + re.sub(r'\d+', 'N', rest.strip('-'))[:20] + ')'
w = csv.writer(open(S + 'jobs_all.tsv', 'w'), delimiter='\t')
for r in rows:
    w.writerow(list(r) + [role(r[1], r[3])])
def wk(s):
    d = dt.date.fromisoformat(s[:10]); m = d - dt.timedelta(days=d.weekday())
    return m.isoformat()[5:]
g = collections.defaultdict(list)
for r in rows:
    if not r[6] or r[6] <= 60:
        continue
    g[(wk(r[5]), role(r[1], r[3]) == 'plants')].append(r[6] / 60)
print('week(mon) | trend-metric n med | true-plants n med p90 | other n med')
for k in sorted(set(x[0] for x in g)):
    a = g[(k, True)] + g[(k, False)]; t = sorted(g[(k, True)]); o = g[(k, False)]
    print(k, '| %3d %5.1f | %3d %5.1f %5.1f | %3d %5.1f' % (len(a), st.median(a), len(t), st.median(t) if t else 0,
          t[int(0.9 * (len(t) - 1))] if t else 0, len(o), st.median(o) if o else 0))
print(collections.Counter(role(r[1], r[3]) for r in rows if r[5] >= '2026-11-20').most_common(12))
# anchor week detail
for r in rows:
    if '2026-10-19' <= r[5] < '2026-10-26' and r[6] and r[6] > 60:
        print(r[0], r[2], r[3], r[5][5:16], '%.1f' % (r[6] / 60), r[9])
