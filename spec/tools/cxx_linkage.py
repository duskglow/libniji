#!/usr/bin/env python3
"""Whether a C++ translation unit that includes a public header compiles, bare and inside the program's own
`extern "C" { }`, and the C++ symbols it defines (HEADERS-STAGE2-GAPS-T).

A C++ program may include a C header inside an `extern "C"` block of its own (jemalloc's src/jemalloc_cpp.cpp does
it with <math.h>). A header's C++-only declarations (overloads, templates) then need C++ linkage of their own: a C
function has one declaration per name, and a template has no C linkage.

Black box only: the tool reads whether a compiler accepts a unit (its exit status, never its messages) and the names
of the C++ (`_Z`) symbols the unit defines (`nm`), never a header's text.

Units: every header libniji's tree ships (libc-include, `bits/` and `sys/` included), `#include <h>` alone, and the
call units below, which call a header's C++-only functions as a package does (Yohane's R-H7 repro is the model).
Each in the configurations CONFIGS, in two forms (`bare`, `extern-c`: the include inside `extern "C" { }`) and two
include modes (`lib`: the C++ library's own directories first, as a package build sees them; `c`: -nostdinc, the C
library's headers alone).

Modes:
* `probe OUT.tsv` (on the reference system): runs every unit against the build host's own headers and writes rows
  `unit mode form compiles symbols` (spec/abi/cxx-linkage.tsv): `compiles` the configurations it compiles in
  (`all`, `-` or a list), `symbols` for a call unit the `_Z` symbols it defines without a reserved name (`__`), as
  `cfg,cfg=sym sym|...` groups of configurations with the same set.
* `sweep [--inc DIR] [--table TSV] [--unit U]...`: the same units against libniji's tree (DIR, default libc-include)
  and the comparison with the table: a unit that does not compile where the reference's does, or defines other C++
  symbols, is a difference (`--extra`: list the units that compile only with libniji too). Prints the differences and `cxx-linkage: N differences, M units, K compile only with
  libniji`; exit 1 when N > 0 (the last count is not a difference: a header the reference rejects, `bits/` ones).
"""
import argparse
import concurrent.futures
import csv
import os
import subprocess
import sys
import tempfile

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
TABLE = "spec/abi/cxx-linkage.tsv"
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from header_check import kernel_flags  # noqa: E402

# The -std levels of spec/abi/ftm-configs.tsv's C++ rows, Yohane's repro mode, and the feature-macro sets a C++
# package passes: fortify at -O2, 64-bit time, POSIX and X/Open (g++ predefines _GNU_SOURCE in each; C++ without
# it is no configuration of ftm-configs.tsv, so none here).
CONFIGS = (("cxx98", "-std=c++98"), ("cxx11", "-std=c++11"), ("cxx14", "-std=c++14"), ("cxx17", "-std=c++17"),
           ("cxx20", "-std=c++20"), ("cxx23", "-std=c++23"), ("gnuxx23", "-std=gnu++23 -D_GNU_SOURCE"),
           ("fortify3", "-std=gnu++17 -O2 -D_FORTIFY_SOURCE=3"),
           ("time64", "-std=gnu++17 -D_FILE_OFFSET_BITS=64 -D_TIME_BITS=64"),
           ("posix", "-std=c++17 -D_POSIX_C_SOURCE=200809L"), ("xopen", "-std=c++11 -D_XOPEN_SOURCE=700"))
MODES = ("lib", "c")
FORMS = ("bare", "extern-c")
# The C++-only functions of each header, called and taken as a package does: each overload by its argument type.
CALLS = {
    "math.h": "int niji_t (double d, float f, long double l)\n{\n  return issignaling (d) + issignaling (f) + issignaling (l)"
              " + iscanonical (d) + iscanonical (f) + iscanonical (l) + iszero (d) + iszero (1) + iseqsig (d, 2)"
              " + iseqsig (f, l);\n}\n",
    "string.h": "const char *niji_t (const char *c, char *m, const void *cv, void *v)\n{\n  m = strchr (m, 'a'); m = strrchr (m, 'a');"
                " m = strpbrk (m, c); m = strstr (m, c); v = memchr (v, 0, 1);\n  c = strchr (c, 'a'); c = strstr (c, c); cv = memchr (cv, 0, 1);\n"
                "  return (const char *) v + (m - c) + ((const char *) cv - c);\n}\n",
    "string.h gnu": "const char *niji_t (const char *c, char *m, void *v)\n{\n  m = strchrnul (m, 'a'); m = strcasestr (m, c); v = memrchr (v, 0, 1);"
                    " v = rawmemchr (v, 0);\n  c = strchrnul (c, 'a'); return (const char *) v + (m - c);\n}\n",
    "string.h basename": "char *niji_t (char *m, const char *c) { return basename (m) + (basename (c) - c); }\n",
    "strings.h": "const char *niji_t (const char *c, char *m) { m = index (m, 'a'); m = rindex (m, 'a'); return index (c, 'b') + (m - c); }\n",
    "wchar.h": "const wchar_t *niji_t (const wchar_t *c, wchar_t *m)\n{\n  m = wcschr (m, L'a'); m = wcsrchr (m, L'a'); m = wcspbrk (m, c);"
               " m = wcsstr (m, c); m = wmemchr (m, L'a', 1);\n  return wcschr (c, L'b') + (m - c);\n}\n",
    "stdbit.h": "unsigned int niji_t (unsigned char c, unsigned short s, unsigned int i, unsigned long l, unsigned long long q)\n{\n"
                "  return stdc_leading_zeros (c) + stdc_leading_ones (s) + stdc_trailing_zeros (i) + stdc_count_ones (l)"
                " + stdc_first_leading_one (q) + stdc_bit_width (i) + (unsigned int) stdc_has_single_bit (l);\n}\n",
}


def headers(inc):
    """Every header libniji's tree ships, sorted (`niji/` is libniji's own)."""
    out = []
    for d, _, files in os.walk(inc):
        for f in files:
            rel = os.path.relpath(os.path.join(d, f), inc)
            if f.endswith(".h") and not rel.startswith("niji/"):
                out.append(rel)
    return sorted(out)


def units(hs):
    """{unit name: (text without the include, header)}: one per header, then the call units of the headers in `hs`."""
    out = {h: ("", h) for h in hs}
    for name, body in CALLS.items():
        h = name.split()[0]
        if h in hs:
            out[f"call:{name}"] = (body, h)
    return out


def text(unit, form):
    body, h = unit
    inc = f"#include <{h}>\n"
    return (inc if form == "bare" else f'extern "C" {{\n{inc}}}\n') + body


def cxx_dirs():
    """The C++ library's include directories, in g++'s search order."""
    r = subprocess.run(["g++", "-x", "c++", "-E", "-v", "-"], input="", capture_output=True, text=True, check=True)
    lines = r.stderr.splitlines()
    try:
        a = lines.index("#include <...> search starts here:")
    except ValueError:
        return []
    out = []
    for ln in lines[a + 1:]:
        if ln.startswith("End of search list"):
            break
        d = ln.strip()
        if "c++" in d.split("/"):
            out.append(d)
    return out


def commands(inc, work):
    """{mode: include flags}: the reference's (`inc` None: the build host's own directories) or libniji's tree."""
    lib = [x for d in cxx_dirs() for x in ("-isystem", d)]
    own = subprocess.run(["g++", "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
    if inc is None:
        sysd = ["-isystem", own, "-isystem", "/usr/include/x86_64-linux-gnu", "-isystem", "/usr/include"]
    else:
        sysd = ["-isystem", inc, "-isystem", own, *kernel_flags(work)]
    return {"lib": ["-nostdinc", *lib, *sysd], "c": ["-nostdinc", *sysd]}


def symbols(obj):
    """The `_Z` symbols an object defines whose name holds no reserved identifier (`__`), sorted."""
    r = subprocess.run(["nm", "-P", "--defined-only", obj], capture_output=True, text=True)
    names = {ln.split()[0] for ln in r.stdout.splitlines() if ln.strip()}
    return sorted(n for n in names if n.startswith("_Z") and "__" not in n)


def run_all(inc, only=None, jobs=None):
    """{(unit, mode, form): {config id: symbols or None (does not compile)}} for libniji's tree `inc` or (None) the
    build host's headers."""
    hs = headers(inc or os.path.join(ROOT, "libc-include"))
    us = units(hs)
    if only:
        us = {k: v for k, v in us.items() if k in only}
    out = {}
    with tempfile.TemporaryDirectory(prefix="niji-cxx-linkage-") as work:
        modes = commands(inc, work)

        def one(job):
            i, name, mode, form, (cid, flags) = job
            src = os.path.join(work, f"u{i}.cc")
            with open(src, "w") as f:
                f.write(text(us[name], form))
            call = name.startswith("call:")
            obj = src[:-3] + ".o"
            cmd = ["g++", *flags.split(), *modes[mode], *(["-c", "-o", obj] if call else ["-fsyntax-only"]), src]
            r = subprocess.run(cmd, capture_output=True, text=True, timeout=300)
            got = (symbols(obj) if call else []) if r.returncode == 0 else None
            for p in (src, obj):
                if os.path.exists(p):
                    os.remove(p)
            return (name, mode, form), cid, got
        work_list = [(i, *j) for i, j in enumerate((n, m, f, c) for n in us for m in MODES for f in FORMS for c in CONFIGS)]
        with concurrent.futures.ThreadPoolExecutor(max_workers=jobs or min(32, os.cpu_count() or 2)) as ex:
            for key, cid, got in ex.map(one, work_list):
                out.setdefault(key, {})[cid] = got
    return out


def cell(cids):
    ids = [c for c, _ in CONFIGS]
    return "all" if list(cids) == ids else ",".join(cids) or "-"


def parse_cell(s):
    ids = [c for c, _ in CONFIGS]
    return set(ids) if s == "all" else set() if s == "-" else set(s.split(","))


def rows(results):
    out = []
    for (name, mode, form), per in sorted(results.items()):
        ok = [c for c, _ in CONFIGS if per.get(c) is not None]
        groups = {}
        if name.startswith("call:"):
            for c in ok:
                groups.setdefault(" ".join(per[c]), []).append(c)
        sym = "|".join(f"{','.join(cs)}={s}" for s, cs in groups.items())
        out.append({"unit": name, "mode": mode, "form": form, "compiles": cell(ok), "symbols": sym})
    return out


def read_table(path):
    with open(path, newline="") as f:
        lines = [ln for ln in f if not ln.startswith("#")]
    return list(csv.DictReader(lines, delimiter="\t", quoting=csv.QUOTE_NONE))


def compare(table, results, show_extra=False):
    """(difference lines, units compared, compiles only with libniji)."""
    diffs, extra = [], 0
    for r in table:
        key = (r["unit"], r["mode"], r["form"])
        if key not in results:
            continue
        per = results[key]
        want = parse_cell(r["compiles"])
        miss = [c for c, _ in CONFIGS if c in want and per.get(c) is None]
        more = [c for c, _ in CONFIGS if c not in want and per.get(c) is not None]
        extra += len(more)
        if more and show_extra:
            print(f"cxx-linkage: only with libniji: {r['unit']} {r['mode']} {r['form']}: {cell(more)}")
        if miss:
            diffs.append(f"{r['unit']} {r['mode']} {r['form']}: does not compile in {cell(miss)} (the reference's does)")
        for grp in filter(None, r["symbols"].split("|")):
            cs, _, s = grp.partition("=")
            for c in cs.split(","):
                if per.get(c) is not None and " ".join(per[c]) != s:
                    diffs.append(f"{r['unit']} {r['mode']} {r['form']} {c}: C++ symbols [{' '.join(per[c])}], the reference's [{s}]")
    return diffs, len(table), extra


def sweep(inc, table_path, only=None, jobs=None, show_extra=False):
    table = read_table(table_path)
    if only:
        table = [r for r in table if r["unit"] in only]
    return compare(table, run_all(inc, only=set(only) if only else None, jobs=jobs), show_extra)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("probe")
    p.add_argument("out")
    s = sub.add_parser("sweep")
    s.add_argument("--inc", default=os.path.join(ROOT, "libc-include"))
    s.add_argument("--table", default=os.path.join(ROOT, TABLE))
    s.add_argument("--unit", action="append", default=[])
    s.add_argument("--extra", action="store_true", help="list the units that compile only with libniji")
    a = ap.parse_args()
    if a.cmd == "probe":
        res = run_all(None)
        with open(a.out, "w") as f:
            f.write(f"# Made by spec/tools/cxx_linkage.py probe on the reference system (HEADERS-STAGE2-GAPS-T): whether a C++\n"
                    f"# unit that includes the header (call:<h>: and calls its C++-only functions) compiles, bare and inside extern \"C\" {{ }},\n"
                    f"# per include mode (lib: the C++ library's directories first; c: the C library's alone); the C++ symbols a call unit defines.\n")
            f.write("unit\tmode\tform\tcompiles\tsymbols\n")
            for r in rows(res):
                f.write("\t".join(r[k] for k in ("unit", "mode", "form", "compiles", "symbols")) + "\n")
        print(f"cxx-linkage probe: {len(res)} rows")
        return 0
    diffs, n, extra = sweep(os.path.abspath(a.inc), a.table, a.unit or None, show_extra=a.extra)
    for d in diffs:
        print(f"cxx-linkage: {d}")
    print(f"cxx-linkage: {len(diffs)} differences, {n} units, {extra} compile only with libniji")
    return 1 if diffs else 0


if __name__ == "__main__":
    sys.exit(main())
