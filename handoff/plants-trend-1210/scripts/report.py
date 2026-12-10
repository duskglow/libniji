import os
import json, collections, statistics as st, datetime as dt
S = os.path.expanduser('~/w/.scratch/PLANTS-TREND-1210/')
J = [x for x in json.load(open(S + 'jobs.json')) if not x.get('nolog')]
def wk(s):
    d = dt.date.fromisoformat(s[:10]); return (d - dt.timedelta(days=d.weekday())).isoformat()[5:]
def per(s):
    if s < '2026-11-27': return 'A 11-20..26'
    if s < '2026-12-08': return 'B 11-27..12-07'
    return 'C 12-08..10'
DAYS = {'A 11-20..26': 7.0, 'B 11-27..12-07': 11.0, 'C 12-08..10': 2.11}  # C ends 12-10T02:30
def q(v, f):
    v = sorted(v); return v[min(len(v) - 1, int(f * (len(v) - 1) + 0.5))] if v else float('nan')
def line(name, xs):
    w = [x['wall'] / 60 for x in xs]
    if not w:
        return
    n = [x['n'] for x in xs]; pp = [(x['wall'] - x['so_wall']) * x['copies'] / x['n'] / 60 for x in xs if x['n']]
    cr = [x['cpu'] / x['wall'] for x in xs if x['cpu']]
    rb = sum(1 for x in xs if x['rebuild_total'] > 0)
    print('%-26s %4d | %5.1f %5.1f %5.1f | %4.0f %4.0f | %5.1f | %4.1f | %4.1f | %3.0f%% | %5.1f %5.1f %5.1f' % (
        name, len(xs), q(w, .5), q(w, .9), sum(w), st.median(n), q(n, .9), st.median(pp) if pp else 0,
        st.median([x['copies'] for x in xs]), st.median(cr) if cr else 0, 100 * rb / len(xs),
        st.median([x['so_wall'] / 60 for x in xs]), st.median([x['rebuild_wall'] / 60 for x in xs]),
        st.median([x['rest'] / 60 for x in xs])))
H = '%-26s %4s | %5s %5s %5s | %4s %4s | %5s | %4s | %4s | %4s | %5s %5s %5s' % (
    'group', 'n', 'med', 'p90', 'sum', 'pl', 'pl90', 'min/p', 'cop', 'cpu/w', 'reb', 'so', 'rebld', 'rest')
print('wall minutes: med/p90/sum; pl = plants per job (median, p90); min/p = per-plant minutes ((wall-so)*copies/n); '
      'cop = copies; cpu/w = cpu-tree/wall; reb = jobs with a product rebuild; so/rebld/rest = median minutes on the critical path')
print('\n== per week (monday)'); print(H)
for k in sorted(set(wk(x['started']) for x in J)):
    line(k, [x for x in J if wk(x['started']) == k])
print('\n== per kind, per period'); print(H)
for p in sorted(DAYS):
    for k in ('library', 'headers', 'tooling', 'tests'):
        line(p + ' ' + k, [x for x in J if per(x['started']) == p and x['kind'] == k])
    line(p + ' ALL', [x for x in J if per(x['started']) == p])
print('\n== per kind, per week'); print(H)
for w in sorted(set(wk(x['started']) for x in J)):
    for k in ('library', 'headers', 'tooling', 'tests'):
        line(w + ' ' + k, [x for x in J if wk(x['started']) == w and x['kind'] == k])
print('\n== wall minutes per day by component (critical path), per period')
print('%-16s %6s | %6s %6s %6s | %5s' % ('period', 'jobs/d', 'so', 'rebld', 'rest', 'total'))
for p in sorted(DAYS):
    xs = [x for x in J if per(x['started']) == p]; d = DAYS[p]
    print('%-16s %6.1f | %6.1f %6.1f %6.1f | %5.1f' % (p, len(xs) / d, sum(x['so_wall'] for x in xs) / 60 / d,
          sum(x['rebuild_wall'] for x in xs) / 60 / d, sum(x['rest'] for x in xs) / 60 / d, sum(x['wall'] for x in xs) / 60 / d))
    for k in ('library', 'headers', 'tooling', 'tests'):
        ys = [x for x in xs if x['kind'] == k]
        print('  %-14s %6.1f | %6.1f %6.1f %6.1f | %5.1f' % (k, len(ys) / d, sum(x['so_wall'] for x in ys) / 60 / d,
              sum(x['rebuild_wall'] for x in ys) / 60 / d, sum(x['rest'] for x in ys) / 60 / d, sum(x['wall'] for x in ys) / 60 / d))
print('\n== plants by build class per period (count, median build s, p90 build s)')
for p in sorted(DAYS):
    c = collections.defaultdict(list)
    for x in J:
        if per(x['started']) != p:
            continue
        for k, v in x['bclass'].items():
            c[k] += [None] * v
    print(p, {k: len(v) for k, v in sorted(c.items())})
bs = collections.defaultdict(list)
for fn in ('mei', 'keke', 'shiki'):
    for l in open(S + 'ana-%s.jsonl' % fn):
        j = json.loads(l)
        for pl in j.get('plants', []):
            if pl['bclass'] in ('rebuilt', 'rebuilt-failed', 'restore-rebuild'):
                bs[(pl['bclass'], pl.get('layout'), fn)].append(pl['bsecs'])
print('product rebuild seconds per plant (class, layout, host): n med p90')
for k in sorted(bs, key=str):
    print(' ', k, len(bs[k]), '%.0f %.0f' % (q(bs[k], .5), q(bs[k], .9)))
so = collections.defaultdict(list)
for x in J:
    if x['so_total']:
        so[(per(x['started']), x['host'])].append(x['so_total'] / max(1, len(x['so_layouts'])))
print('baseline so seconds per copy (period, host): n med p90')
for k in sorted(so):
    print(' ', k, len(so[k]), '%.0f %.0f' % (q(so[k], .5), q(so[k], .9)))
pin = [v for x in J for v in x['plant_in']]
print('plant in (12-09+): n %d med %.0f p90 %.0f' % (len(pin), q(pin, .5), q(pin, .9)) if pin else 'no plant_in')
