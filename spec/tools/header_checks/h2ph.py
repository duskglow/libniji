#!/usr/bin/env python3
"""H2PH (HEADERS-H2PH-TRANSLATABLE, libniji#31): perl's h2ph translates every installed libniji header into a .ph
file that perl compiles.

No spec clause: the requirement is a consumer's. Debian's perl package runs h2ph over the C library's headers and
fails its build when a .ph file does not compile; Perl's own `require 'sys/socket.ph'` and the like load them. h2ph
(perl's h2ph(1)) turns each preprocessor line into Perl: an `#if` expression becomes a Perl expression, so a
construct it cannot translate (a `__has_include` operand in angle brackets) leaves a file that does not compile.

The check runs `h2ph -d <work>/h2ph -r -l .` in the tree under check (every header, recursively, the tree's
symbolic links kept as links), then `perl -c` on each .ph file it wrote. A FAIL names:

* each header h2ph wrote no .ph file for, and an h2ph that exits with an error;
* each .ph file `perl -c` rejects, with perl's first message;
* (HEADERS-H2PH-CONSTANTS) each integer constant a C program has from a header that the header's .ph file lacks or
  gives another value ([`values`]; self-checking: the C compiler's values are the reference).

Every header is covered, not only those of the slice tables: a header added later is checked without a list to
update. Skipped, with the reason printed, where perl or h2ph is not on PATH (`NIJI_H2PH` names another h2ph).
Loaded by spec/tools/header_check.py, which lists this directory; standalone: `python3 spec/tools/header_checks/h2ph.py
[--include DIR]`.
"""
import concurrent.futures
import os
import re
import shutil
import subprocess
import sys

problems_title = "h2ph perl -c"


def headers(inc):
    """The headers of the tree under check (relative paths), symbolic links to files included."""
    out = []
    for d, _, files in os.walk(inc):
        out += [os.path.relpath(os.path.join(d, f), inc) for f in files if f.endswith(".h")]
    return sorted(out)


def run(inc, work, jobs):
    """FAIL lines (without the FAIL prefix) for the tree `inc`, or a printed NOTE and none where a tool is missing."""
    h2ph = os.environ.get("NIJI_H2PH") or shutil.which("h2ph")
    perl = shutil.which("perl")
    if not h2ph or not perl:
        print(f"NOTE h2ph: skipped: {'perl' if not perl else 'h2ph'} is not on PATH (NIJI_H2PH unset)")
        return []
    out = os.path.join(work, "h2ph")
    shutil.rmtree(out, ignore_errors=True)
    os.makedirs(out)
    r = subprocess.run([h2ph, "-d", out, "-r", "-l", "."], cwd=inc, capture_output=True, text=True)
    fails = []
    if r.returncode != 0:
        last = ((r.stderr or r.stdout).strip().splitlines() or [""])[-1]
        fails.append(f"h2ph: exit {r.returncode}: {last}")
    phs = []
    for h in headers(inc):
        ph = os.path.join(out, h[:-2] + ".ph")
        if os.path.islink(os.path.join(inc, h)):
            continue  # -l writes the link; its target is checked as a file of its own
        if not os.path.isfile(ph):
            fails.append(f"h2ph {h}: no .ph file written")
        else:
            phs.append((h, ph))

    def compile_ph(item):
        h, ph = item
        c = subprocess.run([perl, "-c", ph], capture_output=True, text=True)
        if c.returncode == 0:
            return None
        first = next((ln for ln in c.stderr.splitlines() if ln.strip()), f"exit {c.returncode}")
        return f"h2ph {h}: perl -c: {first.replace(out + os.sep, '')}"

    with concurrent.futures.ThreadPoolExecutor(max_workers=max(1, jobs)) as pool:
        bad = [f for f in pool.map(compile_ph, phs) if f]
    print(f"h2ph: {len(phs)} .ph files checked with perl -c, {len(bad)} failed")
    fails += bad
    failed = {f.split(":")[0][len("h2ph "):] for f in bad}
    return fails + values(inc, out, work, [h for h, _ in phs if h not in failed], perl, jobs)


# The values perl's `require` gives the names on standard input (one per line), for `perl -e PERL OUT NAME.ph`: one
# line `NAME=VALUE` each (`NAME!` when the .ph file defines no such constant or calling it dies), or `REQUIRE! msg`.
# @INC holds OUT and perl's module directories, not a directory of the system's own .ph files (one holding a
# `_h2ph_pre.ph`), so a .ph file outside the tree under check is not found rather than read from the system.
PERL = r"""
my ($out, $ph) = @ARGV;
@INC = ($out, grep { !-e "$_/_h2ph_pre.ph" } @INC);
chomp(my @names = <STDIN>);
local $SIG{__WARN__} = sub {};
eval { package main; require $ph; 1 } or do { (my $e = $@) =~ s/\n.*//s; print "REQUIRE! $e\n"; exit 0 };
for my $n (@names) {
    my $v = defined &{"main::$n"} ? eval { local $SIG{ALRM} = sub { die "loop\n" }; alarm 2; my $r = &{"main::$n"}(); alarm 0; $r } : undef;
    alarm 0;
    print defined $v ? "$n=$v\n" : "$n!\n";
}
"""


def h2ph_limit(expansion):
    """The fully expanded constant `expansion` has a value no .ph file can give (h2ph's limit: counted, not a FAIL):
    it holds a character constant with an escape (`'\\0'`), which h2ph translates as the backslash's code (its type is
    part of the interface, `char` in C++), `sizeof` (the kernel's ioctl numbers, `_IOR(..., type)`), which h2ph
    cannot evaluate, or a hexadecimal zero (`0x0`, the kernel's and the reference's PROT_NONE spelling), which h2ph
    writes as `0x` (it drops a hexadecimal literal's leading zeros; probed: the .ph files h2ph makes of the reference's
    headers define no PROT_NONE or PT_HP_TLS either). Everything else must have the C value."""
    return ("'\\" in expansion or re.search(r"\bsizeof\b", expansion) is not None
            or re.search(r"\b0[xX]0+[uUlL]*\b", expansion) is not None)


def verdicts(h, c, got):
    """(limit, line) for each constant of header `h`'s `c` ({name: (value, limit)}, from `c_constants`) that `got` ({name: text},
    the .ph file's values) lacks or gives another value."""
    return [(lim, f"h2ph values {h}: {n} " + ("missing" if n not in got else f"is {got[n]}") + f", C has {v}")
            for n, (v, lim) in c.items() if n not in got or not same(v, got[n])]


def c_constants(inc, gccinc, pre, h):
    """The integer constants a C program has from header `h` (relative path) in the configuration h2ph's .ph files
    take, as {name: (value, limit)}, with the compiler's own headers it reads; None when it does not compile so. That
    configuration is `pre` (the C dialect and feature macros of h2ph's `_h2ph_pre.ph`, perl's own build flags), without
    kernel headers (h2ph translates no `__has_include`). `limit`: `h2ph_limit` of the constant's expansion. A
    constant is a macro or an enumerator that a
    file of the tree defines, without the implementation's `__` prefix, whose expansion is an integer constant
    expression (an enumerator's value; a string, a floating, a pointer or a type is not one)."""
    flags = ["gcc", *pre, "-nostdinc", "-isystem", inc, "-isystem", gccinc, "-w", "-x", "c"]
    r = subprocess.run([*flags, "-E", "-dD", "-"], input=f"#include <{h}>\n", capture_output=True, text=True)
    if r.returncode != 0:
        return None, set()
    names, used, text, cur = set(), set(), [], ""
    for ln in r.stdout.splitlines():
        m = re.match(r'# \d+ "([^"]+)"', ln)
        if m:
            cur = m.group(1)
            if cur.startswith(gccinc + os.sep):
                used.add(os.path.relpath(cur, gccinc))
            continue
        mine = cur.startswith(inc + os.sep)
        m = re.match(r"#(define|undef) (\w+)(\(?)", ln)
        if m:
            if m.group(1) == "undef" or not mine or m.group(3):
                names.discard(m.group(2))
            else:
                names.add(m.group(2))
        elif mine:
            text.append(ln)
    for body in re.findall(r"\benum\b\s*\w*\s*\{([^{}]*)\}", "\n".join(text)):
        names.update(m.group(1) for m in (re.match(r"\s*([A-Za-z_]\w*)", x) for x in body.split(",")) if m)
    names = sorted(n for n in names if not n.startswith("__"))
    while names:
        src = [f"#include <{h}>", '#line 1 "h2ph-probe"']
        src += [f"enum {{ __h2ph_e{i} = ({n}) }}; const long long __h2ph_v{i} = ({n}); const signed char __h2ph_n{i} = "
                f"({n}) < 0;" for i, n in enumerate(names)]
        r = subprocess.run([*flags, "-S", "-o", "-", "-"], input="\n".join(src) + "\n", capture_output=True, text=True)
        bad = {int(x) - 1 for x in re.findall(r"h2ph-probe:(\d+):", r.stderr)}
        if r.returncode == 0 or not bad:
            break
        names = [n for i, n in enumerate(names) if i not in bad]
    else:
        return {}, used
    if r.returncode != 0:
        return None, used
    data, label = {}, None
    for ln in r.stdout.splitlines():
        m = re.match(r"__h2ph_([vn])(\d+):", ln)
        if m:
            label = (m.group(1), int(m.group(2)))
            continue
        m = re.match(r"\s+\.(quad|byte|zero)\s+(-?\d+)", ln)
        if m and label:
            data[label] = 0 if m.group(1) == "zero" else int(m.group(2))
            label = None
    src = [f"#include <{h}>"] + [f"__h2ph_x{i} {n}" for i, n in enumerate(names)]
    r = subprocess.run([*flags, "-E", "-P", "-"], input="\n".join(src) + "\n", capture_output=True, text=True)
    limit = {int(m.group(1)) for m in re.finditer(r"^__h2ph_x(\d+) (.*)$", r.stdout, re.M) if h2ph_limit(m.group(2))}
    out = {}
    for i, n in enumerate(names):
        v = data.get(("v", i), 0)
        out[n] = (v if data.get(("n", i)) or v >= 0 else v + 2 ** 64, i in limit)
    return out, used


def same(c, p):
    """Perl's value `p` (text) is the C value `c`: as an integer, or a floating value that is it exactly."""
    try:
        return int(p) == c
    except ValueError:
        try:
            return float(p) == c and float(c) == float(p)
        except ValueError:
            return False


def values(inc, out, work, hs, perl, jobs):
    """FAIL lines for the constants of the headers `hs` that their .ph files lack or give another value: for each
    header a C program compiles in the configuration of `c_constants`, every constant there must be a sub of the
    header's .ph file, under its name, returning the C value."""
    gccinc = subprocess.run(["gcc", "-print-file-name=include"], capture_output=True, text=True).stdout.strip()
    pre = open(os.path.join(out, "_h2ph_pre.ph")).read() if os.path.isfile(os.path.join(out, "_h2ph_pre.ph")) else ""
    m = re.search(r"__STDC_VERSION__\(\) \{ (\d+) \}", pre)
    cpre = ["-std=" + {"199901": "gnu99", "201112": "gnu11", "202311": "gnu23"}.get(m.group(1) if m else "", "gnu17")]
    cpre += [f"-D{n}={v}" for n, v in re.findall(r"sub (_[A-Z]\w*)\(\) \{ (-?\d+) \}", pre)]
    with concurrent.futures.ThreadPoolExecutor(max_workers=max(1, jobs)) as pool:
        cs = dict(zip(hs, pool.map(lambda h: c_constants(inc, gccinc, cpre, h), hs)))
    # The compiler's own headers the tree includes (<stddef.h>): their .ph files, as on a system that runs h2ph -a.
    used = sorted({u for _, us in cs.values() for u in us})
    if used:
        os.makedirs(os.path.join(work, "h2ph-cc"), exist_ok=True)
        subprocess.run([shutil.which("h2ph") if not os.environ.get("NIJI_H2PH") else os.environ["NIJI_H2PH"], "-d",
                        os.path.join(work, "h2ph-cc"), *used], cwd=gccinc, capture_output=True)
        for u in used:
            ph = os.path.join(work, "h2ph-cc", u[:-2] + ".ph")
            if os.path.isfile(ph) and not os.path.exists(os.path.join(out, u[:-2] + ".ph")):
                os.makedirs(os.path.dirname(os.path.join(out, u[:-2] + ".ph")), exist_ok=True)
                shutil.copy(ph, os.path.join(out, u[:-2] + ".ph"))

    def compare(h):
        c, _ = cs[h]
        if not c:
            return []
        r = subprocess.run([perl, "-e", PERL, out, h[:-2] + ".ph"], input="\n".join(c) + "\n", capture_output=True,
                           text=True)
        if r.stdout.startswith("REQUIRE! "):
            return [f"h2ph values {h}: require: {r.stdout[9:].split(' (@INC')[0].strip()}"]
        return verdicts(h, c, dict(ln.split("=", 1) for ln in r.stdout.splitlines() if "=" in ln))

    with concurrent.futures.ThreadPoolExecutor(max_workers=max(1, jobs)) as pool:
        found = [f for fs in pool.map(compare, hs) for f in fs]
    fails = [f for lim, f in found if not lim]
    limits = sorted({f.split(": ")[1].split(" ")[0] for lim, f in found if lim})
    skipped = sum(1 for c, _ in cs.values() if c is None)
    print(f"h2ph values: {sum(len(c or ()) for c, _ in cs.values())} constants of {len(hs) - skipped} headers compared, "
          f"{len(fails)} differ; {skipped} headers do not compile without kernel headers (not compared)")
    if limits:
        print(f"NOTE h2ph values: {len(limits)} constants h2ph cannot translate (escaped character constants, "
              f"sizeof, hexadecimal zero): {' '.join(limits)}")
    return fails


def problems(ctx):
    return run(ctx.inc, ctx.work, min(16, len(os.sched_getaffinity(0))))


def self_test():
    """No spec clause: the FAIL/limit split of `values`, on a fixture header through `c_constants` (gcc only). Defects:
    a sizeof constant (an ioctl number) or a hexadecimal zero failed; a plain constant with another value counted as a limit, not failed."""
    import tempfile
    inc = tempfile.mkdtemp(prefix="h2ph-self.")
    with open(os.path.join(inc, "fix.h"), "w") as f:
        f.write("#define _FIX_IOR(n, t) ((2U << 30) | (sizeof(t) << 16) | (n))\n#define FIX_GET _FIX_IOR(3, long)\n"
                "#define FIX_SUM (1 + 2)\n#define FIX_NUL '\\0'\n#define FIX_sizeof_N 4\n"
                "#define FIX_HEXZ (0x60000000 + 0x0)\n")
    gccinc = subprocess.run(["gcc", "-print-file-name=include"], capture_output=True, text=True).stdout.strip()
    c, _ = c_constants(inc, gccinc, [], "fix.h")
    want = {"FIX_GET": ((2 << 30) | (8 << 16) | 3, True), "FIX_SUM": (3, False), "FIX_NUL": (0, True),
            "FIX_sizeof_N": (4, False), "FIX_HEXZ": (0x60000000, True)}
    errs = [] if c == want else [f"c_constants: {c}, want {want}"]
    # h2ph's .ph values: size 0 for sizeof, the backslash's code, a wrong sum, one missing.
    v = verdicts("fix.h", c or {}, {"FIX_GET": str((2 << 30) | 3), "FIX_SUM": "4", "FIX_NUL": "92"})
    want_v = [(True, f"h2ph values fix.h: FIX_GET is {(2 << 30) | 3}, C has {(2 << 30) | (8 << 16) | 3}"),
              (False, "h2ph values fix.h: FIX_SUM is 4, C has 3"), (True, "h2ph values fix.h: FIX_NUL is 92, C has 0"),
              (False, "h2ph values fix.h: FIX_sizeof_N missing, C has 4"),
              (True, "h2ph values fix.h: FIX_HEXZ missing, C has 1610612736")]
    if sorted(v) != sorted(want_v):
        errs.append(f"verdicts: {v}, want {want_v}")
    shutil.rmtree(inc, ignore_errors=True)
    for e in errs:
        print(f"FAIL h2ph self-test: {e}")
    print("h2ph self-test: " + ("FAIL" if errs else "ok"))
    return 1 if errs else 0


def main():
    import argparse
    import tempfile
    root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--include", default=os.path.join(root, "libc-include"))
    ap.add_argument("--self-test", action="store_true", help="test the FAIL/limit split on a fixture header")
    args = ap.parse_args()
    if args.self_test:
        return self_test()
    fails = run(os.path.abspath(args.include), tempfile.mkdtemp(prefix="h2ph."), len(os.sched_getaffinity(0)))
    for f in fails:
        print(f"FAIL {f}")
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
