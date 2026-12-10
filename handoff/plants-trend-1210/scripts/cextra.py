import os
import json, collections, statistics as st, re
S = os.path.expanduser('~/w/.scratch/PLANTS-TREND-1210/')
J = [x for x in json.load(open(S + 'jobs.json')) if not x.get('nolog')]
C = [x for x in J if x['started'] >= '2026-12-08']; D = 2.11
def q(v, f):
    v = sorted(v); return v[min(len(v) - 1, int(f * (len(v) - 1) + 0.5))] if v else float('nan')
def show(name, xs):
    w = [x['wall'] / 60 for x in xs]
    pp = [(x['wall'] - x['so_wall']) * x['copies'] / x['n'] / 60 for x in xs if x['n']]
    print('  %-34s n %3d  wall med %5.1f p25 %5.1f p75 %5.1f p90 %5.1f | per-plant med %4.1f | min/day %5.1f' % (
        name, len(xs), q(w, .5), q(w, .25), q(w, .75), q(w, .9), st.median(pp) if pp else 0, sum(w) / D))
print('== C (12-08..12-10) groups')
show('ALL', C)
show('no product work (so 0, rebuild 0)', [x for x in C if x['so_wall'] == 0 and x['rebuild_wall'] == 0])
show('baseline so only (no rebuild)', [x for x in C if x['so_wall'] > 0 and x['rebuild_wall'] == 0])
show('so + per-mutant rebuild', [x for x in C if x['rebuild_wall'] > 0])
for h in ('keke', 'mei', 'shiki'):
    show('host ' + h, [x for x in C if x['host'] == h])
    show('host ' + h + ' with products', [x for x in C if x['host'] == h and x['so_wall'] > 0])
show('n <= 6 plants', [x for x in C if x['n'] <= 6])
show('n > 6 plants', [x for x in C if x['n'] > 6])
# plants above 6 per job: their share of the plant phase
cap = sum(max(0, x['n'] - 6) / x['n'] * (x['wall'] - x['so_wall']) for x in C if x['n']) / 60 / D
print('  plant-phase minutes/day spent on plants beyond the 6th of a job: %.0f' % cap)
# extra copies: plant phase at 2 copies -> 3 copies, ideal scaling
ph = sum(x['wall'] - x['so_wall'] for x in C if x['copies'] == 2 and x['n'] >= 3) / 60 / D
print('  plant phase of 2-copy jobs with >=3 plants: %.0f min/day; ideal at 3 copies saves %.0f, at 4 saves %.0f' % (ph, ph / 3, ph / 2))
print('  baseline so wall min/day: %.0f (keke %.0f)' % (sum(x['so_wall'] for x in C) / 60 / D, sum(x['so_wall'] for x in C if x['host'] == 'keke') / 60 / D))
rel = [x for x in C if re.search(r'--release', ' '.join(x['base_cmds']))]
print('  --release jobs:', [(x['label'], x['n'], round(x['wall'] / 60, 1)) for x in rel])
# unmapped rebuild stories
un = collections.Counter()
for x in C:
    if x['rebuild_total'] and not x['nfiles']:
        un[x['label']] += x['rebuild_total'] / 60
print('  rebuild minutes of jobs whose planted files were not found:', un.most_common(8))
print('  kinds of rebuilding jobs in C:', collections.Counter(x['kind'] for x in C if x['rebuild_total']))
print('  baseline command classes of rebuilding jobs:', collections.Counter(
    ('affected' if 'affected' in ' '.join(x['base_cmds']) else ('--test' if '--test' in ' '.join(x['base_cmds']) else 'other')) for x in C if x['rebuild_total']))
for x in sorted((x for x in C if x['rebuild_total']), key=lambda y: -y['rebuild_wall'])[:8]:
    print('   ', x['label'], x['host'], x['n'], 'reb %.0f so %.0f wall %.0f' % (x['rebuild_wall'] / 60, x['so_wall'] / 60, x['wall'] / 60), x['base_cmds'][0][:90])
# the 7-day window the context quotes: 12-02T03..12-09T03, n and kind mix
