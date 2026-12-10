import os, re, json, sys
# map: plants files committed under handoff/ (results or input format: id | file | edit | command | msg) -> {stem: {id: [file, cmd]}}
root = sys.argv[1]
out = {}
for dp, dn, fn in os.walk(os.path.join(root, 'handoff')):
    for f in fn:
        p = os.path.join(dp, f)
        try:
            txt = open(p, errors='replace').read()
        except OSError:
            continue
        if ' | ' not in txt:
            continue
        m = {}
        for line in txt.splitlines():
            if line.startswith('#') or line.count('|') < 3:
                continue
            x = [y.strip() for y in line.split(' | ')]
            if len(x) >= 4 and re.match(r'^[A-Za-z0-9_.+-]+$', x[0]) and '/' in x[1] and ' ' not in x[1]:
                m[x[0]] = [x[1], x[3][:160]]
        if m:
            out[os.path.relpath(p, root)] = m
json.dump(out, open(os.path.expanduser('~/w/.scratch/PLANTS-TREND-1210/pfiles.json'), 'w'))
print(len(out), sum(len(v) for v in out.values()))
