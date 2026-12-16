#!/usr/bin/env python3
"""DATA-MODEL (HEADERS-M32-DATA-MODEL, D-X.290): under -m32 (ILP32) the headers describe one data model, the
compiler's, and on x86-64 (LP64) the same one as before. Each rule below runs in both models with gcc, g++, clang and
clang++ (`-Wall -Wextra -Wsystem-headers -Werror`, `-D_GNU_SOURCE`):

* twins   every public typedef has the size of its `__` twin (`off64_t`/`__off64_t`, `quad_t`/`__quad_t`,
          `u_int64_t`/`__uint64_t`, ...; spec/abi/typedefs.tsv), the 64-bit file types are 8 bytes, and `__WORDSIZE`
          is the width of `long` and of a pointer. No spec clause for the twins (a libc convention); C11 7.20.1.3
          for int_fast64_t.
* limits  every <stdint.h> and <limits.h> limit is its type's limit, has its type's promoted type (C11 7.20.2,
          5.2.4.2.1), is usable in `#if`, and equals the compiler's macro where one exists (`SIZE_MAX == __SIZE_MAX__`,
          ...); the C2x widths are the type's width, under -m32 also without the compiler's `*_WIDTH__` macros (as
          a compiler older than them); `INTn_C` has the promoted type of `int_leastn_t` (C11 7.20.4).
* formats every `PRI*`/`SCN*` macro of <inttypes.h> is the conversion of its type under `-Wformat` (C11 7.8.1).
* models  every spec/abi/macro-models.tsv row (D-X.290), C only: a `long` row has its type and its x86-64 value
          moved to the word (LONG_MIN, LONG_MAX, ULONG_MAX or the sign-extended 32-bit mask); a `64` row keeps its
          64-bit value and is 8 bytes (LSMT_ROOT fills a `__u64`); every row has the size of its `type`. The same
          holds for the header's own definition for the model, which a kernel header defining the macro first
          (<linux/mount.h>'s LSMT_ROOT) hides. C11 6.4.4.1, 5.2.4.2.1; kernel UAPI.
* alone   every installed header (the slice tables less the ones shipped to fail) compiles alone under -m32 (x86-64:
          P5 already).

-m32 is skipped, with the reason printed, where `gcc -m32` cannot compile (gcc-multilib not installed);
the clang units where no clang is installed.
"""
import concurrent.futures
import os
import re
import subprocess

from header_check import clang_compilers, kernel_dir

problems_title = "data model: one consistent data model under -m32 and x86-64"
FLAGS = ["-D_GNU_SOURCE", "-Wall", "-Wextra", "-Wsystem-headers", "-Werror", "-fsyntax-only", "-nostdinc"]
FILE64 = ["off64_t", "ino64_t", "blkcnt64_t", "fsblkcnt64_t", "fsfilcnt64_t", "rlim64_t", "loff_t", "__off64_t", "__ino64_t"]
# (limit prefix, type) of C11 7.20.2 and 5.2.4.2.1 and POSIX's SSIZE_MAX.
LIMITS = [(f"{u.upper()}INT{k}{n}", f"{u}int{k.lower()}{n}_t") for u in ("", "u") for k in ("", "_LEAST", "_FAST")
          for n in (8, 16, 32, 64)] + [
    ("INTPTR", "intptr_t"), ("UINTPTR", "uintptr_t"), ("INTMAX", "intmax_t"), ("UINTMAX", "uintmax_t"), ("PTRDIFF", "ptrdiff_t"),
    ("SIZE", "size_t"), ("WCHAR", "wchar_t"), ("WINT", "wint_t"), ("SIG_ATOMIC", "sig_atomic_t"), ("LONG", "long"),
    ("ULONG", "unsigned long"), ("SSIZE", "ssize_t")]
COMPILER = {"SIZE_MAX": "__SIZE_MAX__", "INTPTR_MAX": "__INTPTR_MAX__", "UINTPTR_MAX": "__UINTPTR_MAX__", "INTMAX_MAX": "__INTMAX_MAX__",
            "UINTMAX_MAX": "__UINTMAX_MAX__", "PTRDIFF_MAX": "__PTRDIFF_MAX__", "INT64_MAX": "__INT64_MAX__", "UINT64_MAX": "__UINT64_MAX__",
            "LONG_MAX": "__LONG_MAX__", "WCHAR_MAX": "__WCHAR_MAX__", "WINT_MAX": "__WINT_MAX__", "SSIZE_MAX": "__PTRDIFF_MAX__"}
# Headers that i386 rejects on purpose (D-X.290): link.h's x86-64 audit types (La_x86_64_regs) hold `__int128`.
I386_REJECTS = {"link.h"}
NO_WIDTH_MACROS = [f"-U__{t}_WIDTH__" for t in ("LONG", "INTPTR", "PTRDIFF", "SIZE")]
FORMAT = re.compile(r"^#\s*define ((PRI|SCN)([diouxX])(8|16|32|64|LEAST\d+|FAST\d+|MAX|PTR)) ", re.M)


def twins(root):
    """[(public, __twin, public's header, twin's header)] of spec/abi/typedefs.tsv's scalar typedefs."""
    rows = {}
    with open(os.path.join(root, "spec/abi/typedefs.tsv")) as f:
        for line in f.read().splitlines()[1:]:
            c = line.split("\t")
            if c[0] == "typedef" and re.fullmatch(r"[a-z ]+", c[5] or "-"):
                rows.setdefault(c[1], c[2])
    out = []
    for n in sorted(rows):
        for t in ("__" + n, "__" + re.sub(r"^u_int(\d+_t)$", r"uint\1", n)):
            if not n.startswith("_") and t in rows:
                out.append((n, t, rows[n], rows[t]))
                break
    return out


def limit_lines(cxx):
    sa = "static_assert" if cxx else "_Static_assert"
    same = (lambda a, b: f"static_assert(__is_same(decltype({a}), decltype({b})), \"{a}: type\");") if cxx else \
        (lambda a, b: f"_Static_assert(__builtin_types_compatible_p(__typeof__({a}), __typeof__({b})), \"{a}: type\");")
    out = []
    for p, t in LIMITS:
        signed = f"(({t}) -1 < ({t}) 1)"
        mx = f"{p}_MAX"
        out += [f"#if ({mx}) != ({mx})", "#error", "#endif", same(mx, f"+({t}) 0"),
                f"{sa}({mx} == ({t}) (~0ULL >> (64 - sizeof ({t}) * 8 + {signed})), \"{mx}: value\");"]
        if cxx and p == "WCHAR":
            out.pop(-2)  # C++: wchar_t is a keyword, its promoted type is not the C one
        if not p.startswith("U"):
            mn = f"{p}_MIN"
            if p in ("SIZE", "SSIZE"):
                continue
            out += [f"#if ({mn}) != ({mn})", "#error", "#endif", *([] if cxx and p == "WCHAR" else [same(mn, f"+({t}) 0")]),
                    f"{sa}({mn} == ({signed} ? -{mx} - 1 : 0), \"{mn}: value\");"]
    for k, v in COMPILER.items():
        out += [f"#if {k} != {v}", f"#error {k} is not {v}", "#endif"]
    for n in ("8", "16", "32", "64", "MAX"):
        lt = "intmax_t" if n == "MAX" else f"int_least{n}_t"
        out += [same(f"INT{n}_C(1)", f"+({lt}) 0"), same(f"UINT{n}_C(1)", f"+(u{lt}) 0")]
    out += ["#if __WORDSIZE != __LONG_WIDTH__ || __WORDSIZE != __INTPTR_WIDTH__", "#error __WORDSIZE", "#endif"]
    return out


def width_lines(limits_h):
    """The C2x widths (C only); the <limits.h> ones where `limits_h` (clang's own <limits.h> comes first for clang)."""
    sa = "_Static_assert"
    return [f"{sa}({p}_WIDTH == sizeof ({t}) * 8, \"{p}_WIDTH\");" for p, t in LIMITS if p not in ("LONG", "ULONG", "SSIZE")] + \
        [f"{sa}(LONG_WIDTH == sizeof (long) * 8 && ULONG_WIDTH == LONG_WIDTH && LONG_BIT == LONG_WIDTH, \"LONG_WIDTH\");"][:int(limits_h)]


def model_units(root, inc, ilp32):
    """[(header, C text)] asserting each macro-models.tsv row's ILP32-or-LP64 value, type and size: the macro the
    header exposes, and the header's own definition for the model (a kernel header may define the macro first)."""
    def rows(rel):
        with open(os.path.join(root, rel)) as f:
            lines = [ln for ln in f.read().splitlines() if ln and not ln.startswith("#")]
        return [dict(zip(lines[0].split("\t"), ln.split("\t"))) for ln in lines[1:]]
    macros = {r["name"]: r for r in rows("spec/abi/macros.tsv")}
    texts = []
    for d, _, files in os.walk(inc):
        for fn in sorted(files):
            with open(os.path.join(d, fn), errors="replace") as f:
                texts.append(f.read())
    by_header = {}
    for r in rows("spec/abi/macro-models.tsv"):
        n, m = r["name"], macros[r["name"]]
        ty, v = m["type"], int(m["value"])
        split = re.compile(rf"^#\s*if defined __ILP32__\n#\s*define {n} (.+)\n#\s*else\n#\s*define {n} (.+)$", re.M)
        own = [g.group(1 if ilp32 else 2) for t in texts for g in split.finditer(t)]
        lines = [f"#error \"{n}: {len(own)} ILP32/LP64 definitions in the headers, not 1\""] if len(own) != 1 else []
        for e, what in [(n, n)] + [(f"({x})", f"{n}'s own definition") for x in own[:1]]:
            lines.append(f"_Static_assert(sizeof ({e}) == sizeof ({r['type']}), \"{what}: the size of {r['type']}\");")
            if r["width"] == "64":
                lines.append(f"_Static_assert({e} == {v % 2**64}ULL && sizeof ({e}) == 8, \"{what}: 64 bits\");")
            else:
                want = {2**63 - 1: "__LONG_MAX__", -2**63: "(-__LONG_MAX__ - 1L)",
                        2**64 - 1: "(__LONG_MAX__ * 2UL + 1UL)"}.get(v, f"(({ty}) {v % 2**64}ULL)")
                lines += [f"_Static_assert({e} == {want}, \"{what}: the word's value\");",
                          f"_Static_assert(({r['type']}) {e} == {e}, \"{what}: unchanged as {r['type']}\");",
                          f"_Static_assert(__builtin_types_compatible_p(__typeof__({e}), {ty}), \"{what}: type\");"]
        by_header.setdefault(m["header"], []).extend(lines)
    pre = "#include <stdint.h>\n#include <sys/types.h>\n"
    return [(h, pre + f"#include <{h}>\n" + "\n".join(t) + "\n") for h, t in sorted(by_header.items())]


def format_lines(inc):
    with open(os.path.join(inc, "inttypes.h")) as f:
        names = sorted({m.group(1, 2, 3, 4) for m in FORMAT.finditer(f.read())})
    out = ["void niji_formats (void);", "void niji_formats (void) {"]
    for name, kind, c, w in names:
        bits = w.lstrip("LEASTFA")
        t = {"MAX": "intmax_t", "PTR": "intptr_t"}.get(w) or (f"int_{w[:-len(bits)].lower()}{bits}_t" if w != bits else f"int{w}_t")
        t = ("u" if c in "ouxX" else "") + t
        out.append(f"  {{ {t} v = 0; printf (\"%\" {name}, v); }}" if kind == "PRI" else f"  {{ {t} v; scanf (\"%\" {name}, &v); }}")
    return out + ["}"]


def problems(ctx):
    gccinc = subprocess.run(["gcc", "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
    kern = kernel_dir(ctx.work)
    cl = clang_compilers()
    compilers = [("gcc", "c", ["-isystem", gccinc]), ("g++", "c++", ["-isystem", gccinc])]
    if cl:
        res = subprocess.run([cl[0], "-print-resource-dir"], capture_output=True, text=True, check=True).stdout.strip()
        compilers += [(cl[0], "c", ["-isystem", os.path.join(res, "include")]), (cl[1], "c++", ["-isystem", os.path.join(res, "include")])]
    else:
        print("NOTE data model: clang units skipped: no clang-19 or clang (and its clang++) on PATH")

    def run(cc, lang, inc_flags, model, text, std=()):
        # clang: P5's warnings (header_check.clang_p5), not -Wsystem-headers, which reports clang's own headers.
        flags = [f for f in FLAGS if f != "-Wsystem-headers"] if "clang" in os.path.basename(cc) else FLAGS
        r = subprocess.run([cc, *model, *std, *flags, *inc_flags, "-isystem", ctx.inc, "-isystem", kern, "-x", lang, "-"],
                           input=text, capture_output=True, text=True)
        return None if r.returncode == 0 else next((ln for ln in r.stderr.splitlines() if "error" in ln), f"rc {r.returncode}")

    models = [("amd64", [])]
    if run("gcc", "c", ["-isystem", gccinc], ["-m32"], "int niji_m32_probe;\n") is None:
        models.append(("m32", ["-m32"]))
    else:
        print("NOTE data model: m32 skipped: gcc -m32 cannot compile here (gcc-multilib not installed)")
    pairs = twins(ctx.root)
    heads = "".join(f"#include <{h}>\n" for h in ("stddef.h", "stdint.h", "inttypes.h", "limits.h", "stdio.h", "sys/types.h",
                                                   "sys/resource.h", "fcntl.h", "elf.h", "wchar.h", "signal.h"))
    jobs = []
    for mname, model in models:
        for cc, lang, incf in compilers:
            cxx = lang == "c++"
            sa = "static_assert" if cxx else "_Static_assert"
            tw = [f"{sa}(sizeof ({a}) == sizeof ({b}), \"{a} is the size of {b}\");" for a, b, _, _ in pairs]
            tw += [f"{sa}(sizeof ({t}) == 8, \"{t} is 8 bytes\");" for t in FILE64]
            twin_heads = heads + "".join(f"#include <{h}>\n" for h in sorted({h for p in pairs for h in p[2:]}))
            units = [("twins", twin_heads + "\n".join(tw) + "\n", ()), ("limits", heads + "\n".join(limit_lines(cxx)) + "\n", ()),
                     ("widths", (heads if "clang" not in cc else heads.replace("#include <limits.h>\n", "")) + "\n".join(width_lines("clang" not in cc)) + "\n", ("-std=gnu2x" if not cxx else "-std=gnu++20",)),
                     ("formats", heads + "\n".join(format_lines(ctx.inc)) + "\n", ())]
            if not cxx:
                units += [(f"models {h}", text, ()) for h, text in model_units(ctx.root, ctx.inc, mname == "m32")]
            if mname == "m32":
                units += [(f"alone {r['header']}", f"#include <{r['header']}>\nint niji_check_tu;\n", ()) for r in ctx.slice_rows
                          if r["header"] not in ctx.must_fail and r["header"] not in I386_REJECTS]
            for what, text, std in units:
                if cxx and what == "widths":
                    continue  # the C2x width macros are C's (C23 7.22.2); C++ has numeric_limits
                if what == "widths" and mname == "m32":
                    # Without the compiler's width macros its own <limits.h> LONG_WIDTH is undefined: libniji's LONG_BIT.
                    old = text.replace(width_lines(True)[-1], "_Static_assert(LONG_BIT == sizeof (long) * 8, \"LONG_BIT\");")
                    jobs.append((f"data model {mname} {os.path.basename(cc)} widths-old", cc, lang, incf, model, old,
                                 (*std, *NO_WIDTH_MACROS)))
                jobs.append((f"data model {mname} {os.path.basename(cc)} {what}", cc, lang, incf, model, text, std))
    with concurrent.futures.ThreadPoolExecutor(max_workers=max(1, len(os.sched_getaffinity(0)))) as ex:
        errs = list(ex.map(lambda j: run(*j[1:]), jobs))
    return [f"{j[0]}: {e}" for j, e in zip(jobs, errs) if e]
