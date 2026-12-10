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
* each .ph file `perl -c` rejects, with perl's first message.

Every header is covered, not only those of the slice tables: a header added later is checked without a list to
update. Skipped, with the reason printed, where perl or h2ph is not on PATH (`NIJI_H2PH` names another h2ph).
Loaded by spec/tools/header_check.py, which lists this directory; standalone: `python3 spec/tools/header_checks/h2ph.py
[--include DIR]`.
"""
import concurrent.futures
import os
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
        fails += [f for f in pool.map(compile_ph, phs) if f]
    print(f"h2ph: {len(phs)} .ph files checked with perl -c, {len(fails)} failed")
    return fails


def problems(ctx):
    return run(ctx.inc, ctx.work, min(16, len(os.sched_getaffinity(0))))


def main():
    import argparse
    import tempfile
    root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__)))))
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--include", default=os.path.join(root, "libc-include"))
    args = ap.parse_args()
    fails = run(os.path.abspath(args.include), tempfile.mkdtemp(prefix="h2ph."), len(os.sched_getaffinity(0)))
    for f in fails:
        print(f"FAIL {f}")
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
