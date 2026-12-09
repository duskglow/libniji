import os
import sqlite3, sys, gzip, statistics as st, datetime as dt
sys.path.insert(0, os.path.expanduser('~/w/.scratch/GATE-TREND-1209'))
from ana import trains, steps, full
S = os.path.expanduser('~/w/.scratch/GATE-TREND-1209/')
c = sqlite3.connect('file:' + os.path.expanduser('~') + '/state/ops.db?mode=ro', uri=True)
gj = dict(c.execute('select id, gate_job from ci_trains'))
summ = {}
for line in gzip.open(S + 'gt1209-tests.tsv.gz', 'rt'):
    tid, b, name, s = line.rstrip('\n').split('\t')
    if b == '1' and name == 'SUMMARY':
        summ[int(tid)] = float(s)
rows = []
for tid in full:
    j = c.execute('select started, ended from jobs where id=?', (gj[tid],)).fetchone()
    m = {}
    for k in ('load1', 'psi_cpu_some_avg60', 'slots_running', 'temp_max_c'):
        v = [r[0] for r in c.execute("select value from metrics where host='mei' and key=? and time between ? and ?", (k, j[0], j[1]))]
        m[k] = (st.mean(v), max(v)) if v else (float('nan'), float('nan'))
    rows.append((tid, trains[tid]['start'][5:16], summ.get(tid, -1), trains[tid]['wall'], m))
print('id start nextest-run gate-wall | load1 mean/max | psi_cpu mean/max | slots mean/max | temp max')
for tid, s, nx, w, m in rows:
    print('%d %s %4.0f %5.1f | %5.1f/%5.1f | %5.1f/%5.1f | %4.1f/%2.0f | %3.0f' % (
        tid, s, nx, w, *m['load1'], *m['psi_cpu_some_avg60'], *m['slots_running'], m['temp_max_c'][1]))
xs = [(m['load1'][0], nx) for _, _, nx, _, m in rows if nx > 0 and m['load1'][0] == m['load1'][0]]
mx = st.mean(x for x, _ in xs); my = st.mean(y for _, y in xs)
cov = sum((x - mx) * (y - my) for x, y in xs); vx = sum((x - mx) ** 2 for x, _ in xs); vy = sum((y - my) ** 2 for _, y in xs)
print('n=%d corr(load1 mean, nextest run wall)=%.2f; slope %.1f s per unit load' % (len(xs), cov / (vx * vy) ** 0.5, cov / vx))
