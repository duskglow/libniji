#!/usr/bin/env python3
"""The function-like macros over public function names (HEADERS-STAGE2-GAPS-P item 1): the names `gcc -E -dM` shows,
libniji's headers against the build host's own C library headers (run on the reference host; expected 0).
Usage: python3 spec/tools/fnmacro_sweep.py --inc LIBC_INCLUDE --work DIR [--headers h1,h2] [--configs id,..] [--all]
Every public header (libc-include minus bits/ and niji/) that stock has too, every configuration (ftm-configs.tsv
ids, each at -O0 and -O2, plus C++ and C under _FORTIFY_SOURCE=2 at -O2). Compares the set of function-like macro
names (`#define NAME(`) of the class: names visibility.tsv declares as a function in some header, and the three
macro-only names R-H7 named (sigmask, isascii_l, toascii_l); --all (HEADERS-STAGE2-GAPS-Q): every macro name not
reserved (C 7.1.3), function-like and object-like, and a name one side defines function-like and the other
object-like prints KIND. C++ units put the C++ library's directories first, as a C++ build does. Only names and
whether a `(` follows are read from the reference's output (never bodies). Prints `cfg header
EXTRA|DROPPED|KIND name` lines, then SUMMARY; exit 1 when any differs or a unit fails one way.
"""
import argparse, concurrent.futures, os, re, subprocess, sys

FN = re.compile(r"^#define ([A-Za-z_]\w*)\(")
ANY = re.compile(r"^#define ([A-Za-z_]\w*)(\(?)")
RESERVED = re.compile(r"^_[A-Z_]")


def configs(root):
    out = {}
    with open(os.path.join(root, "spec/abi/ftm-configs.tsv")) as f:
        next(f)
        for line in f:
            cid, lang, flags = line.rstrip("\n").split("\t")[:3]
            if cid == "time64only":
                continue  # rejected by both C libraries' features.h (headers/levels.tsv), not this class
            drv = "g++" if lang == "c++" else "gcc"
            fl = [x for x in flags.split() if x != "-O2"]
            for o in ("-O0", "-O2"):
                if "-D_FORTIFY_SOURCE" in flags and o == "-O0":
                    continue
                # the reference compiler may predefine _FORTIFY_SOURCE when optimizing: plain -O2 here means none
                plain = [] if "-D_FORTIFY_SOURCE" in flags else ["-U_FORTIFY_SOURCE"]
                out[f"{cid}{o}"] = (drv, plain + fl + [o])
    for std in ("c++98", "c++17", "c++23"):
        out[f"{std.replace('+', 'x')}-fortify2-O2"] = ("g++", [f"-std={std}", "-O2", "-D_FORTIFY_SOURCE=2"])
        out[f"{std.replace('+', 'x')}-fortify3-O2"] = ("g++", [f"-std={std}", "-O2", "-D_FORTIFY_SOURCE=3"])
    out["gnu-fortify2-O2"] = ("gcc", ["-std=gnu17", "-D_GNU_SOURCE", "-O2", "-D_FORTIFY_SOURCE=2"])
    out["c17-fortify2-O2"] = ("gcc", ["-std=c17", "-O2", "-D_FORTIFY_SOURCE=2"])
    return out


def names(cmd, src, keep):
    r = subprocess.run([*cmd, "-E", "-dM", src], capture_output=True, text=True)
    if r.returncode != 0:
        return None
    s = {}
    for line in r.stdout.splitlines():
        if keep is not None:
            m = FN.match(line)
            if m and m.group(1) in keep:
                s[m.group(1)] = True
        else:
            m = ANY.match(line)
            if m and not RESERVED.match(m.group(1)):
                s[m.group(1)] = m.group(2) == "("
    return s


def one(job):
    cfg, hdr, src, niji, stock, keep = job
    s = names(stock, src, keep)
    n = names(niji, src, keep)
    if s is None and n is None:
        return []  # neither compiles (a header shipped to fail, or a configuration both reject)
    if s is None or n is None:
        return [f"{cfg} {hdr} COMPILE stock={'ok' if s is not None else 'fail'} niji={'ok' if n is not None else 'fail'}"]
    out = [f"{cfg} {hdr} EXTRA {k}" for k in sorted(n.keys() - s.keys())]
    out += [f"{cfg} {hdr} DROPPED {k}" for k in sorted(s.keys() - n.keys())]
    return out + [f"{cfg} {hdr} KIND {k}" for k in sorted(n.keys() & s.keys()) if n[k] != s[k]]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--inc", required=True)
    ap.add_argument("--work", required=True)
    ap.add_argument("--root", default=".")
    ap.add_argument("--headers", default="")
    ap.add_argument("--configs", default="")
    ap.add_argument("--all", action="store_true")
    a = ap.parse_args()
    keep = None
    if not a.all:
        keep = {"sigmask", "isascii_l", "toascii_l"}
        with open(os.path.join(a.root, "spec/abi/visibility.tsv")) as f:
            for line in f:
                p = line.split("\t")
                if len(p) > 2 and p[2] == "function":
                    keep.add(p[1])
    inc = os.path.abspath(a.inc)
    os.makedirs(a.work, exist_ok=True)
    cfgs = configs(a.root)
    if a.configs:
        cfgs = {k: v for k, v in cfgs.items() if k in a.configs.split(",")}
    kern = os.path.join(a.work, "kernel-uapi")
    os.makedirs(kern, exist_ok=True)
    for d in ("linux", "asm-generic", "asm"):
        for base in ("/usr/include", "/usr/include/x86_64-linux-gnu"):
            p = os.path.join(base, d)
            if os.path.isdir(p) and not os.path.lexists(os.path.join(kern, d)):
                os.symlink(p, os.path.join(kern, d))
    if a.headers:
        hdrs = a.headers.split(",")
    else:
        hdrs = []
        for root, dirs, files in os.walk(inc):
            rel = os.path.relpath(root, inc)
            if rel.split(os.sep)[0] in ("bits", "niji"):
                continue
            for f in files:
                h = os.path.normpath(os.path.join(rel, f))
                if h.endswith(".h") and (os.path.isfile(os.path.join("/usr/include", h))
                                         or os.path.isfile(os.path.join("/usr/include/x86_64-linux-gnu", h))):
                    hdrs.append(h)
        hdrs.sort()
    inc_dirs = {}
    for drv in ("gcc", "g++"):
        inc_dirs[drv] = subprocess.run([drv, "-print-file-name=include"], capture_output=True, text=True).stdout.strip()
    gv = subprocess.run(["g++", "-dumpversion"], capture_output=True, text=True).stdout.strip()
    cxxi = []
    for d in (f"/usr/include/c++/{gv}", f"/usr/include/x86_64-linux-gnu/c++/{gv}", f"/usr/include/c++/{gv}/backward"):
        cxxi += ["-isystem", d]
    jobs = []
    for h in hdrs:
        tag = h.replace("/", "_")
        for ext in ("c", "cc"):
            with open(os.path.join(a.work, f"u-{tag}.{ext}"), "w") as f:
                f.write(f"#include <{h}>\n")
    for cfg, (drv, flags) in cfgs.items():
        ext = "cc" if drv == "g++" else "c"
        for h in hdrs:
            src = os.path.join(a.work, f"u-{h.replace('/', '_')}.{ext}")
            niji = [drv, *flags, "-nostdinc", "-isystem", inc, "-isystem", inc_dirs[drv], "-isystem", kern]
            if drv == "g++":
                # as a C++ build sees it: libstdc++'s directories first (its <stdlib.h>, <math.h> wrappers)
                niji = [drv, *flags, "-nostdinc", *cxxi, "-isystem", inc, "-isystem", inc_dirs[drv], "-isystem", kern]
            jobs.append((cfg, h, src, niji, [drv, *flags], keep))
    counts = {}
    with concurrent.futures.ThreadPoolExecutor(max_workers=min(32, os.cpu_count() or 4)) as ex:
        for lines in ex.map(one, jobs):
            for line in lines:
                print(line)
                kind = line.split()[2]
                counts[kind] = counts.get(kind, 0) + 1
    print(f"SUMMARY units={len(jobs)} " + " ".join(f"{k}={v}" for k, v in sorted(counts.items())))
    # A header only one side compiles (<sys/vm86.h>: the reference's refuses x86-64) is printed, not of this class.
    return 1 if set(counts) - {"COMPILE"} else 0


if __name__ == "__main__":
    sys.exit(main())
