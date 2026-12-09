import os
# run on the gate host: python3 ext.py <out> <id:label> ...  (reads ~/logs, writes per-test times)
import re, sys, os
out = open(sys.argv[1], 'w')
pat = re.compile(r'^\s+(PASS|SLOW|FAIL|LEAK)\S*\s+\[\s*([0-9.]+)s\]\s+(?:\(\s*\d+/\d+\)\s+)?(.*)$')
for arg in sys.argv[2:]:
    tid, lab = arg.split(':')
    p = os.path.expanduser('~/logs/%s.affected.log' % lab)
    if not os.path.exists(p):
        continue
    block = 0
    for line in open(p, errors='replace'):
        if 'Starting ' in line and ' tests across ' in line:
            block += 1
            continue
        m = pat.match(line)
        if m and m.group(1) in ('PASS', 'FAIL', 'LEAK'):
            out.write('%s\t%d\t%s\t%s\n' % (tid, block, m.group(3).strip(), m.group(2)))
        m2 = re.match(r'^\s+Summary \[\s*([0-9.]+)s\]', line)
        if m2:
            out.write('%s\t%d\tSUMMARY\t%s\n' % (tid, block, m2.group(1)))
