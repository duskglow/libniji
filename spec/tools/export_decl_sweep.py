#!/usr/bin/env python3
"""Which public header declares each function libniji exports at a default version (HEADERS-EXPORTED-PROTOTYPES-SWEEP).

    python3 spec/tools/export_decl_sweep.py [--include DIR] [--libs DIR] [--out FILE] [--jobs N] [--headers a.h,b.h]
    python3 spec/tools/export_decl_sweep.py --compare STOCK LIBNIJI

Candidates: the distinct names of spec/abi/versions.tsv's rows with binding `default`, type FUNC and a version other
than GLIBC_PRIVATE (libniji's exports, the reference's merged with versions-additions.tsv; GLIBC_PRIVATE is not for
programs to link). `--libs DIR` prints, instead of probing, how those names
differ from the default-version FUNC/IFUNC symbols the shared objects under DIR export (target/niji, after `cargo xtask
so`; `readelf --dyn-syms`): nothing printed means the table describes what is built. Headers: plan/headers-inventory.tsv's
public headers. Configuration: `-std=gnu17 -D_GNU_SOURCE -Werror=implicit-function-declaration` (ftm-configs.tsv `gnu`).

Per header one translation unit: `#include <h>`, then a function whose body takes each candidate's address on a line of
its own, `(void) &name;`. Taking the address does not expand a function-like macro of that name, so a line compiles only
where the name is declared (or an object-like macro names a declared function). Clean room (plan/headers.md section
2.2): only header_probe.py's reading is used (hp.Unit: the exit status and the line numbers of errors located in the
unit itself; never message text, `-E`/`-dM` output or header text). A header whose bare include fails is
`include-error` and probes nothing. Without `--include` the build host's own headers are probed (run on the reference
system); `--include DIR` probes libniji's headers (`-nostdinc -isystem DIR`, the compiler's include directory and the
kernel UAPI directories, as header_probe.py does).

Output (`--out`, default stdout): `name<TAB>headers`, one row per candidate, headers comma-separated in sorted order
or `-` when no header declares it; `#` lines say which side and configuration. `--compare` prints `MISSING name header`
for each pair STOCK has and LIBNIJI does not (and `EXTRA` for the reverse) and a summary; exit 1 when any MISSING.

The committed result of a reference run is spec/abi/export-decls.tsv; spec/tools/header_checks/exports.py checks
libniji's headers against it on every header_check.py run. No spec clause: header tooling (plan/headers.md P2).
"""
import argparse
import concurrent.futures
import csv
import os
import re
import subprocess
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import header_probe as hp  # noqa: E402  (Unit, BASE, uapi_flags, public_headers: the probe's one reading rule)

FLAGS = "-std=gnu17 -D_GNU_SOURCE -Werror=implicit-function-declaration"
VERSIONS = os.path.join(hp.ROOT, "spec", "abi", "versions.tsv")


def exported():
    """The distinct default-version FUNC names of versions.tsv outside GLIBC_PRIVATE, sorted."""
    with open(VERSIONS, newline="") as f:
        rows = csv.DictReader((l for l in f if not l.startswith("#")), delimiter="\t")
        return sorted({r["symbol"] for r in rows if r["binding"] == "default" and r["type"] == "FUNC"
                       and r["version"] != "GLIBC_PRIVATE"})


def built(libdir):
    """The default-version FUNC and IFUNC symbols the shared objects under libdir define (`name@@version`)."""
    out = set()
    for fn in sorted(os.listdir(libdir)):
        p = os.path.join(libdir, fn)
        if not re.search(r"\.so(\.\d+)*$", fn) or os.path.islink(p) or not os.path.isfile(p):
            continue
        r = subprocess.run(["readelf", "--dyn-syms", "-W", p], capture_output=True, text=True)
        for line in r.stdout.splitlines():
            c = line.split()
            if len(c) >= 8 and c[3] in ("FUNC", "IFUNC") and c[6] != "UND" and "@@" in c[7]:
                out.add(c[7].split("@@")[0])
    return out


def probe(header, names, work):
    """(header, set of names declared, or None when the bare include fails)."""
    path = os.path.join(work, re.sub(r"\W", "_", header) + ".c")
    bare = hp.Unit(header)
    bare.raw("int niji_sweep_empty;")
    bare._write(path, set())
    if hp._compile("c", FLAGS, path)[0] != 0:
        return header, None
    u = hp.Unit(header)
    u.raw("void niji_sweep (void) {")
    for n in names:
        u.test(n, f"(void) &{n};")
    u.raw("}")
    _, failed = u.run("c", FLAGS, path)
    return header, set(names) - failed


def read(path):
    with open(path) as f:
        rows = [l.rstrip("\n").split("\t") for l in f if l.strip() and not l.startswith("#")]
    return {r[0]: (set() if r[1] == "-" else set(r[1].split(","))) for r in rows if r[0] != "name"}


def compare(stock, ours):
    s, o = read(stock), read(ours)
    missing = sorted((n, h) for n in s for h in s[n] - o.get(n, set()))
    extra = sorted((n, h) for n in o for h in o[n] - s.get(n, set()))
    for n, h in missing:
        print(f"MISSING {n} {h}")
    for n, h in extra:
        print(f"EXTRA {n} {h}")
    names = {n for n, _ in missing}
    print(f"SUMMARY: {len(s)} names; {sum(len(v) for v in s.values())} stock pairs; {len(missing)} missing "
          f"({len(names)} names, {len({h for _, h in missing})} headers); {len(extra)} extra")
    return 1 if missing else 0


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("--include", default="")
    ap.add_argument("--libs", default="")
    ap.add_argument("--out", default="")
    ap.add_argument("--headers", default="")
    ap.add_argument("--jobs", type=int, default=max(1, (os.cpu_count() or 2) // 2))
    ap.add_argument("--compare", nargs=2, metavar=("STOCK", "LIBNIJI"))
    args = ap.parse_args()
    if args.compare:
        return compare(*args.compare)
    names = exported()
    if args.libs:
        b = built(args.libs)
        for n in sorted(set(names) - b):
            print(f"NOT BUILT {n}")
        for n in sorted(b - set(names)):
            print(f"NOT IN versions.tsv {n}")
        return 0
    if args.include:
        gccinc = subprocess.run(["gcc", "-print-file-name=include"], capture_output=True, text=True, check=True).stdout.strip()
        hp.BASE.extend(["-nostdinc", "-isystem", os.path.abspath(args.include), "-isystem", gccinc, *hp.uapi_flags()])
    headers = args.headers.split(",") if args.headers else hp.public_headers()
    decl = {n: set() for n in names}
    errors = []
    with tempfile.TemporaryDirectory(prefix="export_decl_sweep.") as work, \
            concurrent.futures.ThreadPoolExecutor(args.jobs) as ex:
        for header, got in ex.map(lambda h: probe(h, names, work), headers):
            if got is None:
                errors.append(header)
                continue
            for n in got:
                decl[n].add(header)
    side = f"libniji headers ({args.include})" if args.include else "the build host's headers"
    out = [f"# written by spec/tools/export_decl_sweep.py: {side}, {FLAGS}; {len(headers)} headers probed",
           f"# include-error: {','.join(sorted(errors)) or '-'}", "name\theaders"]
    out += [f"{n}\t{','.join(sorted(decl[n])) or '-'}" for n in names]
    text = "\n".join(out) + "\n"
    if args.out:
        with open(args.out, "w") as f:
            f.write(text)
    else:
        sys.stdout.write(text)
    return 0


if __name__ == "__main__":
    sys.exit(main())
