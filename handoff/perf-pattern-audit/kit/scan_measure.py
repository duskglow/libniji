#!/usr/bin/env python3
"""Inventory whole-string measures in libniji's boundary crate, with the enclosing function.

Usage: scan_measure.py <repo root> <out tsv>
Columns: file, line, enclosing fn, measure kind, source line (trimmed).
"""
import os
import re
import sys

root, out = sys.argv[1], sys.argv[2]
FN = re.compile(r'\bfn\s+([A-Za-z_][A-Za-z0-9_]*)')
# Whole-string measures: the unbounded readers.
MEASURES = [
    ('strz', re.compile(r'\bstrz::strz\(|(?<![A-Za-z_:])strz\(')),
    ('strz_opt', re.compile(r'\bstrz_opt\(')),
    ('strz_mut', re.compile(r'\bstrz_mut(_z|_or_empty)?\(')),
    ('wcsz', re.compile(r'\bwcsz(_mut)?\(')),
    ('len', re.compile(r'\bstrz::len\(')),
    ('dirent_name', re.compile(r'\bdirent_name\(')),
    ('kstr_bytes', re.compile(r'\.(as_bytes|bytes)\(\)')),
]
rows = []
for base in ('crates/boundary/src',):
    for dp, _, fs in os.walk(os.path.join(root, base)):
        for f in sorted(fs):
            if not f.endswith('.rs'):
                continue
            p = os.path.join(dp, f)
            rel = os.path.relpath(p, root)
            cur = '?'
            in_tests = False
            with open(p, encoding='utf-8') as fh:
                for i, line in enumerate(fh, 1):
                    s = line.strip()
                    if s.startswith('#[cfg(test)]'):
                        in_tests = True
                    if in_tests:
                        continue
                    m = FN.search(s)
                    if m and not s.startswith('//'):
                        cur = m.group(1)
                    if s.startswith('//'):
                        continue
                    for kind, rx in MEASURES:
                        if kind == 'kstr_bytes' and 'path' not in s:
                            continue
                        if rx.search(s):
                            rows.append((rel, i, cur, kind, s[:140]))
                            break
with open(out, 'w', encoding='utf-8') as o:
    for r in rows:
        o.write('\t'.join(str(x) for x in r) + '\n')
from collections import Counter
c = Counter(r[3] for r in rows)
print(len(rows), dict(c))
fc = Counter(os.path.basename(r[0]) for r in rows)
print(fc.most_common(40))
