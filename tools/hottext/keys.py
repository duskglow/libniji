#!/usr/bin/env python3
"""Hot-text keys (PAGEFAULTS-2): function names -> build-stable keys, one per line, unique.

usage: keys.py <names file>... > keys              sorted
       keys.py --ordered <names file>... > keys    first occurrence order (files in argument order)
       keys.py --aliases <objdump -t output>       `<symbol key>\t<section key>` (see aliases())
       keys.py --sections <archive or object>      function names of the function sections (see sections())
       keys.py --unlisted <objdump -t> <lib keys> <hit keys>   traced library functions whose section is unlisted
The same normalisation is in xtask/src/hottext.rs (`key`); keep the two in step:
  0. drop the split archive's alias prefix `__niji_split.` (D-X.242: the alias of a local another member reaches);
  1. drop the library's own prefix `__niji_libc_` (D-X.14 renames; the section keeps the C name);
  2. drop ThinLTO promotion suffixes `.llvm.<digits>`;
  3. v0 mangling: drop crate disambiguators (`Cs<base62>_` -> `C`), which change with every build
     and with the checkout's path, and expand every back-reference (`B<base62>_`, a byte offset
     that moves when a disambiguator changes length: HOTTEXT-FAULT-ENV); a name that does not
     parse keeps the plain strip;
  4. legacy mangling: drop the hash (`17h<16 hex>E` -> `E`).
--ordered (HOT-ORDER) keeps the tracer's first-touch order: the hot-text list is a layout order.
"""
import re
import subprocess
import sys

OWN = "__niji_libc_"
# libc.a's split members name a local symbol another member reaches `__niji_split.<name>` (xtask/src/arsplit.rs).
SPLIT = "__niji_split."


class _Bad(Exception):
    pass


class _V0:
    """The v0 walker (xtask/src/hottext.rs `V0`): each method parses one production at byte i
    (offset after `_R`, the base of back-references), appends its canonical form, returns the end."""

    def __init__(self, b):
        self.b, self.out, self.depth = b, [], 0

    def at(self, i):
        if i >= len(self.b):
            raise _Bad
        return self.b[i]

    def decimal(self, i):
        j = i
        while j < len(self.b) and self.b[j].isdigit():
            j += 1
        if j == i:
            raise _Bad
        return int(self.b[i:j]), j

    def base62(self, i):
        if self.at(i) == "_":
            return 0, i + 1
        v = 0
        while True:
            c = self.at(i)
            i += 1
            if c == "_":
                return v + 1, i
            if "0" <= c <= "9":
                d = ord(c) - 48
            elif "a" <= c <= "z":
                d = ord(c) - 87
            elif "A" <= c <= "Z":
                d = ord(c) - 29
            else:
                raise _Bad
            v = v * 62 + d

    def copy(self, i, j):
        if j > len(self.b):
            raise _Bad
        self.out.append(self.b[i:j])
        return j

    def backref(self, i, f):
        target, end = self.base62(i + 1)
        if target >= i or self.depth > 64:
            raise _Bad
        self.depth += 1
        f(target)
        self.depth -= 1
        return end

    def ident(self, i):
        j = i + 1 if self.at(i) == "u" else i
        n, k = self.decimal(j)
        if k < len(self.b) and self.b[k] == "_":
            k += 1
        return self.copy(i, k + n)

    def disambiguated(self, i, keep):
        if self.at(i) == "s":
            end = self.base62(i + 1)[1]
            if keep:
                self.copy(i, end)
            i = end
        return self.ident(i)

    def impl_path(self, i):
        if self.at(i) == "s":
            i = self.copy(i, self.base62(i + 1)[1])
        return self.path(i)

    def path(self, i):
        c, o = self.at(i), self.out
        if c == "C":
            o.append("C")
            return self.disambiguated(i + 1, False)
        if c == "M":
            o.append("M")
            return self.ty(self.impl_path(i + 1))
        if c == "X":
            o.append("X")
            return self.path(self.ty(self.impl_path(i + 1)))
        if c == "Y":
            o.append("Y")
            return self.path(self.ty(i + 1))
        if c == "N":
            ns = self.at(i + 1)
            if not (ns.isascii() and ns.isalpha()):
                raise _Bad
            o.append("N" + ns)
            return self.disambiguated(self.path(i + 2), True)
        if c == "I":
            o.append("I")
            j = self.path(i + 1)
            while self.at(j) != "E":
                j = self.generic_arg(j)
            o.append("E")
            return j + 1
        if c == "B":
            return self.backref(i, self.path)
        raise _Bad

    def generic_arg(self, i):
        c = self.at(i)
        if c == "L":
            return self.copy(i, self.base62(i + 1)[1])
        if c == "K":
            self.out.append("K")
            return self.konst(i + 1)
        return self.ty(i)

    def konst(self, i):
        c = self.at(i)
        if c == "p":
            return self.copy(i, i + 1)
        if c == "B":
            return self.backref(i, self.konst)
        if "a" <= c <= "z":
            j = i + 1
            if self.at(j) == "n":
                j += 1
            while self.at(j) in "0123456789abcdefABCDEF":
                j += 1
            if self.at(j) != "_":
                raise _Bad
            return self.copy(i, j + 1)
        raise _Bad

    def opt(self, i, tag):
        return self.copy(i, self.base62(i + 1)[1]) if self.at(i) == tag else i

    def ty(self, i):
        c, o = self.at(i), self.out
        if c in "abcdefhijlmnopstuvxyz":
            return self.copy(i, i + 1)
        if c == "A":
            o.append("A")
            return self.konst(self.ty(i + 1))
        if c in "SPO":
            o.append(c)
            return self.ty(i + 1)
        if c in "RQ":
            o.append(c)
            return self.ty(self.opt(i + 1, "L"))
        if c == "T":
            o.append("T")
            j = i + 1
            while self.at(j) != "E":
                j = self.ty(j)
            o.append("E")
            return j + 1
        if c == "F":
            o.append("F")
            j = self.opt(i + 1, "G")
            if self.at(j) == "U":
                j = self.copy(j, j + 1)
            if self.at(j) == "K":
                o.append("K")
                j = self.copy(j + 1, j + 2) if self.at(j + 1) == "C" else self.ident(j + 1)
            while self.at(j) != "E":
                j = self.ty(j)
            o.append("E")
            return self.ty(j + 1)
        if c == "D":
            o.append("D")
            j = self.opt(i + 1, "G")
            while self.at(j) != "E":
                j = self.path(j)
                while self.at(j) == "p":
                    o.append("p")
                    j = self.ty(self.ident(j + 1))
            o.append("E")
            return self.opt(j + 1, "L")
        if c == "B":
            return self.backref(i, self.ty)
        return self.path(i)


def canon_v0(s):
    """A v0 symbol without crate-root disambiguators, back-references expanded; None if it does not parse."""
    if not s.startswith("_R"):
        return None
    d = _V0(s[2:])
    try:
        i = 0
        if d.b[:1].isdigit():
            i = d.decimal(0)[1]
            d.out.append(d.b[:i])
        i = d.path(i)
        if i < len(d.b) and d.b[i] != ".":
            i = d.path(i)
    except (_Bad, RecursionError):
        return None
    return "_R" + "".join(d.out) + d.b[i:]


def key(name):
    if name.startswith(SPLIT):
        name = name[len(SPLIT):]
    if name.startswith(OWN):
        name = name[len(OWN):]
    name = re.sub(r"\.llvm\.[0-9]+", "", name)
    if name.startswith("_R"):
        name = canon_v0(name) or re.sub(r"Cs[0-9A-Za-z]+_", "C", name)
    if name.startswith("_ZN"):
        name = re.sub(r"17h[0-9a-f]{16}E", "E", name)
    return name


def stable(name):
    """Whether `name` (a raw symbol name) has a build-stable key. A compiler-numbered constant (`anon.<hash>.<n>`,
    `.L<...>`) has none, nor has a split proxy named by section index (`__niji_split.<section>.<offset>`, D-X.242),
    nor the split alias of a constant (`__niji_split.anon.<hash>.<n>`): judged after the alias prefix drops."""
    if name.startswith(SPLIT):
        name = name[len(SPLIT):]
        if name[:1].isdigit():
            return False
    return not name.startswith(("anon.", ".L"))


SORTED = re.compile(r"^sorted\.h[0-9]+\.(.+)$")
COLD_PREFIX, COLD_SUFFIX = "niji_cold.", ".niji_cold"


def function_of(section):
    """A function section's function name, or None for another section: xtask/src/hottext.rs
    `function_of`; keep the two in step. `.text.sorted.h<n>.<f>`, `.text.hot.<f>`,
    `.text.unlikely.<f>` (a #[cold] function), `.text.startup.<f>` / `.text.exit.<f>` and the
    build's own cold rename `.text.niji_cold.<f>.niji_cold` (D-X.63) all give <f>.
    LAYOUT-TEXT-PIN-9 (#4541): the cold rename is stripped too, or a function the build renamed
    cold could never re-enter the list by trace."""
    if not section.startswith(".text."):
        return None
    f = section[len(".text."):]
    if not f:
        return None
    if f.startswith(COLD_PREFIX):
        name = f[len(COLD_PREFIX):]
        return name[:-len(COLD_SUFFIX)] if name.endswith(COLD_SUFFIX) else name
    for p in ("unlikely.", "startup.", "exit."):
        if f.startswith(p):
            return f[len(p):]
    m = SORTED.match(f)
    if m:
        return m.group(1)
    return f[len("hot."):] if f.startswith("hot.") else f


def sections(path):
    """--sections <archive or object>: the function name of every function section, one per line
    (regen.sh: the names of libc.a that may be listed), read with `objdump -h`.
    GATE-HONEST-METRICS-3: not `readelf -SW`, which cuts a section name at 256 bytes: a function whose
    mangled name is longer (a generic iterator adapter over a closure, 538 bytes) was traced but matched
    no section here, so it was never listed and ran outside the hot group. A file objdump cannot read
    fails rather than listing nothing."""
    out = subprocess.run(["objdump", "-h", path], capture_output=True, text=True, check=False)
    if out.returncode != 0:
        sys.exit(f"keys.py --sections: objdump -h {path} failed ({out.returncode}): {out.stderr.strip()}")
    for line in out.stdout.splitlines():
        m = re.match(r"^\s*[0-9]+\s+(\S+)\s+[0-9a-f]{8}\s", line)
        if m:
            name = function_of(m.group(1))
            if name:
                print(name)


def aliases(path):
    """--aliases <objdump -t of libc.a>: `<symbol key>\t<section key>` for every symbol that lies in a
    function section of another key (an assembly entry label, an alias such as bcmp, an internal entry),
    sorted. A symbol key found in two sections of different keys is left out (ambiguous).
    LAYOUT-TEXT-PIN-6 (#4467): the traced start-up names include such labels, and order.py
    --alias resolves them to the section the list orders."""
    seen = {}
    with open(path) as f:
        for line in f:
            if "\t" not in line:
                continue
            left, right = line.rstrip("\n").split("\t", 1)
            lf, rf = left.split(), right.split()
            if len(lf) < 2 or len(rf) < 2:
                continue
            name = function_of(lf[-1])
            if name is None:
                continue
            sym, sec = key(rf[-1]), key(name)
            if sym != sec and sym != "main":
                seen.setdefault(sym, set()).add(sec)
    for k in sorted(seen):
        if len(seen[k]) == 1:
            print(f"{k}\t{next(iter(seen[k]))}")


def unlisted(syms_path, lib_path, hit_path):
    """--unlisted <objdump -t of libc.a> <lib.keys> <hit.keys>: the traced keys (hit.keys, first field) that
    name a symbol in a function section of the archive whose section key is not in lib.keys (the names
    --sections listed), one per line. GATE-HONEST-METRICS-3: a traced library function whose section the
    listing missed (a name cut by the listing tool) was dropped from the list without a word; regen.sh now
    fails on any key printed here. objdump -t prints the names whole, so it checks the listing."""
    with open(lib_path) as f:
        lib = {line.rstrip("\n") for line in f}
    sec_of = {}
    with open(syms_path) as f:
        for line in f:
            if "\t" not in line:
                continue
            left, right = line.rstrip("\n").split("\t", 1)
            lf, rf = left.split(), right.split()
            if len(lf) < 2 or len(rf) < 2:
                continue
            name = function_of(lf[-1])
            if name is not None:
                sec_of.setdefault(key(rf[-1]), set()).add(key(name))
    with open(hit_path) as f:
        for line in f:
            k = line.rstrip("\n").split("\t", 1)[0]
            if any(s not in lib for s in sec_of.get(k, ())):
                print(k)


def signatures(args):
    """--signatures <list> [--alias <file>] <mode>=<names file>...: `<key>\t<modes>` for every key of
    <list> (hot-text.list), in its order: the comma-separated, sorted modes whose names file holds the
    key (`-` for none). A traced name that is a label inside another key's section (`--alias`, keys.py
    --aliases lines) counts for that section too. LAYOUT-WINDOW-BINS (D-X.103): the signature of a grouped
    section is the set of counted probe modes that run it; the window-bin planner groups by it."""
    alias = {}
    if len(args) >= 2 and args[1] == "--alias":
        with open(args[2]) as f:
            for line in f:
                parts = line.rstrip("\n").split("\t")
                if len(parts) != 2:
                    sys.exit(f"keys.py: {args[2]}: bad line {line!r} (want <symbol key>\\t<section key>)")
                alias[parts[0]] = parts[1]
        args = args[:1] + args[3:]
    if len(args) < 2:
        sys.exit("usage: keys.py --signatures <list> [--alias <file>] <mode>=<names file>...")
    modes = {}
    for spec in args[1:]:
        mode, sep, path = spec.partition("=")
        if not sep or not mode or "," in mode:
            sys.exit(f"keys.py: --signatures: bad mode {spec!r} (want <mode>=<names file>, no comma in the mode)")
        with open(path) as f:
            for line in f:
                line = line.strip()
                if line and line != "main":
                    k = key(line)
                    for t in {k, alias.get(k, k)}:
                        modes.setdefault(t, set()).add(mode)
    with open(args[0]) as f:
        for line in f:
            if not line.strip() or line.startswith("#"):
                continue
            k = line.rstrip("\n").split("\t", 1)[0]
            print(f"{k}\t{','.join(sorted(modes.get(k, ()))) or '-'}")


def main():
    args = sys.argv[1:]
    if args[:1] == ["--aliases"] and len(args) == 2:
        aliases(args[1])
        return
    if args[:1] == ["--signatures"]:
        signatures(args[1:])
        return
    if args[:1] == ["--sections"] and len(args) == 2:
        sections(args[1])
        return
    if args[:1] == ["--unlisted"] and len(args) == 4:
        unlisted(args[1], args[2], args[3])
        return
    # --tagged <tier>=<names file>...: `<key>\t<tier>` in first-touch order, each key with the tier
    # of the first file that names it (HOTTEXT-STARTUP-COMPLETE).
    tagged = bool(args) and args[0] == "--tagged"
    ordered = tagged or (bool(args) and args[0] == "--ordered")
    if ordered:
        args = args[1:]
    keys = {}
    for arg in args:
        tier, path = arg.split("=", 1) if tagged else (None, arg)
        with open(path) as f:
            for line in f:
                line = line.strip()
                if line and line != "main":
                    keys.setdefault(key(line), tier)
    for k in (keys if ordered else sorted(keys)):
        print(f"{k}\t{keys[k]}" if tagged else k)


if __name__ == "__main__":
    main()
