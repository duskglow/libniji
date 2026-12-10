import os
import json, glob, re, collections, statistics as st
S = os.path.expanduser('~/w/.scratch/PLANTS-TREND-1210/')
J = [x for x in json.load(open(S + 'jobs.json')) if not x.get('nolog')]
pf = json.load(open(S + 'pfiles.json'))
ana = {}
for fn in glob.glob(S + 'ana-*.jsonl'):
    h = fn.split('ana-')[1].split('.')[0]
    for l in open(fn):
        j = json.loads(l); ana[(h, j['label'])] = j
def per(s):
    return 'A' if s < '2026-11-27' else ('B' if s < '2026-12-08' else 'C')
D = {'A': 7.0, 'B': 11.0, 'C': 2.11}
def q(v, f):
    v = sorted(v); return v[min(len(v) - 1, int(f * (len(v) - 1) + 0.5))] if v else float('nan')
def cmdclass(c):
    if 'affected' in c and '--run' in c: return 'affected --run'
    if re.search(r'cargo (test|nextest)[^;&|]*--release', c): return 'cargo test --release'
    if re.search(r'cargo test -p xtask', c): return 'cargo test -p xtask'
    if re.search(r'cargo (test|nextest)', c): return 'cargo test (debug)'
    if 'python' in c: return 'python spec tool'
    if re.search(r'xtask (static|headers|transcript|check|gen|layout)', c): return 'xtask check'
    if 'tools/' in c or 'validation/' in c or '.sh' in c: return 'shell/tools script'
    return 'other'
# 1. product rebuild seconds by planted file's area, per period
fileof = {}
for x in J:
    for p, m in pf.items():
        pass
reb = collections.defaultdict(float); rebn = collections.Counter()
for x in J:
    j = ana[(x['host'], x['label'])]
    fm = {}
    s = (x['story'] or '').upper()
    for p, m in pf.items():
        if os.path.basename(p).upper().startswith(s) if False else p.split('/')[-1].upper().startswith(s):
            for k, v in m.items():
                fm.setdefault(k, v[0])
    if j.get('files'):
        fm.update({k: v[0] for k, v in j['files'].items()})
    for pl in j['plants']:
        if pl['bclass'] in ('rebuilt', 'rebuilt-failed', 'restore-rebuild'):
            f = fm.get(pl['id'], '?')
            a = '/'.join(f.split('/')[:2]) if f.startswith(('crates/', 'xtask/')) else f.split('/')[0]
            if f.startswith('xtask/src/'):
                a = 'xtask/src/affected+layout' if re.search(r'xtask/src/(affected|layout)', f) else 'xtask/src/(other)'
            reb[(per(x['started']), a)] += pl['bsecs']; rebn[(per(x['started']), a)] += 1
print('== product rebuild minutes/day by planted area (period C, then A)')
for P in ('C', 'A'):
    for k, v in sorted(((k, v) for k, v in reb.items() if k[0] == P), key=lambda kv: -kv[1])[:12]:
        print(' ', P, '%-30s plants %4d  %6.1f min/day (copy-summed)' % (k[1], rebn[k], v / 60 / D[P]))
# 2. rest by test-command class
print('\n== rest (baseline cmds + plant cmds + setup) by command class: jobs, min/day, median rest per plant (min)')
for P in ('A', 'C'):
    g = collections.defaultdict(list)
    for x in J:
        if per(x['started']) == P:
            g[cmdclass(' '.join(x['base_cmds']))].append(x)
    for k, xs in sorted(g.items(), key=lambda kv: -sum(y['rest'] for y in kv[1])):
        pp = [y['rest'] * y['copies'] / y['n'] / 60 for y in xs if y['n']]
        print('  %s %-22s %4d  %6.1f min/day  %4.1f  (wall med %5.1f)' % (P, k, len(xs), sum(y['rest'] for y in xs) / 60 / D[P],
              st.median(pp) if pp else 0, st.median([y['wall'] / 60 for y in xs])))
# 3. reruns: plants jobs per story, rc, later job of the same story
print('\n== plants jobs per story (stories with a plants job since 11-20)')
bys = collections.defaultdict(list)
for x in J:
    bys[x['story']].append(x)
for P in ('A', 'C'):
    ss = [v for v in bys.values() if per(min(y['started'] for y in v)) == P]
    nj = [len(v) for v in ss]
    tot = sum(y['wall'] for v in ss for y in v)
    rer = sum(y['wall'] for v in ss for y in sorted(v, key=lambda z: z['started'])[:-1])
    bad = sum(y['wall'] for v in ss for y in v if y['rc'] != 0)
    pl = [sum(y['n'] for y in v) for v in ss]
    print('  %s stories %d | jobs/story med %.0f p90 %.0f max %d | plants/story med %.0f p90 %.0f | wall: all %.0f min, '
          'all but the last job of each story %.0f min (%.0f%%), rc!=0 %.0f min (%.0f%%)' % (
              P, len(ss), st.median(nj), q(nj, .9), max(nj), st.median(pl), q(pl, .9), tot / 60, rer / 60, 100 * rer / tot, bad / 60, 100 * bad / tot))
rcs = collections.Counter((per(x['started']), x['rc']) for x in J)
print('  rc per period:', sorted(rcs.items()))
# 4. per-plant cargo logs that survive
print('\n== surviving per-plant logs: build s (cargo Finished sum), test s')
for x in J:
    for c in x['cargo']:
        print('  ', x['label'], x['kind'], '%.0f %.0f n%d' % (c['build'], c['test'], c['nbuild']))
