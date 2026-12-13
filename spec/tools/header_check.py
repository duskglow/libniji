#!/usr/bin/env python3
"""Check libniji's generated headers (plan/headers.md section 3; SL-HEADERS-S05): P5 hygiene, the level model,
P1 identity with the tables and P8 kernel UAPI coexistence.

    python3 spec/tools/header_check.py [--work DIR] [--include DIR]

Needs gcc and g++ (clang-19 or clang for the clang P5 units, optional; any host; no reference headers are read: every unit is compiled with `-nostdinc
-isystem <DIR> -isystem <the compiler's own include>`, DIR = libc-include/ by default, or the tree `cargo xtask
so` staged, target/niji/include).

Which headers are checked is data: one file per header slice, `headers/slices/<slice>.tsv`, one row per header
(columns `header`, `p1`, `uapi`; plan/headers.md section 4, "Adding a slice"). Checks of one slice only live in
`spec/tools/header_checks/<slice>.py`, found by listing that directory (SL-HEADERS-REGISTRY): a slice adds files and
edits no list or function here. For each configuration of spec/abi/ftm-configs.tsv:

* slices  every row names a header with a template `headers/<header>.in`, no header is in two rows, and every
          template is in a row (each problem one FAIL naming the row);
* levels  a unit that includes features.h and `#error`s unless each `__NIJI_<level>` equals its
          headers/levels.tsv cell; it must compile, or fail for a configuration levels.tsv rejects;
* P5      each header of the slice tables compiles alone and included twice, `-Wall -Wextra -Wsystem-headers -Werror`;
          and with clang where one is installed (`clang_p5`: C and C++, strict and GNU modes; skipped with a printed
          reason otherwise);
* P1      per (header, configuration), for the rows with `p1` 1: every macros.tsv integer value (in each header that
          shows the macro, whichever header owns its row; reserved names only in the owner), typedefs.tsv size and
          alignment and layouts.tsv structure size and alignment of what visibility.tsv makes visible there;
* slice   the units of each `header_checks/<slice>.py` (`units(ctx)`, and FAIL lines from `problems(ctx)`), each
          followed by its fragments `header_checks/<slice>.d/<NN-family>.py` in file-name order (the same interface:
          a story adds a family's checks as a new fragment, HEADERS-FRAGMENTS); a module or fragment may also name `p1_skip` ((header, name) rows P1 leaves out) and `must_fail` (headers shipped to fail: no P5
          unit, and a unit titled "... must fail" passes only when it fails with libniji's "is not provided" #error);
* P8      each header with the kernel UAPI headers of its `uapi` cell, both include orders (see `p8`).
* P9      each header that shows a typedef the compiler's <stddef.h> or <stdarg.h> defines, with those headers
          before and after it (see `compiler_order_units`).
* P1G     the include guards headers/reserved.tsv emits: defined with their value where visibility.tsv shows them in
          a `p1` 1 header, not defined where it does not (see `guard_units`).

Prints one FAIL line per failing unit, then (when any failed) `header_check: FAIL by check: <check> <n>, ...` (a
slice module's or fragment's name for its problems, `slices` for the slice table's, a unit's first title word, e.g.
`P5`, for the units) and `header_check: N failed of M`; exit 1 when any failed. `--shard K/N` runs part K of N (the
K-th of every N units and of every N modules' problems, or a module's `problems_part`; a gate runs the N parts as tests
side by side, together the whole check); `--shard-self-test N` checks that cut without compiling. `--only REGEX` runs
only the units whose title matches (no P8; slice-module problems only of a module whose `problems_title` it matches;
a plant's command); a whole run that selects none fails. A module's problems run counts one unit per FAIL line it returns, or one
passed unit when it returns none.

The units run in parallel (HEADER-CHECK-PARALLEL): at most `--jobs` compilers at a time (default and ceiling: the
CPUs this process may use, `cpu_budget`), counted over the units, the clang P5 and P8 units and every compiler the
slice modules' `problems(ctx)` start, each module's `problems` in a process of its own. The output does not depend on
the order the units finish: every line, the result list and the exit status are a serial run's, in a serial run's
order (`--jobs 1` runs one compiler at a time).

A gcc/g++ `-fsyntax-only` run whose inputs (command, unit text, compiler, include-directory listings, every file its
stored run read) are unchanged gives the stored run's result without starting the compiler (spec/tools/unit_cache.py,
D-X.192; store target/header-check-cache/); so does a form.py object probe (`-c`, then `nm -S`; D-X.202). Every compiler runs with `--no-cache`, NIJI_HEADER_CHECK_CACHE=0 or
NIJI_TRAIN=1.
"""
import argparse
import concurrent.futures
import glob
import hashlib
import importlib.util
import os
import pickle
import re
import subprocess
import sys
import tempfile
import traceback
import types

# Check fragments (header_checks/<slice>.d/*.py) import shared helpers (`expand`) from this module by name, also when
# it runs as a script.
sys.modules.setdefault("header_check", sys.modules[__name__])
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import header_probe as hp  # noqa: E402  (ROOT, c_integer_names)
import unit_cache  # noqa: E402  (the compiler runs' result cache, GATE-XTASK-TESTS-PATH)

ROOT = hp.ROOT
SLICES = "headers/slices"
CHECKS = os.path.join(os.path.dirname(os.path.abspath(__file__)), "header_checks")
COLS = [("isoc", "ISOC"), ("posix", "POSIX"), ("xsi", "XSI"), ("misc", "MISC"), ("gnu", "GNU"), ("lfs", "LFS"), ("lfs64", "LFS64"),
        ("fob64", "FOB64"), ("time64", "TIME64"), ("dynstack", "DYNSTACK"), ("fortify", "FORTIFY"), ("cxx", "CXX")]
# Macros whose definition is not a constant expression in some configurations (limits.h.in: a sysconf call where the
# minimum thread stack size is dynamic; signal.h's MINSIGSTKSZ and SIGSTKSZ under `_DYNAMIC_STACK_SIZE_SOURCE` and
# `_GNU_SOURCE`), so a static assertion on the value cannot be written for them.
NOT_CONSTANT = {"PTHREAD_STACK_MIN", "MINSIGSTKSZ", "SIGSTKSZ"}
# A reserved name (C 7.1.3: `_` and a capital or a second `_`) that a header shows but whose macros.tsv row another
# header owns: emitted only where headers/reserved.tsv says, and `_POSIX_C_SOURCE` takes its value from the
# configuration, so P1 asserts such a value only in the owning header.
RESERVED = re.compile(r"_[A-Z_]")
INT_SUFFIX = {"int": "", "char": "", "long": "L", "long long": "LL", "unsigned int": "U", "unsigned long": "UL", "unsigned long long": "ULL"}


def slice_rows():
    """(rows, problems): the rows of every headers/slices/*.tsv in file-name order, each a dict with its `where`
    (`headers/slices/s09.tsv:7`), and one message per row or template that breaks the rules of the module docstring."""
    out, problems, seen = [], [], {}
    for path in sorted(glob.glob(os.path.join(ROOT, SLICES, "*.tsv"))):
        rel = os.path.relpath(path, ROOT)
        head = None
        with open(path) as f:
            for n, line in enumerate(f, 1):
                if line.startswith("#") or not line.strip():
                    continue
                cells = line.rstrip("\n").split("\t")
                if head is None:
                    head = cells
                    if head[:3] != ["header", "p1", "uapi"]:
                        problems.append(f"{rel}:{n}: columns are {head}, not header, p1, uapi")
                        break
                    continue
                r = dict(zip(head, cells))
                r["where"] = f"{rel}:{n}"
                h = r.get("header", "")
                if not os.path.isfile(os.path.join(ROOT, "headers", h + ".in")):
                    problems.append(f"{r['where']}: {h}: no template headers/{h}.in")
                if h in seen:
                    problems.append(f"{r['where']}: {h} is also in {seen[h]}")
                    continue
                if r.get("p1") not in ("0", "1"):
                    problems.append(f"{r['where']}: {h}: p1 is {r.get('p1')!r}, not 0 or 1")
                seen[h] = r["where"]
                out.append(r)
    for t in sorted(glob.glob(os.path.join(ROOT, "headers", "**", "*.h.in"), recursive=True)):
        h = os.path.relpath(t, os.path.join(ROOT, "headers"))[:-3]
        if h not in seen:
            problems.append(f"headers/{h}.in: {h} is in no {SLICES}/*.tsv row")
    return out, problems


def slice_checks():
    """The per-slice check modules spec/tools/header_checks/*.py, in file-name order, each followed by its fragments
    header_checks/<slice>.d/*.py in file-name order (named `<slice>.d/<fragment>`)."""
    mods = []

    def load(name, path):
        key = re.sub(r"[^A-Za-z0-9_]", "_", name)
        spec = importlib.util.spec_from_file_location(f"header_checks_{key}", path)
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
        mods.append((name, mod))

    for path in sorted(glob.glob(os.path.join(CHECKS, "*.py"))):
        name = os.path.basename(path)[:-3]
        if name.startswith("_"):
            continue
        load(name, path)
        for frag in sorted(glob.glob(os.path.join(CHECKS, name + ".d", "*.py"))):
            load(f"{name}.d/{os.path.basename(frag)[:-3]}", frag)
    # A fragment directory without its slice module would be skipped silently.
    for d in sorted(glob.glob(os.path.join(CHECKS, "*.d"))):
        if not os.path.isfile(d[:-2] + ".py"):
            raise SystemExit(f"{d}: no slice module {os.path.basename(d)[:-2]}.py beside it")
    return mods


def expand(configs, ids):
    """The configuration ids a visibility.tsv `configs` cell names."""
    if configs == "*":
        return set(ids)
    if configs.startswith("!"):
        return set(ids) - set(configs[1:].split(","))
    return set(configs.split(","))


STRING_MACRO = re.compile(r"char\[(\d+)\]")


def exact_units(ctx, header, names, types=None):
    """Units for slice check modules: each name of `names` in <header> exactly where visibility.tsv shows it there
    (no row: nowhere), one unit per configuration. Where shown: a macro is defined, a `char[N]` macros.tsv row has
    size N (and, C++11 on, its characters), a type-valued macro (`types`: name -> type) names that type, and a
    typedef has its typedefs.tsv size and alignment (C++: the `cxx` spelling, which enters linkage names). Where not
    shown: the macro is not defined, and the typedef name is free for the program (`extern int NAME;` compiles)."""
    types = types or {}
    vis = {r["name"]: r for r in ctx.vis if r["header"] == header and r["name"] in names}
    cfg = {c["id"]: c for c in ctx.cfgs}
    out = []
    for cid in ctx.ids:
        cxx, cxx11 = cfg[cid]["language"] == "c++", cfg[cid]["language"] == "c++" and cid != "cxx98"
        lines = [f"#include <{header}>"]
        if cxx11:
            lines.append("constexpr bool niji_streq(const char *a, const char *b) "
                         "{ return *a == *b && (*a == 0 || niji_streq(a + 1, b + 1)); }")
        for i, n in enumerate(names):
            r = vis.get(n)
            shown = r is not None and cid in expand(r["configs"], ctx.ids)
            kind = r["kind"] if r else ("typedef" if n in ctx.typedefs else "macro")
            tests = []
            if kind == "macro":
                lines.append(f"#if{'n' if shown else ''}def {n}\n#error \"{n} {'not ' if shown else ''}defined\"\n#endif")
                m = ctx.macros.get(n)
                size = STRING_MACRO.fullmatch(m["type"]) if m else None
                if shown and size:
                    tests.append(f"sizeof({n}) == {size.group(1)}")
                    if cxx11:
                        lines.append(f"static_assert(niji_streq({n}, {m['value']}), \"{n}\");")
                if shown and n in types:
                    tests.append(f"__is_same({n}, {types[n]})" if cxx else f"__builtin_types_compatible_p({n}, {types[n]})")
            elif shown:
                t = ctx.typedefs[n]
                tests += [f"sizeof({n}) == {t['size']}", f"__alignof__({n}) == {t['align']}"]
                if cxx:
                    tests.append(f"__is_same({n}, {t['cxx']})")
            else:
                lines.append(f"extern int {n};")
            lines += [f"typedef char niji_exact_{i}_{j}[({x}) ? 1 : -1];" for j, x in enumerate(tests)]
        out.append((cid, f"exact {header}", "\n".join(lines) + "\nint niji_exact_tu;\n"))
    return out


COMPILER_TYPEDEFS = ("max_align_t", "size_t", "ptrdiff_t", "wchar_t", "wint_t", "nullptr_t", "va_list", "__gnuc_va_list")
ORDER_CONFIGS = ("c89", "c11", "gnu2x", "cxx98", "cxx11", "cxx23")


def compiler_order_units(ctx):
    """P9 (HEADERS-STAGE2-GAPS-A; no spec clause: C 7.21 and 7.16 give <stddef.h> and <stdarg.h> to the compiler):
    each header that shows a typedef the compiler's own <stddef.h> or <stdarg.h> also defines (visibility.tsv)
    compiles with those two headers included before it and after it, in C89, C11, GNU C2X, C++98, C++11 and C++23.
    A typedef the header spells itself as another type (an anonymous `max_align_t` structure is a type of its own)
    conflicts in one order or both; a header that relies on the compiler's guard macros fails the order it does not
    guard."""
    heads = sorted({r["header"] for r in ctx.vis if r["kind"] == "typedef" and r["name"] in COMPILER_TYPEDEFS
                    and r["header"] != "-"} & {r["header"] for r in ctx.slice_rows})
    tail = "#include <stddef.h>\n#include <stdarg.h>\n"
    return {cid: [(f"P9 {h} {o}", (tail + f"#include <{h}>\n" if o == "after" else f"#include <{h}>\n" + tail)
                   + "int niji_p9_tu;\n") for h in heads for o in ("after", "before")]
            for cid in ORDER_CONFIGS if cid in ctx.ids}


def p1_units(ctx):
    """P1 (plan/headers.md section 3) of the headers whose slice row has `p1` 1: per (header, configuration) one unit
    that includes the header and asserts, for what the header makes visible there, every macros.tsv integer value
    (whichever header owns the row; a reserved name only in its owner), every typedef size and alignment of typedefs.tsv and every structure size and alignment of layouts.tsv. A false
    condition is a negative array size, which every language mode rejects (C89 and C++98 have no static assertion)."""
    p1 = {r["header"] for r in ctx.slice_rows if r["p1"] == "1"}
    macros, typedefs, layouts = ctx.macros, ctx.typedefs, ctx.layouts
    out = {}
    for r in ctx.vis:
        h = r["header"]
        if h not in p1 or r["kind"] not in ("macro", "typedef", "struct"):
            continue
        n = r["name"]
        if n in NOT_CONSTANT:
            continue
        if n.startswith("__") or (n.startswith("_") and n.rstrip("_").endswith("_H")):
            continue  # reserved names are emitted only where headers/reserved.tsv says so (owner rulings R-H2, R-H3)
        if (h, n) in ctx.p1_skip:
            continue  # a slice check module's `p1_skip` names it, with the reason
        if r["kind"] == "typedef" and n in typedefs and typedefs[n]["cxx"] == "_IO_FILE" and not any(
                v["header"] == h and v["name"] == "_IO_FILE" and v["kind"] == "struct" for v in ctx.vis):
            continue  # FILE named by a header that does not show struct _IO_FILE: the type stays incomplete there
        tests = []
        # A macro is asserted in every header that shows it, whichever header owns its macros.tsv row (the row's
        # value is the one name's value everywhere): an owner with `p1` 0, or one no slice ships, would otherwise leave
        # the value checked nowhere (HEADERS-GEN-SHARED). Reserved names only in their owner (RESERVED).
        borrowed_ok = n in macros and (macros[n]["header"] == h or not RESERVED.match(n))
        # A header whose name has another value in the reference (spec/abi/macro-values.tsv) is asserted with that one.
        m = ctx.header_values.get((h, n), macros.get(n))
        if r["kind"] == "macro" and m and m["type"] in INT_SUFFIX and borrowed_ok:
            v = int(m["value"])
            sfx = INT_SUFFIX[m["type"]]
            # The most negative 64-bit value has no literal: its magnitude does not fit the type (C 6.4.4.1).
            lit = ("(%d%s - 1)" % (v + 1, sfx)) if v in (-2**63, -2**31) and sfx in ("L", "LL", "") else "(%d%s)" % (v, sfx)
            tests.append(f"(({n}) == {lit})")
        elif r["kind"] == "typedef" and n in typedefs and typedefs[n]["size"]:
            t = typedefs[n]
            tests.append(f"sizeof({n}) == {t['size']}")
            tests.append(f"__alignof__({n}) == {t['align']}")
        elif r["kind"] == "struct" and ("struct " + n) in layouts:
            t = layouts["struct " + n]
            # A tag defined inside another structure (headers/nested-tags.tsv) is spelled through that structure's
            # member, the same type in C and C++ (C++ scopes the tag to the outer class).
            spell = nested_spelling(ctx, "struct " + n) or f"struct {n}"
            tests.append(f"sizeof({spell}) == {t['offset_or_size']}")
            tests.append(f"__alignof__({spell}) == {t['align']}")
        for cid in expand(r["configs"], ctx.ids):
            out.setdefault((h, cid), []).extend(tests)
    units = {}
    for (h, cid), tests in out.items():
        if tests:
            body = f"#include <{h}>\n" + "".join(f"typedef char niji_p1_{i}[({t}) ? 1 : -1];\n" for i, t in enumerate(tests))
            units.setdefault(cid, []).append((f"P1 {h}", body))
    return units


def nested_spelling(ctx, tag):
    """`__typeof__` of the member of the outer structure that has the nested tag `tag` as its (element) type, or None
    when headers/nested-tags.tsv does not nest it."""
    outer = ctx.nested_tags.get(tag)
    if outer is None:
        return None
    for r in ctx.rows("spec/abi/layouts.tsv"):
        # The member may sit in an unnamed union of the outer structure (`icmp_hun.ih_idseq`): the path is the
        # member access as written.
        if r["type"] == outer and r["member"] and "<anon>" not in r["member"] and r["member_type"].split("[")[0] == tag:
            idx = "[0]" if r["member_type"].endswith("]") else ""
            return f"__typeof__ ((({outer} *) 0)->{r['member']}{idx})"
    return None


def guard_units(ctx):
    """P1G (no spec clause: owner ruling R-H2, the reserved include guards that other software tests): for every
    include guard `headers/reserved.tsv` emits and every header with `p1` 1 that visibility.tsv shows it in, one unit
    per configuration. Where shown, the guard is defined with its macros.tsv value, usable in #if (perl's nostdio.h
    and the kernel's linux/libc-compat.h test it with #if); where not shown, it is not defined, since it states that
    its header was included. P1 leaves the reserved names out (they are emitted only where reserved.tsv says)."""
    emit = {r["name"] for r in ctx.rows("headers/reserved.tsv") if r["policy"] in ("emit", "emit-once")}
    guards = {n for n in emit if n.startswith("_") and not n.startswith("__") and n.rstrip("_").endswith("_H")}
    p1 = {r["header"] for r in ctx.slice_rows if r["p1"] == "1"}
    units = {}
    for r in ctx.vis:
        n, h = r["name"], r["header"]
        if n not in guards or h not in p1 or r["kind"] != "macro":
            continue
        shown = expand(r["configs"], ctx.ids)
        v = ctx.macros[n]["value"]
        for cid in ctx.ids:
            test = (f"#if !defined {n} || {n} != {v}\n#error \"{n} is not {v}\"\n#endif\n" if cid in shown
                    else f"#ifdef {n}\n#error \"{n} defined\"\n#endif\n")
            units.setdefault(cid, []).append((f"P1G {h} {n}", f"#include <{h}>\n{test}int niji_p1g_tu;\n"))
    return units


def uapi_flags():
    """`-isystem` for the kernel UAPI directories (linux-libc-dev) some headers include: $NIJI_UAPI (the tree
    `cargo xtask so` stages at target/niji/uapi) or, when unset, the build host's multiarch and plain include
    directories (their glibc headers stay out of reach: the units use -nostdinc and the libniji tree comes first)."""
    d = os.environ.get("NIJI_UAPI")
    if d:
        return ["-isystem", d]
    return ["-isystem", "/usr/include/x86_64-linux-gnu", "-isystem", "/usr/include"] if os.path.isdir("/usr/include/linux") else []


def kernel_dir(work):
    """The kernel's UAPI headers (linux-libc-dev; libniji ships none) for the units: a directory `work`/kernel-uapi of
    links to the build host's `linux`, `asm-generic` and `asm`, so the C library's own headers of the host stay out."""
    kern = os.path.join(work, "kernel-uapi")
    os.makedirs(kern, exist_ok=True)
    for d in ("linux", "asm-generic", "asm"):
        for base_dir in ("/usr/include", "/usr/include/x86_64-linux-gnu"):
            src = os.path.join(base_dir, d)
            if os.path.isdir(src) and not os.path.lexists(os.path.join(kern, d)):
                os.symlink(src, os.path.join(kern, d))
    return kern


def kernel_flags(work):
    """`-isystem` for the kernel UAPI headers as the units get them: $NIJI_UAPI when set, else `kernel_dir(work)`."""
    return uapi_flags() if os.environ.get("NIJI_UAPI") else ["-isystem", kernel_dir(work)]


def deprecation_flags(flags):
    """`-Wno-cpp` for flags (a list) that define _BSD_SOURCE or _SVID_SOURCE without _DEFAULT_SOURCE: <features.h>
    warns there with `#warning` that they are deprecated, as the reference's does (HEADERS-STAGE2-GAPS-M, #8815;
    s13.d/80 checks the warning itself). Any other flags keep every `#warning` an error."""
    names = {f[2:].split("=")[0] for f in flags if f.startswith("-D")}
    return ["-Wno-cpp"] if names & {"_BSD_SOURCE", "_SVID_SOURCE"} and "_DEFAULT_SOURCE" not in names else []


# P8 (plan/headers.md section 3): a libniji header and a kernel UAPI header that defines the same names (the `uapi` cell
# of its slice row). Both include orders must compile, as C and as C++, with and without _GNU_SOURCE; a pair whose
# kernel header is not installed is skipped.
P8_MODES = [("c", "-std=c17"), ("c", "-std=c17 -D_GNU_SOURCE"), ("c", "-std=gnu17"), ("c++", "-std=c++17 -D_GNU_SOURCE"),
            ("c++", "-std=gnu++17")]


def p8_pairs(slice_rows):
    """(libniji header, kernel header) for every `uapi` cell of the slice tables, in table order."""
    return [(r["header"], k) for r in slice_rows if r["uapi"] not in ("", "-") for k in r["uapi"].split(",")]


def reference_works(work):
    """Whether the system's own C library headers compile here (the reference of black-box probes)."""
    src = os.path.join(work, "ref.c")
    with open(src, "w") as f:
        f.write("#include <stdio.h>\n#include <sys/types.h>\nint niji_ref_tu;\n")
    return subprocess.run(["gcc", "-fsyntax-only", src], capture_output=True).returncode == 0


def stderr_head(r):
    """The first three lines of a compiler's diagnostics, joined, at most 400 characters (a FAIL line's tail)."""
    return " | ".join(r.stderr.strip().splitlines()[:3])[:400]


def compile_unit(src, text, cmd, check):
    """A unit's job: write `text` to `src`, run `cmd` and return `check(result)`, (failed, lines to print, result list
    line or None). Jobs run in any order and at the same time; the caller prints their results in the order of the
    jobs (`run_jobs`)."""
    with open(src, "w") as f:
        f.write(text)
    return check(subprocess.run(cmd, capture_output=True, text=True))


def run_jobs(jobs, n):
    """The results of `jobs` (each a function of no argument), in the order of `jobs`, run by `n` threads."""
    with concurrent.futures.ThreadPoolExecutor(max_workers=n) as ex:
        return list(ex.map(lambda job: job(), jobs))


def p8(inc, gccinc, work, pairs):
    """The jobs (`compile_unit`) of the P8 include-order units. The kernel's own headers conflict with a libc's for most
    of these pairs (only `linux/libc-compat.h`'s set has a protocol); a unit that does not compile with the reference
    system's headers either is printed as a NOTE and is not a failure (black-box parity, plan/headers.md 2.2)."""
    ref = reference_works(work)
    uapi = uapi_flags()
    dirs = [uapi[i + 1] for i in range(0, len(uapi), 2)]
    jobs = []
    for a, b in pairs:
        if not any(os.path.isfile(os.path.join(d, b)) for d in dirs):
            continue
        for lang, flags in P8_MODES:
            for order in ((a, b), (b, a)):
                src = os.path.join(work, f"p8-{len(jobs)}.{'cc' if lang == 'c++' else 'c'}")
                cc = "g++" if lang == "c++" else "gcc"
                cmd = [cc, *flags.split(), "-nostdinc", "-isystem", inc, "-isystem", gccinc, *uapi,
                       "-fsyntax-only", "-Wall", "-Wextra", "-Werror", src]  # a program's flags: no -Wsystem-headers (P5 has it)

                def check(r, src=src, cc=cc, flags=flags, order=order):
                    if r.returncode != 0 and ref:
                        rr = subprocess.run([cc, *flags.split(), "-fsyntax-only", "-Wall", "-Wextra", "-Werror", src], capture_output=True)
                        if rr.returncode != 0:
                            return False, [f"NOTE P8 {order[0]} then {order[1]} [{flags}]: the reference system does not compile it either"], None
                    if r.returncode != 0:
                        return True, [f"FAIL P8 {order[0]} then {order[1]} [{flags}]: rc {r.returncode}: {stderr_head(r)}"], None
                    return False, [], None
                text = "".join(f"#include <{h}>\n" for h in order) + "int niji_p8_tu;\n"
                jobs.append(lambda src=src, text=text, cmd=cmd, check=check: compile_unit(src, text, cmd, check))
    return jobs


# P5 under clang (HEADERS-GETTEXT-CLANG: postgresql-17 compiles its JIT code with clang, which has none of the _FloatN
# keywords but _Float16): (title, language, flags), C and C++, a strict and a GNU mode of each, and strict C with
# _GNU_SOURCE (the configuration of that package's failure).
CLANG_CONFIGS = [("clang-c17", "c", "-std=c17"), ("clang-gnu2x", "c", "-std=gnu2x"),
                 ("clang-c17-gnu", "c", "-std=c17 -D_GNU_SOURCE"), ("clang-c++17", "c++", "-std=c++17"),
                 ("clang-gnu++20", "c++", "-std=gnu++20")]


def clang_compilers():
    """(clang, clang++): `NIJI_CLANG` (a C compiler path; its `++` twin beside it), else clang-19 or clang on PATH."""
    import shutil
    env = os.environ.get("NIJI_CLANG")
    for cc in ([env] if env else ["clang-19", "clang"]):
        path = shutil.which(cc)
        if path:
            cxx = shutil.which(cc.replace("clang", "clang++", 1))
            if cxx:
                return path, cxx
    return None


def clang_p5(inc, kern, work, headers, only):
    """P5 with clang: each header alone and twice, in each CLANG_CONFIGS mode, `-Wall -Wextra -Werror`. The search
    order is the compiler driver's own: clang's resource directory (its <stddef.h>, <float.h>, <tgmath.h>, ...) before
    the C library's. Skipped, with the reason printed, where no clang is installed. Returns (lines to print before the
    units' results, the units' jobs (`compile_unit`))."""
    cc = clang_compilers()
    if not cc:
        return ["header_check: clang P5 skipped: no clang-19 or clang (and its clang++) on PATH, NIJI_CLANG unset"], []
    res = subprocess.run([cc[0], "-print-resource-dir"], capture_output=True, text=True, check=True).stdout.strip()
    jobs = []
    for cid, lang, flags in CLANG_CONFIGS:
        units = [(f"P5 {h} {cid}", f"#include <{h}>\n#include <{h}>\nint niji_check_tu;\n") for h in headers]
        if only:
            units = [u for u in units if only.search(u[0])]
        for i, (what, text) in enumerate(units):
            src = os.path.join(work, f"{cid}-{i}.{'cc' if lang == 'c++' else 'c'}")
            cmd = [cc[1] if lang == "c++" else cc[0], *flags.split(), "-nostdinc", "-isystem", os.path.join(res, "include"),
                   "-isystem", inc, *(uapi_flags() if os.environ.get("NIJI_UAPI") else ["-isystem", kern]),
                   "-fsyntax-only", "-Wall", "-Wextra", "-Werror", src]

            def check(r, what=what):
                return (True, [f"FAIL {what}: rc {r.returncode}: {stderr_head(r)}"], None) if r.returncode != 0 else (False, [], None)
            jobs.append(lambda src=src, text=text, cmd=cmd, check=check: compile_unit(src, text, cmd, check))
    return [], jobs


def cpu_budget():
    """The CPUs this process may use: its affinity mask (a gate slot pins its job to its CPUs), lowered to the CPU
    quota (cgroup v2 `cpu.max`, rounded up) of its cgroup and of every cgroup above it; at least 1."""
    n = len(os.sched_getaffinity(0))
    try:
        with open("/proc/self/cgroup") as f:
            rel = next((line.split(":", 2)[2].strip() for line in f if line.startswith("0::")), None)
    except OSError:
        rel = None
    while rel is not None:
        try:
            with open(os.path.join("/sys/fs/cgroup", rel.lstrip("/"), "cpu.max")) as f:
                quota, period = f.read().split()[:2]
            if quota != "max":
                n = min(n, -(-int(quota) // int(period)))
        except (OSError, ValueError):
            pass
        if rel in ("", "/"):
            break
        rel = os.path.dirname(rel)
    return max(1, n)


def limit_compilers(n):
    """At most `n` `subprocess.run` calls at a time in this process, its threads and the processes it forks (the slice
    modules' `problems` and their own thread pools included): a token pipe holding one byte per free slot; a call takes
    a byte before it starts its command and gives it back when the command has ended."""
    r, w = os.pipe()
    os.write(w, b"+" * n)
    run = subprocess.run

    def limited(*args, **kwargs):
        os.read(r, 1)
        try:
            return run(*args, **kwargs)
        finally:
            os.write(w, b"+")

    subprocess.run = limited


def shard_pick(keys, shard):
    """The positions in `keys` (integers of at least 0) that part shard[0] of shard[1] runs: those whose key is
    shard[0] modulo shard[1], so the N parts take each position once. A unit's key is its position in a whole run's
    order (the K-th of every N); a slice module's is its `problems_part` or else its position among them."""
    return [i for i, k in enumerate(keys) if k % shard[1] == shard[0]]


def problem_modules(mods, only, shard):
    """(whole, part): the slice modules (name, module) with `problems` (under --only, whose `problems_title` it
    matches) in module order, and those of them part shard[0] of shard[1] runs. A module that names `problems_part`
    runs in that part (modulo N) whatever modules are added or reordered, so a decision record can name the test that
    runs its check; the others go round by position, which keeps the heavy ones apart."""
    whole = [(n, m) for n, m in mods if hasattr(m, "problems") and not (only and not (getattr(m, "problems_title", "") and only.search(m.problems_title)))]
    return whole, [whole[i] for i in shard_pick([getattr(m, "problems_part", i) for i, (_, m) in enumerate(whole)], shard)]


def run_part(every, shard, run):
    """Part shard[0] of shard[1] of the units `every`: `run` (a list of units to their results, in order) over the
    units `shard_pick` gives it. Returns len(every) entries: each of its units' result at the unit's position, None for
    the other parts' units."""
    picked = shard_pick(range(len(every)), shard)
    got = run([every[i] for i in picked])
    if len(got) != len(picked):
        raise RuntimeError(f"part {shard[0]}/{shard[1]}: {len(got)} results for {len(picked)} units")
    results = [None] * len(every)
    for i, r in zip(picked, got):
        results[i] = r
    return results


def shard_self_test(n, mods):
    """--shard-self-test N (no compiler runs): `run_part` and `problem_modules` cut a run into N parts that take each
    unit and each slice module's problems exactly once, each unit's result at its own position, and a module that
    names `problems_part` runs in that part whatever the other modules (the list reversed, or without its first other
    module). Prints each module's part and returns the exit status."""
    fails = []
    for size in range(3 * n + 2):
        seen = [0] * size
        for k in range(n):
            for i, r in enumerate(run_part(list(range(size)), (k, n), lambda xs: [x * 10 for x in xs])):
                if r is not None:
                    seen[i] += 1
                    if r != i * 10:
                        fails.append(f"{size} units, part {k}: the result at position {i} is unit {r // 10}'s")
        if seen != [1] * size:
            fails.append(f"{size} units: how many parts ran each unit: {seen}")
    whole = problem_modules(mods, None, (0, 1))[0]
    part = {}
    for k in range(n):
        for name, _ in problem_modules(mods, None, (k, n))[1]:
            if name in part:
                fails.append(f"module {name}: in parts {part[name]} and {k}")
            part[name] = k
    fails += [f"module {name}: in no part" for name, _ in whole if name not in part]
    pinned = {name: m.problems_part % n for name, m in whole if hasattr(m, "problems_part")}
    fails += [f"module {name}: part {part.get(name)}, not its problems_part {k}" for name, k in pinned.items() if part.get(name) != k]
    first_other = next((i for i, (name, _) in enumerate(whole) if name not in pinned), 0)
    for others in (whole[::-1], whole[:first_other] + whole[first_other + 1:]):
        for k in range(n):
            fails += [f"module {name}: part {k} with other modules, {pinned[name]} with all" for name, _ in problem_modules(others, None, (k, n))[1] if name in pinned and pinned[name] != k]
    print("header_check: modules' problems by part: " + ", ".join(f"{name} {part.get(name)}" for name, _ in whole))
    for f in fails:
        print(f"FAIL shard: {f}")
    print(f"header_check: {len(fails)} failed of the shard self-test in {n} parts")
    return 1 if fails else 0


def fork_problems(mods, ctx, work):
    """Start the `problems(ctx)` of each slice module (name, module) of `mods` in a child process of its own, its
    standard output in a file. Call it before this process starts a thread. Returns (module name, pid, output file) in
    the order of `mods`; `join_problems` reads them."""
    out_dir = os.path.join(work, "problems")
    os.makedirs(out_dir, exist_ok=True)
    sys.stdout.flush()
    sys.stderr.flush()
    runs = []
    for name, mod in mods:
        out = os.path.join(out_dir, f"{len(runs)}.out")
        pid = os.fork()
        if pid == 0:
            try:
                fd = os.open(out, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o644)
                os.dup2(fd, 1)
                os.close(fd)
                result = ("ok", list(mod.problems(ctx)))
            except BaseException:  # noqa: B036 (the parent reports it as the serial run would have raised it)
                result = ("raised", traceback.format_exc())
            try:
                sys.stdout.flush()
                with open(out + ".result", "wb") as f:
                    pickle.dump(result, f)
                unit_cache.flush()
            finally:
                os._exit(0)
        runs.append((name, pid, out))
    return runs


def join_problems(runs):
    """Wait for every `fork_problems` child, then print each one's output and return the problems of all, in module
    order (a serial run's), how many modules' runs found none and each module's FAIL count (name, count; the modules
    that found some, in module order). A module whose `problems` raised, or whose process died, ends the run with its
    traceback."""
    status = {pid: os.waitpid(pid, 0)[1] for _, pid, _ in runs}
    problems, clean, counts = [], 0, []
    for name, pid, out in runs:
        with open(out) as f:
            sys.stdout.write(f.read())
        try:
            with open(out + ".result", "rb") as f:
                kind, value = pickle.load(f)
        except (OSError, EOFError, pickle.UnpicklingError):
            kind, value = "raised", f"process ended with wait status {status[pid]} and no result\n"
        if kind != "ok":
            sys.stdout.flush()
            sys.stderr.write(value)
            sys.exit(f"header_check: the problems of {name} raised")
        problems += value
        clean += not value
        if value:
            counts.append((name, len(value)))
    return problems, clean, counts


def rows(rel):
    out, head = [], None
    with open(os.path.join(ROOT, rel)) as f:
        for line in f:
            if line.startswith("#") or not line.strip():
                continue
            cells = line.rstrip("\n").split("\t")
            if head is None:
                head = cells
            else:
                out.append(dict(zip(head, cells)))
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--work", default="")
    ap.add_argument("--include", default=os.path.join(ROOT, "libc-include"))
    # A plant's command (docs/plants.md, 600 s per command): only the units whose title (`P9 sys/un.h after`, `P1
    # langinfo.h _NL_ITEM forms`, ...) matches; the slice modules' problems, their reports and P8 are not run. A
    # pattern that selects no unit is a failure, never a vacuous pass.
    ap.add_argument("--only", default="", metavar="REGEX")
    # The result list (HEADERS-FRAGMENTS): one line per configuration unit, `config  index  title  text-sha1  ok|FAIL`,
    # so a restructuring of the checks can show that it ran the same units with the same results (diff two lists).
    ap.add_argument("--list", default="", metavar="FILE")
    # Compilers at a time (module docstring); 0, the default, and anything above it: the CPUs this process may use.
    ap.add_argument("--jobs", type=int, default=0, metavar="N")
    # Every compiler runs (spec/tools/unit_cache.py: a gcc/g++ -fsyntax-only run whose inputs are unchanged since a
    # stored run gives that run's result; also off with NIJI_HEADER_CHECK_CACHE=0 and under NIJI_TRAIN=1).
    ap.add_argument("--no-cache", action="store_true")
    # Part K of N (0 <= K < N): the units and slice modules' problems `shard_pick` gives it; the slice table's own
    # problems in part 0. The N parts of a run check what the whole run checks (`--shard-self-test N`).
    ap.add_argument("--shard", default="0/1", metavar="K/N")
    ap.add_argument("--shard-self-test", type=int, default=0, metavar="N")
    args = ap.parse_args()
    try:
        shard = tuple(int(x) for x in args.shard.split("/"))
        assert len(shard) == 2 and 0 <= shard[0] < shard[1]
    except (ValueError, AssertionError):
        ap.error(f"--shard {args.shard}: not K/N with 0 <= K < N")
    if args.shard_self_test:
        return shard_self_test(args.shard_self_test, slice_checks())
    budget = cpu_budget()
    njobs = min(args.jobs, budget) if args.jobs > 0 else budget
    limit_compilers(njobs)
    if not args.no_cache:
        unit_cache.install(ROOT)  # in front of the limit: a stored result takes no compiler slot
    listing = open(args.list, "w") if args.list else None
    only = re.compile(args.only) if args.only else None
    inc = os.path.abspath(args.include)
    if not os.path.isfile(os.path.join(inc, "features.h")):
        sys.exit(f"header_check: no features.h under {inc}")
    work = args.work or tempfile.mkdtemp(prefix="header_check.")
    os.makedirs(work, exist_ok=True)
    cfgs = rows("spec/abi/ftm-configs.tsv")
    levels = {r["id"]: r for r in rows("headers/levels.tsv")}
    srows, problems = slice_rows()
    if shard[0] != 0:
        problems = []
    layouts = {}
    for r in rows("spec/abi/layouts.tsv"):
        if not r["member"]:
            layouts[r["type"]] = r
    # What a slice's own checks (header_checks/<slice>.py) read: the tables, loaded once.
    ctx = types.SimpleNamespace(
        root=ROOT, hp=hp, rows=rows, cfgs=cfgs, ids=[c["id"] for c in cfgs], slice_rows=srows,
        vis=rows("spec/abi/visibility.tsv"), macros={r["name"]: r for r in rows("spec/abi/macros.tsv")},
        header_values={(r["header"], r["name"]): r for r in rows("spec/abi/macro-values.tsv")},
        nested_tags={r["tag"]: r["outer"] for r in rows("headers/nested-tags.tsv")},
        typedefs={r["name"]: r for r in rows("spec/abi/typedefs.tsv") if r["kind"] == "typedef"}, layouts=layouts)
    gccinc = subprocess.run(["gcc", "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
    # The tree and work directory of this run, for a module that compiles units of its own (header_checks/form.py).
    ctx.inc, ctx.work = inc, work
    ctx.exact = lambda header, names, types=None: exact_units(ctx, header, names, types)
    ctx.expand = lambda configs: expand(configs, ctx.ids)
    mods = slice_checks()
    # A slice check module may name `p1_skip` ((header, name) rows its P1 units leave out) and `must_fail` (headers
    # shipped to fail in every configuration: no P5 TU, and the module's own unit asserts the failure).
    ctx.p1_skip = {x for _, mod in mods for x in getattr(mod, "p1_skip", ())}
    must_fail = {x for _, mod in mods for x in getattr(mod, "must_fail", ())}
    ctx.must_fail = must_fail
    p1s = p1_units(ctx)
    for cid, us in compiler_order_units(ctx).items():
        p1s.setdefault(cid, []).extend(us)
    for cid, us in guard_units(ctx).items():
        p1s.setdefault(cid, []).extend(us)
    for name, mod in mods:
        for cid, what, body in getattr(mod, "units", lambda _ctx: [])(ctx):
            p1s.setdefault(cid, []).append((what, body))
    kern = kernel_dir(work)  # before the modules' processes, which may make the same links
    # Under --only, a module's problems run when the regex matches its `problems_title` (a plant's command). Forked
    # before any thread starts; they run while this process runs the units.
    chosen, mine = problem_modules(mods, only, shard)
    runs = fork_problems(mine, ctx, work)
    jobs = []
    for c in cfgs:
        cxx = c["language"] == "c++"
        ext = "cc" if cxx else "c"
        base = ["g++" if cxx else "gcc", *c["flags"].split(), "-nostdinc", "-isystem", inc,
                "-isystem", gccinc, *(uapi_flags() if os.environ.get("NIJI_UAPI") else ["-isystem", kern]),
                "-fsyntax-only", "-Wall", "-Wextra", "-Wsystem-headers", "-Werror", *deprecation_flags(c["flags"].split())]
        lv = levels[c["id"]]
        rejected = lv["reject"] == "1"
        units = [("levels", "#include <features.h>\n" + "".join(
            f"#if __NIJI_{mac} != {lv[col]}\n#error \"__NIJI_{mac} is not {lv[col]}\"\n#endif\n" for col, mac in COLS))]
        if not rejected:
            units += [(f"P5 {r['header']}", f"#include <{r['header']}>\n#include <{r['header']}>\nint niji_check_tu;\n") for r in srows if r["header"] not in must_fail]
            units += p1s.get(c["id"], [])
        if only:
            units = [u for u in units if only.search(u[0])]
        for i, (what, text) in enumerate(units):
            src = os.path.join(work, f"{c['id']}-{i}.{ext}")

            def check(r, cid=c["id"], i=i, what=what, text=text, rejected=rejected):
                if what.endswith(" must fail"):
                    # libniji's own header: the failure must be its #error, not a missing file or a syntax slip.
                    ok = r.returncode != 0 and "is not provided" in r.stderr
                else:
                    ok = (r.returncode != 0) if (rejected and what == "levels") else (r.returncode == 0)
                listed = f"{cid}\t{i}\t{what}\t{hashlib.sha1(text.encode()).hexdigest()}\t{'ok' if ok else 'FAIL'}\n"
                return not ok, ([] if ok else [f"FAIL {what} {cid}: rc {r.returncode}: {stderr_head(r)}"]), listed
            jobs.append(lambda src=src, text=text, cmd=base + [src], check=check: compile_unit(src, text, cmd, check))
    clang_lines, clang_jobs = clang_p5(inc, kern, work, [r["header"] for r in srows if r["header"] not in must_fail], only)
    p8_jobs = [] if only else p8(inc, gccinc, work, p8_pairs(srows))
    try:
        every = jobs + clang_jobs + p8_jobs
        results = run_part(every, shard, lambda part: run_jobs(part, njobs))
    except BaseException:
        for _, pid, _ in runs:
            os.waitpid(pid, 0)
        raise
    # FAIL lines per check, in a serial run's order, printed on one `header_check:` line before the total: a log cut
    # to its first FAIL lines (or its last lines) still names every check that failed.
    by_check = {"slices": len(problems)} if problems else {}
    found, clean, counts = join_problems(runs)
    by_check.update(counts)
    problems += found
    # Printed in a serial run's order: the problems, the units, clang P5, P8. Each FAIL line of a problems run is a
    # failed unit; a module whose problems ran and found none is one passed unit (so `--only form` selects the form
    # probe's run, HEADERS-FORMS-FOLLOWUPS-2).
    fails, total = len(problems), len(problems) + clean
    for p in problems:
        print(f"FAIL {p}")
    for before, segment in (([], results[:len(jobs)]), (clang_lines, results[len(jobs):])):
        for line in before:
            print(line)
        for failed, lines, listed in (r for r in segment if r is not None):
            for line in lines:
                print(line)
            if failed:
                tok = next((ln.split()[1] for ln in lines if ln.startswith("FAIL ") and len(ln.split()) > 1), "unit")
                by_check[tok] = by_check.get(tok, 0) + 1
            if listing and listed is not None:
                listing.write(listed)
            fails, total = fails + failed, total + 1
    if only and not every and not chosen:  # the whole run's selection: a part of it may be empty
        print(f"FAIL --only {args.only}: no unit selected")
        fails = 1
        by_check["--only"] = 1
    if listing:
        listing.close()
    summary = unit_cache.finish()
    if summary:
        print(f"header_check: {summary}", file=sys.stderr)
    if by_check:
        print("header_check: FAIL by check: " + ", ".join(f"{k} {n}" for k, n in by_check.items()))
    print(f"header_check: {fails} failed of {total}")
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
