"""Alias pairs in every definition order, warnings included, and the spelling oracle (ALIAS-MATRIX; D-X.256).

No spec clause: the reference's verdicts, black-box probe. The pairs are the macro-aliases.tsv rows (H, X defined as
Y) with a name in kernel-spelled.tsv or macro-spellings.tsv. Cells, one unit per header, cell and group of pairs
sharing no name (aliases.rounds), each compiled once with `-Wall -Wextra -Wsystem-headers`:

* prelude (the program's text before <H>): none, X as Y, Y as X, both, Y as its macros.tsv value, Y as the kernel's
  text, X as the kernel's text;
* kernel header (the pair's kernel-spelled.tsv headers): absent, before <H>, after <H>;
* postlude, without prelude or kernel header: Y as the kernel's text, and each name as its macro-spellings.tsv text
  (the spelling oracle: `#define N <text>` after <H> draws no warning exactly when <H>'s text is token-identical).

Read per side: the pair's names that miss their macros.tsv value (`_Static_assert`), whether another error occurred,
and the pair's names in `"N" redefined` warnings. Only names, line numbers and the word `error` are read from the
diagnostics, never header text.

Expected, without a kernel header, from the spec tables (both sides): every name keeps its value, no other error, and
a name with a macro-spellings.tsv text T is warned about exactly where the program defines it as another text than T
(whitespace collapsed; gcc compares tokens and their spacing), except the UNMATCHED rows below, whose text the
reference's is not. A difference on libniji's side is a header defect (ALIAS-MATRIX); on the reference's side the table
no longer describes the reference (ALIAS-SPELL: re-derive the row with the oracle mode below). Every cell is also
compared with the reference live (the kernel-header cells only that way: what they warn about depends on the host's
kernel headers). Without a compiling reference only the table expectations on libniji's side are checked.

KERNEL-PAIR: <sys/mman.h> with <linux/mman.h>, either order, every name redefined, and <fcntl.h> with
<asm-generic/fcntl.h> for F_GETLK, F_SETLK and F_SETLKW (one group under F_GETLK in the reference: the kernel's three
first, none redefined): the reference's `"N" redefined` names, name for name, compared live.

    python3 spec/tools/header_checks/alias_matrix.py [--include DIR] [--headers H,...] [--table OUT]
    python3 spec/tools/header_checks/alias_matrix.py oracle H:N[:TARGET] ...   texts of N the reference's equals

The oracle mode (report mode) tries the literal forms of N's macros.tsv value, or with TARGET the alias forms of that
name, and prints those that draw no redefinition warning after the reference's <H>. NIJI_ALIAS_PROBE=0 skips the module.
"""
import argparse
import concurrent.futures
import os
import re
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
sys.path.insert(0, os.path.dirname(HERE))
import aliases  # noqa: E402
import form  # noqa: E402
import kernel_spelled  # noqa: E402

problems_title = "alias-matrix"

ROOT = form.ROOT
# Rows no redefinition probe matched (no literal or alias form is the reference's text): their text is, like the
# reference's, neither the kernel's nor the value, so the same programs see a warning.
UNMATCHED = {"O_CLOEXEC", "RLIM_INFINITY", "S_IRUSR", "S_IWUSR", "S_IXUSR", "_NSIG"}
FLAGS = ["-D_GNU_SOURCE", "-fsyntax-only", "-fdiagnostics-plain-output", "-fno-diagnostics-show-caret",
         "-Wall", "-Wextra", "-Wsystem-headers"]
REDEF = re.compile(r'^\S+:\d+:(?:\d+:)? warning: "(\w+)" redefined', re.M)
ERROR = re.compile(r"^\S+:\d+:(?:\d+:)? (?:fatal )?error:", re.M)
KERNEL_PAIRS = [("sys/mman.h", "linux/mman.h", None), ("linux/mman.h", "sys/mman.h", None)] + [
    (a, b, {"F_GETLK", "F_SETLK", "F_SETLKW"}) for a, b in (("fcntl.h", "asm-generic/fcntl.h"), ("asm-generic/fcntl.h", "fcntl.h"))]


def rows(path):
    with open(os.path.join(ROOT, path)) as f:
        return [line.rstrip("\n").split("\t") for line in f if not line.startswith("#")][1:]


def spellings():
    return {r[0]: r[1] for r in rows("spec/abi/macro-spellings.tsv")}


def kernel_text(kh, name):
    """`name`'s replacement text in the host's kernel UAPI header `kh` (a spec source), comments dropped."""
    for base in ("/usr/include", "/usr/include/x86_64-linux-gnu"):
        p = os.path.join(base, kh)
        if not os.path.exists(p):
            continue
        with open(p, errors="replace") as f:
            for line in f:
                m = kernel_spelled.DEF.match(re.sub(r"/\*(?:(?!\*/).)*$", "", line))
                if m and m.group(1) == name and not m.group(2):
                    return kernel_spelled.norm(m.group(3))
    return None


def norm(text):
    return " ".join(text.split())


def pairs_of(inc, only=None, every=False):
    """{header: [(X, Y)]} of the matrix (with `every` all pairs, else those with a name in macro-spellings.tsv or
    kernel-spelled.tsv), and the kernel header of each kernel-spelled name."""
    spell, kh = spellings(), dict((r[0], r[1]) for r in rows("spec/abi/kernel-spelled.tsv"))
    skip = form.must_fail_headers()
    out = {}
    for h, ps in aliases.table_pairs().items():
        if h in skip or (only and h not in only) or not os.path.exists(os.path.join(inc, h)):
            continue
        sel = [p for p in ps if every or set(p) & (set(spell) | set(kh))]
        if sel:
            out[h] = sel
    return out, kh


def cells(x, y, vals, kt, spell):
    """[(cell, prelude defs, postlude defs)] of one pair; defs are (name, text) in order."""
    pre = [("none", []), ("alias", [(x, y)]), ("target", [(y, x)]), ("both", [(x, y), (y, x)])]
    if y in vals:
        pre.append(("yval", [(y, str(vals[y]))]))
    for tag, n in (("ykern", y), ("xkern", x)):
        if kt.get(n):
            pre.append((tag, [(n, kt[n])]))
    out = [(p, d, []) for p, d in pre]
    if kt.get(y):
        out.append(("ypost", [], [(y, kt[y])]))
    if any(n in spell for n in (x, y)):
        out.append(("spell", [], [(n, spell[n]) for n in (x, y) if n in spell]))
    return out


def compile_unit(side, src, lines, names):
    """(misses per name, other error, names warned about) of one unit; `names` are asserted after `lines`."""
    with open(src, "w") as f:
        f.write("\n".join(lines + [f"_Static_assert (({n}) == ({v}), \"\");" for n, v in names]) + "\n")
    p = subprocess.run(side.compiler("c") + side.flags() + FLAGS + [src], capture_output=True, text=True,
                       stdin=subprocess.DEVNULL)
    bad = {ln - len(lines) - 1 for ln in form.error_lines(p.stderr, src)}
    miss = {n for i, (n, _) in enumerate(names) if i in bad}
    # Another error: one before the asserts, a fatal one, or one in a header that no assert line accounts for.
    other = any(ln <= len(lines) for ln in form.error_lines(p.stderr, src)) or "fatal error:" in p.stderr or (
        not bad and bool(ERROR.search(p.stderr)))
    return miss, other, set(REDEF.findall(p.stderr))


def probe_header(side, h, pairs, vals, kh, kt, spell, work):
    """({(X, Y, cell, kernel): (misses, other error, warned names of the pair)}, {same key: the names the unit's
    prelude defines}) of one header on one side."""
    d = tempfile.mkdtemp(prefix="matrix.", dir=work)
    src = os.path.join(d, "u.c")
    out, defined = {}, {}
    for rnd in aliases.rounds(pairs):
        per = {p: {c: (pre, post) for c, pre, post in cells(*p, vals, kt, spell)} for p in rnd}
        for cell in dict.fromkeys(c for p in rnd for c in per[p]):
            use = [p for p in rnd if cell in per[p]]
            khs = sorted({kh[n] for p in use for n in p if n in kh})
            places = [("nokern", [], [])]
            if per[use[0]][cell][1] == []:
                places += [("kbefore", [f"#include <{k}>" for k in khs], []),
                           ("kafter", [], [f"#include <{k}>" for k in khs])] if khs else []
            for place, kb, ka in places:
                pre = [f"#define {n} {t}" for p in use for n, t in per[p][cell][0]]
                post = [f"#define {n} {t}" for p in use for n, t in per[p][cell][1]]
                names = [(n, vals[n]) for p in use for n in p if n in vals]
                miss, other, warned = compile_unit(side, src, pre + kb + [f"#include <{h}>"] + ka + post, names)
                for p in use:
                    out[(*p, cell, place)] = (tuple(sorted(miss & set(p))), other, tuple(sorted(warned & set(p))))
                    defined[(*p, cell, place)] = {ln.split()[1] for ln in pre}
    return out, defined


def groups():
    """headers/macro-groups.tsv: member -> key (a program's earlier key keeps the whole group out)."""
    with open(os.path.join(ROOT, "headers", "macro-groups.tsv")) as f:
        return {m: r[0] for r in (line.split("\t") for line in f if not line.startswith("#")) for m in r[1].split(",")}


def warned_expected(key, cells_of, spell, group, defined, reference):
    """The pair's names the table says are warned about in a cell without a kernel header; `defined`: the names the
    unit's prelude defines (other pairs' too)."""
    x, y, cell, _ = key
    pre, post = cells_of[cell]
    out_of_header = {m for m, k in group.items() if k in defined}
    out = set()
    for n, t in pre + post:
        if n in spell and n not in out_of_header and (
                norm(t) != norm(spell[n]) or (cell == "spell" and reference and n in UNMATCHED)):
            out.add(n)
    return tuple(sorted(out))


def cell_name(x, y, cell, place):
    what = {"none": "nothing before it", "alias": f"{x} as {y} before it", "target": f"{y} as {x} before it",
            "both": f"{x} as {y} and {y} as {x} before it", "yval": f"{y} as its value before it",
            "ykern": f"{y} as the kernel's text before it", "xkern": f"{x} as the kernel's text before it",
            "ypost": f"{y} as the kernel's text after it", "spell": "each name as its macro-spellings.tsv text after it"}[cell]
    return what + {"nokern": "", "kbefore": ", kernel header first", "kafter": ", kernel header after"}[place]


def fmt(v):
    return f"misses {' '.join(v[0]) or '-'}, {'an error' if v[1] else 'no other error'}, warns {' '.join(v[2]) or '-'}"


def kernel_pairs(sides, work):
    """KERNEL-PAIR lines: the `"N" redefined` names of each pair of headers in one unit, reference vs libniji."""
    src = os.path.join(work, "kernel-pair.c")
    out = []
    for first, second, only in KERNEL_PAIRS:
        with open(src, "w") as f:
            f.write(f"#include <{first}>\n#include <{second}>\n")
        got = []
        for side in sides:
            p = subprocess.run(side.compiler("c") + side.flags() + FLAGS + [src], capture_output=True, text=True,
                               stdin=subprocess.DEVNULL)
            got.append({n for n in REDEF.findall(p.stderr) if only is None or n in only})
        if got[0] != got[1]:
            out.append(f"KERNEL-PAIR <{first}> then <{second}>: redefined in libniji only "
                       f"{' '.join(sorted(got[1] - got[0])) or '-'}, in the reference only {' '.join(sorted(got[0] - got[1])) or '-'}")
    return out


def run(inc, work, jobs, only=None, table=None, every=False):
    """(FAIL lines, NOTE lines) of the matrix and the kernel pairs."""
    matrix, kh = pairs_of(inc, only, every)
    spell, by_header = spellings(), aliases.tables()
    kt = {n: kernel_text(kh[n], n) for ps in matrix.values() for p in ps for n in p if n in kh}
    ref_side, niji_side = aliases.sides(inc, work)
    reference = form.reference_compiles(work)
    todo = [niji_side] + ([ref_side] if reference else [])
    with concurrent.futures.ThreadPoolExecutor(jobs) as ex:
        futs = {(s.name, h): ex.submit(probe_header, s, h, ps, by_header.get(h, {}), kh, kt, spell, work)
                for s in todo for h, ps in matrix.items()}
        got = {k: f.result() for k, f in futs.items()}
    # Kernel-spelled names without a spellings row stay under `#ifndef` (kernel_spelled.py): where a program or kernel
    # header defined one first, libniji keeps that definition without the reference's redefinition warning.
    guarded, group = set(kh) - set(spell), groups()
    fails, notes, report, ncells, nguard = [], [], [], 0, {}
    tab = []
    for h, ps in sorted(matrix.items()):
        (niji, defined), ref = got[("libniji", h)], got.get(("reference", h), (None,))[0]
        defs = {p: {c: (pre, post) for c, pre, post in cells(*p, by_header.get(h, {}), kt, spell)} for p in ps}
        for key in sorted(niji):
            x, y, cell, place = key
            ncells += 1
            where = f"{h}: {cell_name(*key)}"
            for side, v, is_ref in (("libniji", niji[key], False), ("reference", ref and ref.get(key), True)):
                if v is None or place != "nokern":
                    continue
                want = warned_expected(key, defs[(x, y)], spell, group, defined[key], is_ref)
                saw = tuple(n for n in v[2] if n in spell)
                if saw != want:
                    tag = "ALIAS-SPELL" if is_ref else "ALIAS-MATRIX"
                    fails.append(f"{tag} {where}: {side} warns {' '.join(saw) or '-'} of the names with a "
                                 f"macro-spellings.tsv text; the tables say {' '.join(want) or '-'}")
            r, n = (ref.get(key, ((), False, ())) if ref is not None else None), niji[key]
            # The spell cell is the tables' (UNMATCHED rows differ from the reference's on purpose).
            if r is not None and r != n and cell != "spell":
                fewer = set(r[2]) - set(n[2])
                # No worse: libniji keeps every value and avoids every error the reference does, and warns less
                # only about guarded names.
                if set(n[0]) <= set(r[0]) and n[1] <= r[1] and set(n[2]) <= set(r[2]) and fewer <= guarded:
                    for name in fewer:
                        nguard.setdefault(name, set()).add(h)
                else:
                    line = f"ALIAS-MATRIX {where}: libniji {fmt(n)}; the reference {fmt(r)}"
                    # Gated: the pairs whose text the spellings table fixes, on their own values and warnings (the
                    # error flag is the whole unit's, which other pairs of the round share: reported).
                    gated = set((x, y)) & set(spell) and (r[0] != n[0] or r[2] != n[2])
                    (fails if gated else report).append(line)
            if table:
                tab.append("\t".join([h, x, y, cell, place, fmt(ref[key]) if ref else "?", fmt(niji[key])]))
    if table:
        with open(table, "w") as f:
            f.write("header\talias\ttarget\tcell\tkernel\treference\tlibniji\n" + "".join(r + "\n" for r in tab))
    if reference:
        fails += kernel_pairs((ref_side, niji_side), work)
    else:
        notes.append("alias-matrix: no compiling reference, the cells checked against the tables only, no kernel pairs")
    notes += report
    if nguard:
        notes.append(f"alias-matrix: {len(nguard)} kernel-spelled names under #ifndef warn in fewer cells than the "
                     f"reference's, values kept: {' '.join(sorted(nguard))}")
    notes.append(f"alias-matrix: {len(matrix)} headers, {sum(len(p) for p in matrix.values())} pairs, {ncells} cells, "
                 f"{len(fails)} failing, {len(report)} noted (no macro-spellings.tsv name, or only the unit's error flag differs)")
    return fails, notes


def problems(ctx):
    if os.environ.get("NIJI_ALIAS_PROBE") == "0":
        print("NOTE alias-matrix: skipped (NIJI_ALIAS_PROBE=0)")
        return []
    work = tempfile.mkdtemp(prefix="alias-matrix.", dir=getattr(ctx, "work", None))
    jobs = int(os.environ.get("NIJI_FORM_JOBS", min(16, os.cpu_count() or 1)))
    fails, notes = run(getattr(ctx, "inc", os.path.join(ROOT, "libc-include")), work, jobs,
                       every=os.environ.get("NIJI_ALIAS_ALL") == "1")
    for line in notes:
        print("NOTE " + line)
    return fails


def literal_forms(v):
    if v < 0:
        return [str(v), f"({v})", f"(-{-v})"]
    h, o = f"{v:x}", f"{v:o}"
    bases = [str(v)] + [p + s.rjust(w, "0") for w in range(len(h), 17) for p, s in (("0x", h), ("0x", h.upper()), ("0X", h.upper()))]
    bases += ["0" + o.rjust(w, "0") for w in range(len(o), 12)]
    return [f for b in dict.fromkeys(bases) for s in ("", "U", "u", "L", "l", "UL", "ul", "LL", "ULL", "ull")
            for f in (b + s, f"({b + s})")]


def alias_forms(t):
    zs = ["0"] + ["0x" + "0" * w for w in range(1, 9)]
    return [t, f"({t})", f"((int) {t})"] + [f for z in zs for f in (f"({t} + {z})", f"({t}+{z})", f"{t} + {z}",
                                                                   f"({t} | {z})", f"({t} - {z})")]


def oracle(args, work):
    """Report mode: per H:N[:TARGET], the candidate texts after which the reference's <H> draws no warning on N."""
    vals, src = aliases.tables(), os.path.join(work, "oracle.c")
    for arg in args:
        h, n, *t = arg.split(":")
        cands = alias_forms(t[0]) if t else literal_forms(vals.get(h, {}).get(n, 0))
        hit = []
        for c in cands:
            with open(src, "w") as f:
                f.write(f"#include <{h}>\n#define {n} {c}\n")
            p = subprocess.run(["gcc"] + FLAGS + [src], capture_output=True, text=True, stdin=subprocess.DEVNULL)
            if n not in REDEF.findall(p.stderr):
                hit.append(c)
        print(f"{h}\t{n}\t{'|'.join(hit) or 'NONE'}\t{len(cands)} candidates")


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("mode", nargs="?", choices=["check", "oracle"], default="check")
    ap.add_argument("names", nargs="*")
    ap.add_argument("--include", default=os.path.join(ROOT, "libc-include"))
    ap.add_argument("--headers", default="")
    ap.add_argument("--table", default="")
    ap.add_argument("--all", action="store_true", help="every macro-aliases.tsv pair (report mode beyond the default)")
    ap.add_argument("--jobs", type=int, default=min(16, os.cpu_count() or 1))
    a = ap.parse_args()
    work = tempfile.mkdtemp(prefix="alias-matrix.")
    if a.mode == "oracle":
        oracle(a.names, work)
        return 0
    fails, notes = run(os.path.abspath(a.include), work, a.jobs, set(a.headers.split(",")) if a.headers else None,
                       a.table or None, a.all)
    for line in fails:
        print("FAIL " + line)
    for line in notes:
        print("NOTE " + line)
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
