#!/usr/bin/env python3
"""Insert a reach marker at the start of every non-const, non-test fn body of the sample files.

Scratch measurement for BOUNDARY-TEST-REACH-2 (never lands). Usage: instrument.py <worktree> <out.tsv>
Boundary files get `{ static R: AtomicU8 = ..; crate::reach::mark("id", &R); }`; the legacy file gets
`crate::reach::hit(i);` plus a generated crates/legacy/src/reach.rs (flags flushed by niji-boundary).
"""
import os, re, sys

ROOT = sys.argv[1]
OUT = sys.argv[2]
BOUNDARY = ['crates/boundary/src/thread.rs', 'crates/boundary/src/heap.rs', 'crates/boundary/src/caller_alloc.rs',
            'crates/boundary/src/stdio.rs']
FLAGGED = {'crates/legacy/src/stdio_compat.rs': 'legacy', 'crates/rt/src/thread.rs': 'rt'}
LEGACY = list(FLAGGED)


def tokens(src):
    """(kind, text, offset) for idents, strings and the punctuation that matters; comments skipped."""
    i, n, out = 0, len(src), []
    while i < n:
        c = src[i]
        if src.startswith('//', i):
            j = src.find('\n', i)
            i = n if j < 0 else j
            continue
        if src.startswith('/*', i):
            d, i = 1, i + 2
            while i < n and d:
                if src.startswith('/*', i):
                    d, i = d + 1, i + 2
                elif src.startswith('*/', i):
                    d, i = d - 1, i + 2
                else:
                    i += 1
            continue
        m = re.compile(r'b?r(#*)"').match(src, i)
        if m:
            end = src.find('"' + m.group(1), m.end())
            out.append(('str', '', i))
            i = end + 1 + len(m.group(1))
            continue
        if c == '"' or src.startswith('b"', i):
            j = i + (2 if c == 'b' else 1)
            while src[j] != '"':
                j += 2 if src[j] == '\\' else 1
            out.append(('str', '', i))
            i = j + 1
            continue
        if c == "'" or src.startswith("b'", i):
            k = i + (2 if c == 'b' else 1)
            m = re.compile(r"(\\(x[0-9a-fA-F]{2}|u\{[0-9a-fA-F]+\}|.)|[^\\'])'").match(src, k)
            if m:
                out.append(('str', '', i))
                i = m.end()
                continue
            i += 1  # a lifetime
            continue
        if c.isalpha() or c == '_':
            m = re.compile(r'[A-Za-z_][A-Za-z0-9_]*').match(src, i)
            out.append(('id', m.group(0), i))
            i = m.end()
            continue
        if c in '{}()[];<>!#':
            out.append(('p', c, i))
        i += 1
    return out


QUAL = {'pub', 'crate', 'super', 'self', 'in', 'unsafe', 'extern', 'async', 'safe', 'const', '(', ')', ''}


def fn_bodies(src):
    t = tokens(src)
    # spans of #[cfg(test)] modules
    skip = []
    for k in range(len(t) - 8):
        if t[k][1] == '#' and [x[1] for x in t[k + 1:k + 7]] == ['[', 'cfg', '(', 'test', ')', ']']:
            j = k + 7
            while j < len(t) and t[j][1] == '#':  # more attributes
                while t[j][1] != ']':
                    j += 1
                j += 1
            if j + 2 < len(t) and t[j][1] == 'pub':
                j += 1
            if t[j][1] == 'mod' and t[j + 2][1] == '{':
                d, e = 0, j + 2
                while True:
                    if t[e][1] == '{':
                        d += 1
                    elif t[e][1] == '}':
                        d -= 1
                        if d == 0:
                            break
                    e += 1
                skip.append((t[j][2], t[e][2]))
    res = []
    for k, (kind, txt, off) in enumerate(t):
        if kind != 'id' or txt != 'fn' or k + 1 >= len(t) or t[k + 1][0] != 'id':
            continue
        if any(a <= off <= b for a, b in skip):
            continue
        b, const = k - 1, False
        while b >= 0 and (t[b][1] in QUAL or t[b][0] == 'str'):
            const |= t[b][1] == 'const'
            b -= 1
        if const:
            continue
        d, j = 0, k + 2
        while j < len(t):
            x = t[j][1]
            if x in '([':
                d += 1
            elif x in ')]':
                d -= 1
            elif d == 0 and x == ';':
                j = None
                break
            elif d == 0 and x == '{':
                break
            j += 1
        if j is None or j >= len(t):
            continue
        res.append((t[k + 1][1], src.count('\n', 0, off) + 1, t[j][2]))
    return res


rows = []
for rel in BOUNDARY + LEGACY:
    p = os.path.join(ROOT, rel)
    src = open(p).read()
    short = os.path.basename(rel)[:-3]
    if rel in LEGACY:
        short = FLAGGED[rel] + '_' + short
    found = fn_bodies(src)
    ins = []
    for i, (name, line, brace) in enumerate(found):
        rid = '%s:%d:%s' % (short, line, name)
        rows.append((rel, short, line, name, rid))
        if rel in LEGACY:
            code = ' crate::reach::hit(%d);' % i
        else:
            code = (' { static REACH_ONCE: core::sync::atomic::AtomicU8 = core::sync::atomic::AtomicU8::new(0);'
                    ' crate::reach::mark("%s", &REACH_ONCE); }' % rid)
        ins.append((brace + 1, code))
    if rel in LEGACY:
        names = [r[4] for r in rows if r[0] == rel]
        with open(os.path.join(ROOT, 'crates/%s/src/reach.rs' % FLAGGED[rel]), 'w') as f:
            f.write('//! Scratch reach flags (BOUNDARY-TEST-REACH-2 measurement; never lands).\n')
            f.write('use core::sync::atomic::{AtomicBool, Ordering};\n')
            f.write('/// Count of flags.\npub const N: usize = %d;\n' % len(names))
            f.write('/// One flag per instrumented function.\n')
            f.write('pub static FLAGS: [AtomicBool; N] = [const { AtomicBool::new(false) }; N];\n')
            f.write('/// Marker ids.\npub static NAMES: [&str; N] = [\n')
            for nm in names:
                f.write('    "%s",\n' % nm)
            f.write('];\n/// Record that function `i` ran.\n#[inline(always)]\npub fn hit(i: usize) {\n')
            f.write('    if !FLAGS[i].load(Ordering::Relaxed) {\n        FLAGS[i].store(true, Ordering::Relaxed);\n    }\n}\n')
    for pos, code in sorted(ins, reverse=True):
        src = src[:pos] + code + src[pos:]
    open(p, 'w').write(src)
    print(rel, len(found))
with open(OUT, 'w') as f:
    for r in rows:
        f.write('\t'.join(map(str, r)) + '\n')
