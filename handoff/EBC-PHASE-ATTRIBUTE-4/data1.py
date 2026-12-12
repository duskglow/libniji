"""EBC-PHASE-ATTRIBUTE-4: compare .data1 of two libc.so.6 (symbols, sizes, padding) and decode their RELR tables.
usage: python3 -I - BASE.so HEAD.so < data1.py"""
import re, struct, subprocess, sys


def sections(f):
    out = {}
    for l in subprocess.run(["readelf", "-SW", f], capture_output=True, text=True).stdout.splitlines():
        m = re.match(r"\s*\[\s*\d+\]\s+(\S+)\s+\S+\s+([0-9a-f]+)\s+([0-9a-f]+)\s+([0-9a-f]+)", l)
        if m:
            out[m.group(1)] = (int(m.group(2), 16), int(m.group(3), 16), int(m.group(4), 16))
    return out


def norm(n):
    n = re.sub(r"\.llvm\.\d+$", "", n)
    return re.sub(r"17h[0-9a-f]{16}E$", "", n)


def data1(f):
    a, _, sz = sections(f)[".data1"]
    syms = []
    for l in subprocess.run(["nm", "-S", "-n", f], capture_output=True, text=True).stdout.splitlines():
        p = l.split()
        if len(p) == 4 and p[2] in "dDbB":
            v, s = int(p[0], 16), int(p[1], 16)
            if a <= v < a + sz:
                syms.append((v - a, s, norm(p[3])))
    return syms, sz


def relr(f):
    a, off, sz = sections(f)[".relr.dyn"]
    b = open(f, "rb").read()[off:off + sz]
    words = struct.unpack("<%dQ" % (sz // 8), b)
    addrs, base, naddr, nbits = [], 0, 0, 0
    for w in words:
        if w & 1 == 0:
            addrs.append(w)
            base = w + 8
            naddr += 1
        else:
            nbits += 1
            for i in range(63):
                if (w >> (i + 1)) & 1:
                    addrs.append(base + i * 8)
            base += 63 * 8
    return addrs, naddr, nbits


res = {}
for tag, f in (("base", sys.argv[1]), ("head", sys.argv[2])):
    syms, sz = data1(f)
    used = sum(s for _, s, _ in syms)
    names = {n: (o, s) for o, s, n in syms}
    addrs, naddr, nbits = relr(f)
    d1 = sections(f)[".data1"][0]
    in_d1 = sorted(x - d1 for x in addrs if d1 <= x < d1 + sz)
    res[tag] = names
    print(f"{tag}: .data1 size {sz:#x}, {len(syms)} symbols, {used} bytes in symbols, {sz - used} padding/unnamed;"
          f" RELR {len(addrs)} addresses, {naddr} address words, {nbits} bitmap words; {len(in_d1)} in .data1 at {in_d1}")
b, h = res["base"], res["head"]
print("only base:", sorted(set(b) - set(h)))
print("only head:", sorted(set(h) - set(b)))
print("size differs:", [(n, b[n][1], h[n][1]) for n in sorted(set(b) & set(h)) if b[n][1] != h[n][1]])
print("order (offset base -> head) of the pointer-bearing or large members:")
for n in sorted(set(b) & set(h), key=lambda n: b[n][0]):
    print(f"  {b[n][0]:#7x} {h[n][0]:#7x} {b[n][1]:6d} {n[-90:]}")
