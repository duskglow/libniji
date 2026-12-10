import sys, os, re, collections
# usage: python3 -I tmpl.py label...  -> census of plants-log line templates (numbers, paths, names normalised)
cnt = collections.Counter(); ex = {}
for lab in sys.argv[1:]:
    p = os.path.expanduser('~/logs/%s.log' % lab)
    if not os.path.exists(p):
        cnt['MISSING-LOG'] += 1
        continue
    for line in open(p, errors='replace'):
        if not line.startswith('plants'):
            continue
        t = re.sub(r'^plants(\[copy \d+\])?: ', 'P: ', line.rstrip())
        t = re.sub(r'^P: [A-Za-z0-9_.+-]+: ', 'P: <id>: ', t)
        t = re.sub(r'\(rc [^;]*;', '(rc ..;', t)
        t = re.sub(r'/\S+', '<path>', t)
        t = re.sub(r'\d+(\.\d+)?', 'N', t)
        t = re.sub(r'\(sh -c [^;]*;', '(sh -c ..;', t)
        t = t[:150]
        cnt[t] += 1
for t, n in cnt.most_common(80):
    print(n, t)
