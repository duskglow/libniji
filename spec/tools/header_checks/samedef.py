#!/usr/bin/env python3
"""SAMEDEF (HEADERS-TEMP-FAILURE-RETRY-ONE): a macro two of libniji's installed headers define has one definition.

C 6.10.3p2: a macro may be redefined only by an identical definition (same parameters, same replacement list, same
white-space separation), so a program that includes two headers defining one macro differently gets a redefinition
diagnostic, or (where the second header guards its copy with `#ifndef`) a definition that depends on the order of
its includes. dup.py's all-headers unit cannot see the guarded copy (it is skipped there), so this check reads each
header on its own.

For each configuration of spec/abi/ftm-configs.tsv that headers/levels.tsv does not reject, every header of the
slice tables (except the `must_fail` ones) is preprocessed alone with `-E -dD` against the tree under check
(`-nostdinc`, as every header_check unit). Each `#define N ...` that lies in the tree is recorded with its text (gcc
prints a definition with its white space normalised: parameters and replacement list as C compares them). A FAIL per
macro N for which, in one configuration, two different files of the tree give N different texts. Definitions outside
the tree (the compiler's and the kernel's headers) are not compared.

Only the headers that can matter are preprocessed: a `#define` line is never the result of a macro expansion, so a
text scan of the tree names every macro that two files define at all (`candidates`); a header whose own text defines
none of them is skipped (its definitions are each the only one), unless a file outside the slice tables defines one
(then every header runs, as that file is reached only through its includers).

Known differences: headers/samedef-listed.tsv (name; files: the files that define it, comma-separated, sorted; why:
`reference: ...` where a black-box probe shows the reference's headers have the same difference, `defect: ...` for a
libniji defect still to fix). A listed name with exactly those files passes; a listed row that no longer differs, or
whose why is neither, fails (the list only shrinks).

    python3 spec/tools/header_checks/samedef.py [--include DIR] [--rows]   # the check alone; --rows: every finding
                                                                            # as a samedef-listed.tsv row on stdout
"""
import os
import re
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor

LISTED = "headers/samedef-listed.tsv"
# `--only` with a regex matching this runs problems() too (header_check.py; the plants' command).
problems_title = "samedef: one text per macro across headers"
MARKER = re.compile(r'^# (\d+) "((?:\\.|[^"\\])*)"((?: \d)*)$')
DEFINE = re.compile(r"^#define ([A-Za-z_]\w*)(.*)$")
# `-E -dD` lists the compiler's predefined macros under these pseudo-files.
PSEUDO = ("<built-in>", "<command-line>")


def kernel_dir(work):
    """The kernel UAPI headers of the build host, as header_check.py links them (libniji ships none)."""
    kern = os.path.join(work, "samedef-kernel-uapi")
    os.makedirs(kern, exist_ok=True)
    for d in ("linux", "asm-generic", "asm"):
        for base in ("/usr/include", "/usr/include/x86_64-linux-gnu"):
            src = os.path.join(base, d)
            if os.path.isdir(src) and not os.path.lexists(os.path.join(kern, d)):
                os.symlink(src, os.path.join(kern, d))
    return kern


def preprocess(cfg, inc, gccinc, kern, header):
    cxx = cfg["language"] == "c++"
    cmd = ["g++" if cxx else "gcc", *cfg["flags"].split(), "-nostdinc", "-isystem", inc, "-isystem", gccinc,
           "-isystem", kern, "-E", "-dD", "-x", "c++" if cxx else "c", "-"]
    r = subprocess.run(cmd, input=f"#include <{header}>\n", capture_output=True, text=True)
    return r.stdout


def definitions(text, inc):
    """{(name, file relative to inc): {definition text}} of one `-E -dD` output: the definitions in the tree only."""
    prefix = inc.rstrip("/") + "/"
    out = {}
    file = ""
    for raw in text.split("\n"):
        if not raw.startswith("#"):
            continue
        m = MARKER.match(raw)
        if m:
            file = m.group(2)
            continue
        d = DEFINE.match(raw)
        if d and file.startswith(prefix) and file not in PSEUDO:
            out.setdefault((d.group(1), file[len(prefix):]), set()).add(d.group(2).strip())
    return out


def differing(defs):
    """{name: {file: {texts}}} -> {name: files} for each name two files give different texts."""
    by_name = {}
    for (name, file), texts in defs.items():
        by_name.setdefault(name, {}).setdefault(file, set()).update(texts)
    out = {}
    for name, files in by_name.items():
        if len(files) < 2:
            continue
        bad = set()
        items = sorted(files.items())
        for i, (fa, ta) in enumerate(items):
            for fb, tb in items[i + 1:]:
                if ta != tb:
                    bad.update((fa, fb))
        if bad:
            out[name] = bad
    return out


def find(inc, gccinc, work, cfgs, rejected, headers):
    """{name: (files, [config ids], {file: texts} of the first configuration)} over every configuration."""
    kern = kernel_dir(work)
    run = [c for c in cfgs if c["id"] not in rejected]
    jobs = [(c, h) for c in run for h in headers]
    with ThreadPoolExecutor(max_workers=min(16, os.cpu_count() or 1)) as pool:
        outs = list(pool.map(lambda j: (j[0], definitions(preprocess(j[0], inc, gccinc, kern, j[1]), inc)), jobs))
    per_cfg = {}
    for c, defs in outs:
        acc = per_cfg.setdefault(c["id"], {})
        for k, v in defs.items():
            acc.setdefault(k, set()).update(v)
    found = {}
    for cid in [c["id"] for c in run]:
        acc = per_cfg.get(cid, {})
        for name, files in differing(acc).items():
            fs, ids, texts = found.setdefault(name, (set(), [], {f: sorted(acc[(name, f)]) for f in files}))
            fs.update(files)
            ids.append(cid)
    return found


def listed(rows):
    """headers/samedef-listed.tsv: ({name: files}, [FAIL lines for rows without a reason])."""
    known, bad = {}, []
    for r in rows(LISTED):
        known[r["name"]] = r["files"]
        if not re.match(r"(reference|defect): \S", r.get("why") or ""):
            bad.append(f"SAMEDEF {r['name']}: {LISTED} gives no reason (why: 'reference: ...' or 'defect: ...')")
    return known, bad


def report(found, known, all_ids):
    lines = []
    for name, (files, ids, texts) in sorted(found.items()):
        have = ",".join(sorted(files))
        if known.get(name) == have:
            continue
        cfgs = "every configuration" if len(ids) == len(all_ids) else ", ".join(ids)
        shown = "; ".join(f"{f}: {' | '.join(t)}" for f, t in sorted(texts.items()))[:600]
        was = f"; {LISTED} lists it in {known[name]}" if name in known else ""
        lines.append(f"SAMEDEF {name}: defined differently in {', '.join(sorted(files))} ({cfgs}): {shown}{was}")
    for name, files in sorted(known.items()):
        if name not in found:
            lines.append(f"SAMEDEF {name}: {LISTED} lists it in {files}, but its definitions agree now: remove the row")
    return lines


def units(ctx):
    """No spec clause (black-box probe of the reference, HEADERS-TEMP-FAILURE-RETRY-ONE: <signal.h> and <unistd.h>
    meet in either order with no diagnostic under -Wsystem-headers -Werror, C and C++; TEMP_FAILURE_RETRY in the GNU
    levels): both orders, each configuration; where the macro is shown, a use of it compiles (a call retried while it
    fails with EINTR, the value the call's, as `long int`)."""
    rejected = {r["id"] for r in ctx.rows("headers/levels.tsv") if r["reject"] == "1"}
    use = ("#include <errno.h>\n#ifdef TEMP_FAILURE_RETRY\nint niji_tfr_call (void);\n"
           "long int niji_tfr (void);\nlong int niji_tfr (void) { return TEMP_FAILURE_RETRY (niji_tfr_call ()); }\n#endif\n")
    out = []
    for c in ctx.cfgs:
        if c["id"] in rejected:
            continue
        for a, b in (("signal.h", "unistd.h"), ("unistd.h", "signal.h")):
            out.append((c["id"], f"samedef: TEMP_FAILURE_RETRY {a} then {b}", f"#include <{a}>\n#include <{b}>\n{use}"))
        for a, b in LSEEK_PAIRS:
            out.append((c["id"], f"samedef: L_SET group {a} then {b}", f"#include <{a}>\n#include <{b}>\n{LSEEK_USE}"))
    return out


# No spec clause (black-box probe of the reference, HEADERS-LSEEK-AND-SYSCALL-NAMES: <sys/file.h> spells L_SET,
# L_INCR, L_XTND 0, 1, 2 and <unistd.h>/<signal.h> SEEK_SET, SEEK_CUR, SEEK_END, each under one group guard, so they
# meet in either order with no diagnostic under -Wsystem-headers -Werror, C and C++, and the values are 0, 1, 2).
LSEEK_PAIRS = [("unistd.h", "sys/file.h"), ("sys/file.h", "unistd.h"), ("signal.h", "sys/file.h"), ("sys/file.h", "signal.h")]
LSEEK_USE = ("#ifdef L_SET\ntypedef char niji_l_seek[L_SET == 0 && L_INCR == 1 && L_XTND == 2 ? 1 : -1];\n#endif\n")


SCAN = re.compile(r"^[ \t]*#[ \t]*define[ \t]+([A-Za-z_]\w*)", re.M)


def candidates(inc):
    """The files (relative to inc) whose text defines a macro another file of the tree defines too."""
    by_name = {}
    for d, _, names in os.walk(inc):
        for f in names:
            p = os.path.join(d, f)
            with open(p, errors="replace") as fh:
                for n in set(SCAN.findall(fh.read())):
                    by_name.setdefault(n, set()).add(os.path.relpath(p, inc))
    return {f for files in by_name.values() if len(files) > 1 for f in files}


def problems(ctx):
    gccinc = subprocess.run(["gcc", "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
    rejected = {r["id"] for r in ctx.rows("headers/levels.tsv") if r["reject"] == "1"}
    headers = [r["header"] for r in ctx.slice_rows if r["header"] not in ctx.must_fail]
    cand = candidates(ctx.inc)
    if cand <= {r["header"] for r in ctx.slice_rows}:
        headers = [h for h in headers if h in cand]
    found = find(ctx.inc, gccinc, ctx.work, ctx.cfgs, rejected, headers)
    ids = [c["id"] for c in ctx.cfgs if c["id"] not in rejected]
    if getattr(ctx, "dump_rows", False):
        for name, (files, _, _) in sorted(found.items()):
            print(f"{name}\t{','.join(sorted(files))}")
    known, bad = listed(ctx.rows)
    return bad + report(found, known, ids)


def main():
    import argparse
    import tempfile
    import types
    sys.path.insert(0, os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    import header_check as hc
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--include", default=os.path.join(hc.ROOT, "libc-include"))
    ap.add_argument("--rows", action="store_true")
    args = ap.parse_args()
    srows, _ = hc.slice_rows()
    must_fail = {x for _, mod in hc.slice_checks() for x in getattr(mod, "must_fail", ())}
    ctx = types.SimpleNamespace(rows=hc.rows, cfgs=hc.rows("spec/abi/ftm-configs.tsv"), slice_rows=srows,
                                must_fail=must_fail, inc=os.path.abspath(args.include),
                                work=tempfile.mkdtemp(prefix="samedef."), dump_rows=args.rows)
    lines = problems(ctx)
    for p in lines:
        print(f"FAIL {p}", file=sys.stderr if args.rows else sys.stdout)
    print(f"samedef: {len(lines)} failed", file=sys.stderr)
    return 1 if lines else 0


if __name__ == "__main__":
    sys.exit(main())
