import sqlite3, os, re, statistics as st, datetime as dt, csv
S = os.path.expanduser('~/w/.scratch/PLANTS-TREND-1210/')
c = sqlite3.connect('file:' + os.path.expanduser('~/state/ops.db') + '?mode=ro', uri=True)
print(c.execute("select sql from sqlite_master where name='stories'").fetchone()[0])
print(c.execute("select sql from sqlite_master where name='settings'").fetchone()[0])
for r in c.execute("select * from events where (reason like '%anchor%' or reason like '%trend%plant%') order by time limit 15"):
    print(str(r)[:300])
rows = c.execute("select j.id,j.story,j.host,j.label,j.kind,j.started,j.wall_s,j.cpu_s,j.cpu_tree_s,j.rc,j.run from jobs j where j.kind='named' and j.started>='2026-11-06' and j.label like '%plant%'").fetchall()
w = csv.writer(open(S + 'jobs.tsv', 'w'), delimiter='\t')
for r in rows:
    w.writerow(r)
print(len(rows))
# rolling 7-day baseline as trend.measure computes it, once a day at 03:00Z
def P(s):
    return dt.datetime.strptime(s[:19], '%Y-%m-%dT%H:%M:%S')
d = dt.datetime(2026, 11, 20, 3)
while d < dt.datetime(2026, 12, 10, 4):
    hi = d - dt.timedelta(hours=24); lo = hi - dt.timedelta(days=7)
    xs = [r[6] / 60 for r in rows if r[6] and r[6] > 60 and re.search('plant', r[3]) and lo <= P(r[5]) < hi]
    print(d.strftime('%m-%d'), len(xs), '%.1f' % st.median(xs) if xs else '-')
    d += dt.timedelta(days=1)
