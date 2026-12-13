#!/usr/bin/env python3
"""The order in which a header's macros are defined, as `cc -E -dD` shows it (HEADERS-STAGE2-GAPS-S).

A build may turn that order into data: libapparmor's Makefile.am runs `echo '#include <netinet/in.h>' | cc -E -dD -`
and builds its protocol-name table from the `IPPROTO_*` defines in the order they come; protocol 0 has two names
(IPPROTO_IP, IPPROTO_HOPOPTS) and its first-match lookup keeps the first. So the relative order of the names a
header defines is part of what a program can observe of it.

Black box only: the tool reads the macro NAMES of `-dD` output and their order, never a definition's text (the
regular expression below stops at the name), and the line markers to tell the C library's own files from the kernel
UAPI headers both libraries take as they are.

Modes:
* `probe OUT.tsv` (on the reference system): every public header alone, in every spec/abi/ftm-configs.tsv
  configuration, C and C++; writes `header name order` rows, one per macro name visibility.tsv shows in the header,
  `order` its rank in the header's merged definition sequence (spec/abi/macro-order.tsv; headers-gen sorts a header's
  macros by it).
* `sweep [--inc DIR] [--table TSV] [--header H]...`: the same runs (`--header`: those headers only) against
  libniji's tree (DIR, default libc-include) and the comparison with the reference's order (the table; `--live` runs the reference's headers instead): per header and
  configuration, the names both define that are out of the reference's relative order (the names outside a longest
  common subsequence). Prints `order differs` lines and `macro-order: N differences, M sequences`; exit 1 when N > 0.
  `--inc /usr/include` (with the table) checks the table against the build host's own headers.
"""
import csv
import heapq
import os
import re
import subprocess
import sys
import tempfile

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from header_check import deprecation_flags, kernel_flags  # noqa: E402
import header_probe as hp  # noqa: E402

# Only the name: a definition's replacement text is never read.
NAME = re.compile(r"#define ([A-Za-z_]\w*)(\()?")
MARKER = re.compile(r'# \d+ "([^"]*)"')
# The lines `sequence` reads, found in one pass over the output: a line marker (group 1, the file) or a definition
# (group 2, the name; group 3, the parameter list's parenthesis).
DIRECTIVE = re.compile(f"^(?:{MARKER.pattern}|{NAME.pattern})", re.M)
KERNEL_DIRS = ("linux", "asm", "asm-generic", "sound", "mtd", "rdma", "scsi/fc", "video", "drm", "misc", "xen")
MULTIARCH = "/usr/include/x86_64-linux-gnu"
TABLE = "spec/abi/macro-order.tsv"


def tsv(rel):
    with open(os.path.join(ROOT, rel), newline="") as f:
        return list(csv.DictReader((x for x in f if not x.startswith("#") and x.strip()), delimiter="\t"))


OWN = {}


def own_file(path, inc):
    """A file of the C library's headers (inc, or the reference's /usr/include and its multiarch directory), not one of
    the kernel UAPI's. Kept for the run (OWN): the trees do not change while it reads them."""
    key = (path, inc)
    if key not in OWN:
        OWN[key] = own_file_now(path, inc)
    return OWN[key]


def own_file_now(path, inc):
    """[`own_file`], looked up."""
    p = os.path.realpath(path)
    for base in ([os.path.realpath(inc)] if inc else [MULTIARCH, "/usr/include"]):
        if p.startswith(base + os.sep):
            rel = os.path.relpath(p, base)
            return not any(rel == d or rel.startswith(d + os.sep) for d in KERNEL_DIRS)
    return False


IDENT = re.compile(r"[A-Za-z_]\w*")


def sequence(text, inc, deps=None, units=None):
    """The object-like macro names `-dD` output defines in the C library's own files, each at its first definition,
    in order. With `deps` (a dict; libniji's tree only, never the reference's), each name's first definition is also
    kept for the names it mentions: deps[name] = the rest of its line ([`mentions`] reads it). With `units` (a dict),
    units[name] = the header the name belongs to: the file defining it, or for a `bits/` file the last other header
    the output was in."""
    seq, seen, own, unit = [], set(), False, ""
    for m in DIRECTIVE.finditer(text):
        f, name = m.group(1), m.group(2)
        if f is not None:
            own = not f.startswith("<") and own_file(f, inc)
            if own and "/bits/" not in f:
                unit = f
            continue
        if own and not m.group(3) and name not in seen:
            seen.add(name)
            seq.append(name)
            if units is not None:
                units[name] = unit
            if deps is not None and inc:
                end = text.find("\n", m.end())
                deps[name] = text[m.end():end if end >= 0 else len(text)]
    return seq


def mentions(name, body):
    """The names the definition `body` of `name` mentions (string and character literals and numbers left out)."""
    body = re.sub(r'"(?:[^"\\]|\\.)*"|\'(?:[^\'\\]|\\.)*\'', "", body)
    return set(IDENT.findall(re.sub(r"\b\d\w*", "", body))) - {name}


def family(name):
    """The names a table built from `-dD` output reads together (a prefix it greps for): those with the same prefix up
    to the first `_` after the first character (`IPPROTO_`, `SOCK_`, `_SC_`, `INT8_`); the signal names, which have
    none (`SIGCHLD`, `SIGTSTP`; the errno names are the kernel's); every other name is a family of its own."""
    i = name.find("_", 1)
    if i > 0:
        return name[: i + 1]
    return "SIG" if name.startswith("SIG") else name


def expected(seq, rank, deps):
    """The names of `seq` that `rank` places, in `rank`'s order except that each comes after the names of `seq` its
    definition mentions (HEADERS-STAGE2-GAPS-N's rule; `deps` as [`sequence`] fills it), as the generator applies it:
    the mentioning name waits, the earliest ready name goes next, and in a cycle the earliest name left:
    {name: position}."""
    names = sorted((n for n in seq if n in rank), key=rank.get)
    at = {n: i for i, n in enumerate(names)}
    need = {n: (mentions(n, deps[n]) & at.keys() if n in deps else set()) - {n} for n in names}
    users = {n: [] for n in names}
    for n in names:
        for d in need[n]:
            users[d].append(n)
    wait = {n: len(need[n]) for n in names}
    ready = [at[n] for n in names if not wait[n]]
    heapq.heapify(ready)
    order, done = [], set()
    while len(order) < len(names):
        n = names[heapq.heappop(ready)] if ready else next(m for m in names if m not in done)
        if n in done:
            continue
        done.add(n)
        order.append(n)
        for u in users[n]:
            wait[u] -= 1
            if not wait[u] and u not in done:
                heapq.heappush(ready, at[u])
    return {n: i for i, n in enumerate(order)}


FEATURE = re.compile(r"_\w*_SOURCE|_FILE_OFFSET_BITS|_TIME_BITS|_REENTRANT|_THREAD_SAFE|_FORTIFY_SOURCE")


def readable(name):
    """Whether a build could read `name`'s place in the order as data (the sweep's measure): an object-like macro (the
    sequences hold only those; a value table needs a value) that is not the C library's own business, i.e. not a
    `__x` name, an include guard (`_X_H`, `_X_H_`) or a feature-test macro. `_SC_*`, `_PC_*`, `_CS_*` and the `_POSIX_*`
    limits stay in: tools build their sysconf and pathconf tables from them."""
    if name.startswith("__") or FEATURE.fullmatch(name):
        return False
    return not (name.startswith("_") and (name.endswith("_H") or name.endswith("_H_")))


def configs():
    rejected = {r["id"] for r in tsv("headers/levels.tsv") if r["reject"] == "1"}
    return [c for c in tsv("spec/abi/ftm-configs.tsv") if c["id"] not in rejected]


def public_headers(inc):
    """visibility.tsv's headers (not `bits/`, `niji/`) that libniji's tree ships."""
    hs = {r["header"] for r in tsv("spec/abi/visibility.tsv") if r["header"] != "-" and not r["header"].startswith(("bits/", "niji/"))}
    tree = inc or os.path.join(ROOT, "libc-include")
    return sorted(h for h in hs if os.path.isfile(os.path.join(tree, h)))


def command(inc, cfg, work):
    cxx = cfg["language"] == "c++"
    cc = "g++" if cxx else "gcc"
    flags = cfg["flags"].split()
    cmd = [cc, *flags, *deprecation_flags(flags)]
    if inc:
        own = subprocess.run([cc, "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
        cmd += ["-nostdinc", "-isystem", inc, "-isystem", own, *kernel_flags(work)]
    return cmd + ["-E", "-dD", "-x", "c++" if cxx else "c", "-"]


def run_all(inc, headers, cfgs, jobs=None, with_deps=False, then=None):
    """{(header, config id): sequence} for every header and configuration that preprocesses without error
    (`with_deps`: (sequence, deps, units), see [`sequence`]; `then`: then((header, config id), that), run in the
    worker, in its place)."""
    out = {}
    with tempfile.TemporaryDirectory(prefix="niji-macro-order-") as work:
        cmds = {c["id"]: command(inc, c, work) for c in cfgs}

        def one(job):
            h, cid = job
            r = subprocess.run(cmds[cid], input=f"#include <{h}>\n", capture_output=True, text=True, timeout=300)
            if r.returncode != 0:
                return h, cid, None
            deps, units = {}, {}
            seq = sequence(r.stdout, inc, deps, units)
            res = (seq, deps, units) if with_deps else seq
            return h, cid, (then((h, cid), res) if then else res)
        work_list = [(h, c["id"]) for h in headers for c in cfgs]
        # In worker processes: reading the output is most of a run's own work.
        for h, cid, res in hp.fork_map(one, work_list, jobs or len(os.sched_getaffinity(0))):
            if res is not None:
                out[(h, cid)] = res
    return out


def merge(seqs):
    """One order for a header from its per-configuration sequences: the longest first, then each name another adds,
    placed after the nearest name before it in that sequence that is already placed (at the start when none is)."""
    order = []
    pos = {}
    for seq in sorted(seqs, key=len, reverse=True):
        prev = None
        for n in seq:
            if n not in pos:
                at = pos[prev] + 1 if prev is not None else 0
                order.insert(at, n)
                pos = {m: i for i, m in enumerate(order)}
            prev = n
    return order


def out_of_order(seq, rank):
    """The names of `seq` that `rank` places, outside one longest subsequence in `rank`'s order (patience sorting)."""
    items = [(rank[n], n) for n in seq if n in rank]
    import bisect
    tails, tails_i, back = [], [], [None] * len(items)
    for i, (r, _) in enumerate(items):
        j = bisect.bisect_left(tails, r)
        back[i] = tails_i[j - 1] if j else None
        if j == len(tails):
            tails.append(r)
            tails_i.append(i)
        else:
            tails[j] = r
            tails_i[j] = i
    keep, i = set(), (tails_i[-1] if tails_i else None)
    while i is not None:
        keep.add(i)
        i = back[i]
    return [n for i, (_, n) in enumerate(items) if i not in keep]


def table_ranks(path):
    ranks = {}
    with open(path, newline="") as f:
        for r in csv.DictReader((x for x in f if not x.startswith("#") and x.strip()), delimiter="\t"):
            ranks.setdefault(r["header"], {})[r["name"]] = int(r["order"])
    return ranks


def probe(out_path, jobs=None):
    cfgs = configs()
    headers = public_headers(None)
    stock = run_all(None, headers, cfgs, jobs)
    shown = {}
    for r in tsv("spec/abi/visibility.tsv"):
        if r["kind"] == "macro":
            shown.setdefault(r["header"], set()).add(r["name"])
    rows = []
    for h in headers:
        order = [n for n in merge([s for (hh, _), s in stock.items() if hh == h]) if n in shown.get(h, ())]
        rows += [(h, n, i) for i, n in enumerate(order)]
    with open(out_path, "w") as f:
        f.write("# Made by spec/tools/macro_order.py probe on the reference system (HEADERS-STAGE2-GAPS-S): for each public\n"
                "# header alone, the rank (`order`, from 0) of each macro visibility.tsv shows there in the order `cc -E -dD`\n"
                "# defines them (the C library's own files; every ftm-configs.tsv configuration, merged). Rows in key order.\n"
                "# headers-gen emits a header's macros in rank order (libapparmor reads <netinet/in.h>'s in that order).\n")
        f.write("header\tname\torder\n")
        for h, n, i in sorted(rows):
            f.write(f"{h}\t{n}\t{i}\n")
    print(f"macro-order probe: {len(rows)} rows, {len(headers)} headers, {len(stock)} sequences")


def compare(k, found, rank, all_lines):
    """For [`sweep`]: one (header, configuration) `k`'s (sequence, deps, units) against `rank`: (differences within a
    family, between any two names, names placed after a name they mention, the lines to report)."""
    seq, deps, units = found
    seq = [n for n in seq if readable(n) and n in rank]
    exp = expected(seq, rank, deps)
    moved = len(out_of_order(sorted(exp, key=exp.get), rank))
    anyb = out_of_order(seq, exp)
    groups = {}
    for n in seq:
        groups.setdefault((units.get(n), family(n)), []).append(n)
    famb = [n for g in groups.values() for n in out_of_order(g, exp)]
    lines = []
    if famb:
        lines.append(f"family order differs [{k[0]} {k[1]}]: {len(famb)}: {' '.join(famb)}")
    if anyb and all_lines:
        lines.append(f"order differs [{k[0]} {k[1]}]: {len(anyb)}: {' '.join(anyb[:16])}")
    return len(famb), len(anyb), moved, lines


def sweep(inc, table, live, jobs=None, show=50, all_lines=False, headers=None):
    cfgs = configs()
    headers = headers or public_headers(inc if inc != "/usr/include" else None)
    t = table_ranks(table)
    if live:
        # The reference's own sequence per configuration, over the names the table holds for the header (the macros
        # visibility.tsv shows there: public names and the include guards a program tests).
        ref = run_all(None, headers, cfgs, jobs)
        ranks = {k: {n: i for i, n in enumerate(s) if n in t.get(k[0], {})} for k, s in ref.items()}
    else:
        ranks = None
    # Each sequence compared in the worker that read it.
    niji = run_all(None if inc == "/usr/include" else inc, headers, cfgs, jobs, with_deps=True,
                   then=lambda k, res: compare(k, res, (ranks.get(k, {}) if live else t.get(k[0], {})), all_lines))
    fam_diffs, any_diffs, moved, lines = 0, 0, 0, []
    for k in sorted(niji):
        fam, anyn, mv, ls = niji[k]
        fam_diffs, any_diffs, moved = fam_diffs + fam, any_diffs + anyn, moved + mv
        lines += ls
    for ln in lines[:show]:
        print(ln)
    print(f"macro-order: {fam_diffs} differences within a family, {any_diffs} between any two names, {moved} names placed "
          f"after a name they mention, {len(niji)} sequences")
    return fam_diffs, lines


if __name__ == "__main__":
    a = sys.argv[1:]
    j = int(a[a.index("--jobs") + 1]) if "--jobs" in a else None
    if a and a[0] == "probe":
        probe(a[1], j)
    elif a and a[0] == "sweep":
        inc = a[a.index("--inc") + 1] if "--inc" in a else os.path.join(ROOT, "libc-include")
        tbl = a[a.index("--table") + 1] if "--table" in a else os.path.join(ROOT, TABLE)
        n = int(a[a.index("--show") + 1]) if "--show" in a else 50
        hs = [a[i + 1] for i, x in enumerate(a[:-1]) if x == "--header"] or None
        d, _ = sweep(inc, tbl, "--live" in a, j, n, "--all" in a, hs)
        sys.exit(1 if d else 0)
    else:
        print(__doc__)
        sys.exit(2)
