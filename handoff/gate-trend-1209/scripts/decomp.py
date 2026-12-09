import os
import sys, statistics as st, collections, gzip
sys.path.insert(0, os.path.expanduser('~/w/.scratch/GATE-TREND-1209'))
from ana import trains, steps, full, tier
S = os.path.expanduser('~/w/.scratch/GATE-TREND-1209/')
TURBO = '2026-12-08T06:21'
def heavy(i):
    return steps[i].get('test/test-sets', 0) > 100
# per day: trains, direct share, heavy share, median wall
day = collections.defaultdict(list)
for i in sorted(trains):
    d = trains[i]['start'][:10] if trains[i]['start'] < '2026-12-08T06:21' or trains[i]['start'][:10] != '2026-12-08' else '2026-12-08b'
    day[d].append(i)
print('day      trains direct full(light/heavy) | wall med all | full-light wall/cpu med | full-heavy wall/cpu med')
for d in sorted(day):
    ids = day[d]; dr = [i for i in ids if tier.get(i) == 'Direct']
    fl = [i for i in ids if tier.get(i) == 'Full' and not heavy(i)]
    fh = [i for i in ids if tier.get(i) == 'Full' and heavy(i)]
    m = lambda xs, k: ('%.1f' % st.median([trains[i][k] for i in xs])) if xs else '-'
    print('%-11s %2d  %2d  %2d/%2d | %5s | %s/%s | %s/%s' % (d, len(ids), len(dr), len(fl), len(fh), m(ids, 'wall'), m(fl, 'wall'), m(fl, 'cpu'), m(fh, 'wall'), m(fh, 'cpu')))
# step medians per group, green or red with complete steps
grp = {'before-light': [], 'before-heavy': [], 'after-light': [], 'after-heavy': []}
for i in full:
    if 'test/conformance' not in steps[i] or trains[i]['start'] < '2026-12-01T04':
        continue
    side = 'before' if trains[i]['start'] < TURBO else 'after'
    grp[side + ('-heavy' if heavy(i) else '-light')].append(i)
print()
for g, v in grp.items():
    print(g, len(v), v)
keys = collections.Counter(k for i in full for k in steps[i])
rows = []
for k in keys:
    if not (k.startswith('test/') or k.startswith('so/total') or k.startswith('validation/') or k.startswith('so/libc-archive')):
        continue
    med = {g: st.median([steps[i].get(k, 0) for i in v]) for g, v in grp.items()}
    rows.append((k, med))
print('\nstep medians (s): before-light after-light | before-heavy after-heavy')
for k, med in sorted(rows, key=lambda r: -r[1]['after-heavy'])[:16]:
    print('%-40s %6.0f %6.0f | %6.0f %6.0f' % (k, med['before-light'], med['after-light'], med['before-heavy'], med['after-heavy']))
for g, v in grp.items():
    print(g, 'wall med %.1f (min %.1f max %.1f) cpu med %.0f (min %.0f max %.0f)' % (
        st.median([trains[i]['wall'] for i in v]), min(trains[i]['wall'] for i in v), max(trains[i]['wall'] for i in v),
        st.median([trains[i]['cpu'] for i in v]), min(trains[i]['cpu'] for i in v), max(trains[i]['cpu'] for i in v)))
# named long tests per train
W = ['header_check_cache_follows_its_inputs', 'init_prefixed_interpreter_trace_reads_no_host_file', 'statistics_never_read_below_the_blocks_live', 'time_gaps_hold_across_forced_clock_edges']
seen = collections.defaultdict(dict)
for line in gzip.open(S + 'gt1209-tests.tsv.gz', 'rt'):
    tid, b, name, s = line.rstrip('\n').split('\t')
    for w in W:
        if w in name:
            seen[w][int(tid)] = float(s)
for w in W:
    d = seen[w]
    print('%s: first train %s; ' % (w, min(d) if d else '-') + ' '.join('%d:%.0f' % (i, d[i]) for i in sorted(d) if i >= 1103))
