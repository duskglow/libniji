import json, glob, csv, re, os, collections, statistics as st, datetime as dt
S = os.path.expanduser('~/w/.scratch/PLANTS-TREND-1210/')
pf = json.load(open(S + 'pfiles.json'))
ana = {}
for fn in glob.glob(S + 'ana-*.jsonl'):
    h = fn.split('ana-')[1].split('.')[0]
    for l in open(fn):
        j = json.loads(l); ana[(h, j['label'])] = j
def kind_of(path):
    if re.search(r'(^|/)(tests|benches|examples)/', path) or path.startswith('xtask/tests/'):
        return 'tests'
    if path.startswith(('xtask/', 'tools/', 'records/', 'spec/', 'validation/', 'benchmarks/', 'docs/', '.github/', 'packaging/', 'debian/', 'scripts/', 'ci/', 'website/')):
        return 'tooling'
    if path.startswith(('headers/', 'libc-include/', 'include/')):
        return 'headers'
    if path.startswith(('crates/', 'csys/', 'layout/')):
        return 'library'
    return 'other:' + path.split('/')[0]
def files_for(story, ids, j):
    if j.get('files'):
        return {k: v[0] for k, v in j['files'].items()}
    s = (story or '').upper()
    best = None
    for p, m in pf.items():
        b = os.path.basename(p).upper()
        if not b.startswith(s):
            continue
        cov = sum(1 for i in ids if i in m)
        if cov and (best is None or cov > best[0] or (cov == best[0] and len(p) < len(best[1]))):
            best = (cov, p)
    if not best:
        for p, m in pf.items():
            cov = sum(1 for i in ids if i in m)
            if ids and cov == len(ids) and (best is None or cov > best[0]):
                best = (cov, p)
    if not best:
        return {}
    return {k: v[0] for k, v in pf[best[1]].items() if k in ids}
out = []
for r in csv.reader(open(S + 'jobs_all.tsv'), delimiter='\t'):
    jid, story, host, label, kind, started, wall, cpu, cput, rc, run, role = r
    if role != 'plants' or started < '2026-11-20' or not wall:
        continue
    j = ana.get((host, label))
    wall = float(wall); cput = float(cput or cpu or 0)
    rec = dict(id=int(jid), story=story, host=host, label=label, started=started, wall=wall, cpu=cput, rc=int(rc or -1))
    if not j or j.get('missing'):
        rec['nolog'] = True; out.append(rec); continue
    ids = [p['id'] for p in j['plants']]
    n = len(ids)
    copies = max(1, j.get('copies', 1))
    fm = files_for(story, set(ids), j)
    kinds = collections.Counter(kind_of(fm[i]) for i in ids if i in fm)
    sos = sum(x[2] for x in j['so'])
    reb = collections.defaultdict(float)
    for p in j['plants']:
        if p['bclass'] in ('rebuilt', 'rebuilt-failed', 'restore-rebuild'):
            reb[p['copy']] += p['bsecs']
    rebuild_wall = max(reb.values()) if reb else 0.0
    so_wall = sos / copies if sos else 0.0
    bc = collections.Counter(p['bclass'] + ('/' + p['layout'] if p.get('layout') and p['bclass'] != 'none' else '') for p in j['plants'])
    pin = [p['plant_in'] for p in j['plants'] if p.get('plant_in') is not None]
    rec.update(n=n, copies=copies, so_total=sos, so_wall=so_wall, so_layouts=[x[1] for x in j['so']],
               rebuild_total=sum(reb.values()), rebuild_wall=rebuild_wall, bclass=dict(bc),
               rest=max(0.0, wall - so_wall - rebuild_wall), kinds=dict(kinds), nfiles=len(fm),
               plant_in=pin, base_cmds=[b[0] for b in j['baselines']][:3], summary=j.get('summary'),
               files=sorted(set(fm.values()))[:6],
               cargo=[p['cargo'] for p in j['plants'] if p.get('cargo')], baseline_logs=j.get('baseline_logs'))
    if kinds:
        k = kinds.most_common(1)[0][0]; k = 'tooling' if k.startswith('other') else k
        rec['kind'] = 'library' if kinds.get('library') else k
    else:
        bc0 = ' '.join(rec['base_cmds'])
        rec['kind'] = 'library' if re.search(r'-p niji|--test |xtask so', bc0) else ('tooling' if 'xtask' in bc0 or 'tools/' in bc0 else 'unknown')
    out.append(rec)
json.dump(out, open(S + 'jobs.json', 'w'))
print(len(out), collections.Counter(x.get('kind', 'nolog') for x in out))
print('no files matched:', [x['label'] for x in out if x.get('kind') == 'unknown'][:40])
