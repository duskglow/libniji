import os
import gzip, collections, statistics as st, sys
S = os.path.expanduser('~/w/.scratch/GATE-TREND-1209/')
BEFORE = [1076, 1077, 1081, 1087, 1091, 1093, 1097, 1099, 1101, 1103, 1105, 1106, 1108]
AFTER = [1112, 1114, 1120, 1121, 1128, 1129, 1131, 1140, 1141, 1142, 1145, 1136]
t = collections.defaultdict(dict)   # (block,test) -> {tid: secs}
cnt = collections.Counter(); tot = collections.Counter()
for line in gzip.open(S + 'gt1209-tests.tsv.gz', 'rt'):
    tid, b, name, s = line.rstrip('\n').split('\t')
    tid = int(tid)
    if name == 'SUMMARY':
        continue
    t[(b, name)][tid] = float(s); cnt[(tid, b)] += 1; tot[(tid, b)] += float(s)
print('tests per block (count, summed test-seconds):')
for tid in BEFORE + AFTER:
    print(tid, ' '.join('b%s=%d/%.0f' % (b, cnt[(tid, b)], tot[(tid, b)]) for b in '123'))
ratios = collections.defaultdict(list); weights = collections.defaultdict(float)
newt = collections.defaultdict(list); grown = []
for (b, name), d in t.items():
    bv = [d[i] for i in BEFORE if i in d]; av = [d[i] for i in AFTER if i in d]
    if len(bv) >= 5 and len(av) >= 5:
        mb, ma = st.median(bv), st.median(av)
        if mb >= 0.5:
            ratios[b].append(ma / mb); weights[b] += mb
            if ma > 1.5 * mb and ma - mb > 2:
                grown.append((ma - mb, b, name, mb, ma))
    elif len(av) >= 5 and len(bv) == 0:
        newt[b].append((st.median(av), name))
for b in sorted(ratios):
    r = sorted(ratios[b]); n = len(r)
    print('block %s: %d tests >=0.5s on both sides; ratio after/before p10 %.2f p25 %.2f median %.2f p75 %.2f p90 %.2f' % (
        b, n, r[n // 10], r[n // 4], r[n // 2], r[3 * n // 4], r[9 * n // 10]))
for b in sorted(newt):
    v = sorted(newt[b], reverse=True)
    print('block %s: %d new tests, summed median %.0f s; top:' % (b, len(v), sum(x for x, _ in v)))
    for x, nme in v[:8]:
        print('   %.1f %s' % (x, nme[:120]))
print('grown >1.5x and >2s:')
for g in sorted(grown, reverse=True)[:15]:
    print('   +%.1f b%s %s (%.1f -> %.1f)' % (g[0], g[1], g[2][:110], g[3], g[4]))
