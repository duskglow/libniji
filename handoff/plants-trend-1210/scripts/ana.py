import sys, os, re, json
# usage on a build host: python3 -I ana.py label... ; one JSON line per plants job log (~/logs/<label>.log)
FIN = re.compile(r'Finished `[^`]+` profile \[[^\]]*\] target\(s\) in (?:(\d+)m )?([0-9.]+)s')
TR = re.compile(r'test result: .* finished in ([0-9.]+)s')
NX = re.compile(r'^\s+Summary \[\s*([0-9.]+)s\]')
VER = re.compile(r'^plants(?:\[copy (\d+)\])?: ([A-Za-z0-9_.+-]+): (CAUGHT|SURVIVED|EQUIVALENT|WARN-RC-ONLY|WARN-NO-MSG|BUILD-TIMEOUT|ERROR)\b(.*)$')
def cargo_times(p):
    b = t = 0.0; nb = 0
    try:
        for line in open(p, errors='replace'):
            m = FIN.search(line)
            if m:
                b += float(m.group(2)) + 60 * float(m.group(1) or 0); nb += 1
            m = TR.search(line)
            if m:
                t += float(m.group(1))
            m = NX.match(line)
            if m:
                t += float(m.group(1))
    except OSError:
        return None
    return dict(build=b, nbuild=nb, test=t, mtime=os.path.getmtime(p))
for lab in sys.argv[1:]:
    p = os.path.expanduser('~/logs/%s.log' % lab)
    if not os.path.exists(p):
        print(json.dumps(dict(label=lab, missing=True))); continue
    j = dict(label=lab, copies=1, so=[], baselines=[], plants=[], results=None, summary=None, prod_line=None,
             mtime=os.path.getmtime(p), size=os.path.getsize(p))
    seen = set()
    for line in open(p, errors='replace'):
        line = line.rstrip('\n')
        if not line.startswith('plants'):
            continue
        m = re.match(r'^plants(?:\[copy \d+\])?: (so|so-traced) ok \(.*layout (\w+).* in ([0-9.]+)s\)', line)
        if m:
            j['so'].append([m.group(1), m.group(2), float(m.group(3))]); continue
        m = re.match(r'^plants(?:\[copy \d+\])?: baseline-(\d+) ok \(sh -c (.*); layout (\w+)\)$', line)
        if m:
            j['baselines'].append([m.group(2)[:200], m.group(3)]); continue
        m = re.match(r'^plants: (\d+) copies', line)
        if m:
            j['copies'] = int(m.group(1)); continue
        m = re.match(r'^plants: products: (\d+) of (\d+) plants read them, (\d+) rebuilt', line)
        if m:
            j['prod_line'] = [int(x) for x in m.groups()]; continue
        m = re.match(r'^plants: (\d+) plants: (.*)$', line)
        if m:
            j['summary'] = line[8:]; continue
        m = re.search(r'the plants file with these results: (\S+)', line)
        if m:
            j['results'] = m.group(1); continue
        m = VER.match(line)
        if m and m.group(4):
            pid = m.group(2); rest = m.group(4)
            if (m.group(1), pid) in seen:
                continue
            seen.add((m.group(1), pid))
            d = dict(id=pid, copy=int(m.group(1) or 1), verdict=m.group(3))
            b = re.search(r'build: (.*)$', rest)
            bs = b.group(1) if b else ''
            if bs.startswith('none'):
                d['bclass'] = 'none'
            elif 'not rebuilt' in bs:
                d['bclass'] = 'baseline-reused'
            elif 'build failed on the mutant' in bs:
                d['bclass'] = 'rebuilt-failed'
            elif 'rebuilt with the mutant' in bs:
                d['bclass'] = 'rebuilt'
            elif 'rebuilt unmutated' in bs:
                d['bclass'] = 'restore-rebuild'
            else:
                d['bclass'] = 'unknown'
            lay = re.search(r'layout (traced|ungrouped)', bs)
            d['layout'] = lay.group(1) if lay else None
            secs = re.findall(r' in ([0-9.]+)s', bs)
            d['bsecs'] = float(secs[0]) if secs and d['bclass'] != 'none' else 0.0
            pin = re.search(r'plant in ([0-9.]+)s', rest)
            d['plant_in'] = float(pin.group(1)) if pin else None
            lg = re.search(r'log (/\S+\.log)', rest)
            if lg:
                d['log'] = lg.group(1); d['cargo'] = cargo_times(lg.group(1))
            j['plants'].append(d)
    if j['results'] and os.path.exists(j['results']):
        files = {}
        for line in open(j['results'], errors='replace'):
            if line.startswith('#') or '|' not in line:
                continue
            f = [x.strip() for x in line.split('|')]
            if len(f) >= 4:
                files[f[0]] = [f[1], f[3][:200]]
        j['files'] = files
        bdir = os.path.dirname(j['results'])
        bl = {}
        for sub in ('logs', 'logs-2', 'logs-3', 'logs-4'):
            for k in range(1, 9):
                q = os.path.join(bdir, sub, 'baseline-%d.log' % k)
                if os.path.exists(q):
                    bl['%s/%d' % (sub, k)] = cargo_times(q)
        j['baseline_logs'] = bl
        try:
            j['dir_ctime'] = os.stat(bdir).st_ctime
            j['dir_mtimes'] = {s: sorted(os.path.getmtime(os.path.join(bdir, s, x)) for x in os.listdir(os.path.join(bdir, s)))
                               for s in os.listdir(bdir) if os.path.isdir(os.path.join(bdir, s))}
        except OSError:
            pass
    print(json.dumps(j))
