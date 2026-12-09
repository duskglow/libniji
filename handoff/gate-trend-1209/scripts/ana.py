import os
import csv, sys, statistics as st, collections
S = os.path.expanduser('~/w/.scratch/GATE-TREND-1209/')
trains = {}
for r in csv.reader(open(S + 'trains.tsv'), delimiter='\t'):
    trains[int(r[0])] = dict(start=r[1], verdict=r[3], rc=r[6], wall=float(r[7]), cpu=float(r[9]))
steps = collections.defaultdict(dict); tier = {}
for r in csv.reader(open(S + 'steps.tsv'), delimiter='\t'):
    i = int(r[0])
    if r[1] == 'TIER':
        tier[i] = r[2].split()[1]; continue
    try:
        steps[i][r[1].rstrip(':')] = float(r[2].rstrip('s'))
    except Exception:
        pass
full = [i for i in sorted(trains) if tier.get(i) == 'Full']
K = ['so/total', 'so/libc-archive', 'test/tests-nextest', 'test/tests-native-nextest', 'test/test-sets',
     'test/tests-interposed-niji-boundary', 'test/rust-dylib', 'test/conformance']
if __name__ == '__main__':
    print('id start verdict wall cpu |', ' '.join(k.split('/')[-1][:8] for k in K))
    for i in full:
        s = steps[i]; t = trains[i]
        print(i, t['start'][5:16], t['verdict'][:3], '%.1f %d |' % (t['wall'], t['cpu']),
              ' '.join('%.0f' % s.get(k, -1) for k in K))
