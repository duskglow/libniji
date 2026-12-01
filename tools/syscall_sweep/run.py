#!/usr/bin/env python3
"""Syscall sweep: which system calls each exported wrapper issues, the reference C library against libniji.

Clean room: the reference is observed only as a black box (strace of probes.c, which calls public interfaces).
No C library source is read or needed.

    tools/syscall_sweep/run.py --niji target/niji --out DIR [--only a,b] [--repeat N]

Builds probes.c once (dynamic, against the host's headers), then for every probe and every library runs
    strace -f -qq -s 24 -o trace <launcher> ./probes <probe>
in a fresh fixture directory, --repeat times. The reference runs as an ordinary program (its own interpreter);
libniji runs the same binary through libniji's ld-linux-x86-64.so.2 with --library-path pointing at the libniji
products, so both sides execute the same code and only the C library differs. Windows 1 (first call in the
process) and 2 (a repeat) are compared; see probes.c for the markers.

Start-up (execve to the first marker) differs by construction under that launcher, so it is measured once, apart:
the getpid probe built a second time with libniji's loader as PT_INTERP (probes-interp), libc.so.6 found through
LD_LIBRARY_PATH given to the traced program only, against the ordinary binary under the reference.

Output in DIR: results.json ({"probes": per probe, per library: status, unstable, windows "0"/"1"/"2" each
{"main": calls of the main thread in order, "kids": [calls of each other thread or process, in order of creation]}},
"startup": window 0 of each library) and report.md (one row per differing window, kind A: libniji issues a call
the reference does not; B: libniji omits one; C: same calls, other counts or order; then the count of equal probes
and the start-up call counts). A process's calls after its own execve are not counted. Exit 0 when every probe
ran, 1 when a probe could not be traced.
"""
import argparse
import json
import os
import re
import shutil
import subprocess
import sys
from bisect import bisect_right

HERE = os.path.dirname(os.path.abspath(__file__))
CLONES = {"clone", "clone3", "fork", "vfork"}
LINE = re.compile(r"^(\d+)\s+(.*)$")
START = re.compile(r"^([a-z_0-9]+)\((.*)$")
RESUMED = re.compile(r"^<\.\.\. ([a-z_0-9]+) resumed>(.*)$")
RET = re.compile(r"\)\s+=\s+(-?\d+|\?)")
MARK = re.compile(r'^write\(-1, "@@SWEEP:(\d)"')


def fixtures(wd):
    os.makedirs(os.path.join(wd, "d"))
    for f in ("f.dat", "g.dat"):
        with open(os.path.join(wd, f), "wb") as h:
            h.write(b"a" * 4096)
    for f in ("a", "b"):
        open(os.path.join(wd, "d", f), "wb").close()
    os.symlink("f.dat", os.path.join(wd, "l"))


def parse(path):
    """Return {window: [names]} for windows 1 and 2; children's calls are prefixed with '+'."""
    with open(path, errors="replace") as h:
        raw = [LINE.match(l.rstrip("\n")) for l in h]
    lines = [(int(m.group(1)), m.group(2)) for m in raw if m]
    if not lines:
        return None
    main = lines[0][0]
    pending, calls = {}, []  # calls: (index, pid, name, rest-of-start, ret)
    parent, exec_at = {}, {}
    transitions = [(-1, 0)]  # main's window by line index; 0 is start-up, before MARK1
    for idx, (pid, text) in enumerate(lines):
        m = START.match(text)
        if m:
            name, rest = m.group(1), m.group(2)
            if text.endswith("<unfinished ...>"):
                pending[pid] = (idx, name, rest)
                continue
            start = idx
        else:
            m = RESUMED.match(text)
            if not m or pid not in pending:
                continue
            start, name, rest = pending.pop(pid)
            text = m.group(2)
        r = RET.search(text)
        ret = r.group(1) if r else None
        mk = MARK.match(f"{name}({rest}") if name == "write" else None
        if mk and pid == main:
            n = int(mk.group(1))
            transitions.append((start, {1: 1, 2: None, 3: 2, 4: None}[n]))
            continue
        if name in CLONES and ret not in (None, "?") and int(ret) > 0:
            parent[int(ret)] = (pid, start)
        if name in ("execve", "execveat") and ret == "0" and start > 0:  # line 0: the probe starting
            exec_at.setdefault(pid, start)
        calls.append((start, pid, name))
    keys = [t[0] for t in transitions]

    def main_window(idx):
        return transitions[bisect_right(keys, idx) - 1][1]

    def window(pid, idx):
        if pid in exec_at and idx > exec_at[pid]:
            return None
        if pid == main:
            return main_window(idx)
        if pid not in parent:
            return None
        ppid, at = parent[pid]
        return window(ppid, at)

    # Per window: the main thread's calls in order, then each other thread or process's calls in order of
    # creation (interleaving between tasks is scheduling, not library behaviour, so it is not compared).
    out = {w: {"main": [], "kids": {}} for w in (0, 1, 2)}
    for idx, pid, name in sorted(calls):
        w = window(pid, idx)
        if w is None:
            continue
        if pid == main:
            out[w]["main"].append(name)
        else:
            out[w]["kids"].setdefault(parent[pid][1], []).append(name)
    return {str(w): {"main": v["main"], "kids": [v["kids"][k] for k in sorted(v["kids"])]}
            for w, v in out.items()}


def calls(windows):
    """The compared part of a probe's windows: 1 (first call) and 2 (repeat); start-up is not compared here."""
    return {k: v for k, v in (windows or {}).items() if k != "0"}


def callset(win):
    return set(win["main"]).union(*[set(k) for k in win["kids"]]) if win else set()


def show(win):
    if not win:
        return "(none)"
    parts = [" ".join(squash(win["main"])) or "-"]
    parts += ["+[" + " ".join(squash(k)) + "]" for k in win["kids"]]
    return " ".join(parts)


def squash(seq):
    """['read', 'read', 'close'] -> ['read*2', 'close'] for display."""
    res = []
    for n in seq:
        if res and res[-1][0] == n:
            res[-1][1] += 1
        else:
            res.append([n, 1])
    return [n if c == 1 else f"{n}*{c}" for n, c in res]


def run_one(args, probe, side, rep, startup=False):
    wd = os.path.join(args.out, "work", f"{probe}.{side}.{rep}")
    shutil.rmtree(wd, ignore_errors=True)
    fixtures(wd)
    trace = os.path.join(wd, "..", f"{probe}.{side}.{rep}.trace")
    exe = os.path.join(args.out, "probes")
    env = {"PATH": "/usr/bin:/bin", "HOME": wd}
    if args.enosys:
        env["SWEEP_ENOSYS"] = args.enosys
    pre = []
    if startup and side == "niji":
        # The kernel starts libniji's loader as PT_INTERP, as for an installed libniji; the library path reaches
        # only the traced program (strace -E), not strace itself.
        cmd = [exe + "-interp", probe]
        pre = ["-E", "LD_LIBRARY_PATH=" + args.niji]
    elif side == "ref":
        cmd = [exe, probe]
    else:
        ld = os.path.join(args.niji, "ld-linux-x86-64.so.2")
        cmd = [ld, "--library-path", args.niji, exe, probe]
    with open(os.path.join(wd, "..", f"{probe}.{side}.{rep}.out"), "wb") as o:
        try:
            p = subprocess.run(["strace", "-f", "-qq", "-s", "24", "-o", trace] + pre + cmd, cwd=wd, env=env,
                               stdin=subprocess.DEVNULL, stdout=o, stderr=o, timeout=args.timeout)
            status = p.returncode
        except subprocess.TimeoutExpired:
            status = "timeout"
    windows = parse(trace)
    shutil.rmtree(wd, ignore_errors=True)
    return status, windows


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--niji", required=True, help="directory holding libniji's ld-linux-x86-64.so.2 and libc.so.6")
    ap.add_argument("--out", required=True)
    ap.add_argument("--only", default="")
    ap.add_argument("--repeat", type=int, default=2, help="runs per side; differing runs are marked unstable")
    ap.add_argument("--timeout", type=int, default=20)
    ap.add_argument("--enosys", default="", help="syscall numbers (x86_64) the probes see fail with ENOSYS")
    args = ap.parse_args()
    args.niji = os.path.abspath(args.niji)
    args.out = os.path.abspath(args.out)
    os.makedirs(os.path.join(args.out, "work"), exist_ok=True)
    exe = os.path.join(args.out, "probes")
    cc = ["gcc", "-std=gnu17", "-O1", "-Wall", "-Wno-format-truncation", "-pthread", os.path.join(HERE, "probes.c")]
    subprocess.run(cc + ["-o", exe], check=True)
    ld = os.path.join(args.niji, "ld-linux-x86-64.so.2")
    subprocess.run(cc + ["-o", exe + "-interp", "-Wl,--dynamic-linker=" + ld], check=True)
    names = subprocess.run([exe, "--list"], check=True, capture_output=True, text=True).stdout.split()
    if args.only:
        names = [n for n in names if n in args.only.split(",")]
    results, failed = {}, []
    for probe in names:
        entry = {}
        for side in ("ref", "niji"):
            runs = [run_one(args, probe, side, r) for r in range(args.repeat)]
            seqs = [r[1] for r in runs]
            entry[side] = {"status": [r[0] for r in runs], "windows": seqs[0],
                           "unstable": any(calls(s) != calls(seqs[0]) for s in seqs[1:])}
            if seqs[0] is None:
                failed.append(f"{probe}/{side}")
        results[probe] = entry
        print(probe, "SAME" if calls(entry["ref"]["windows"]) == calls(entry["niji"]["windows"]) else "DIFF",
              flush=True)
    startup = {side: (run_one(args, "getpid", side, "startup", startup=True)[1] or {}).get("0")
               for side in ("ref", "niji")}
    results_all = {"probes": results, "startup": startup}
    with open(os.path.join(args.out, "results.json"), "w") as h:
        json.dump(results_all, h, indent=1, sort_keys=True)
    same = [p for p, e in results.items() if calls(e["ref"]["windows"]) == calls(e["niji"]["windows"])]
    rows = []
    for p, e in results.items():
        if p in same:
            continue
        for w in ("1", "2"):
            a = calls(e["ref"]["windows"]).get(w)
            b = calls(e["niji"]["windows"]).get(w)
            if a == b:
                continue
            extra, missing = sorted(callset(b) - callset(a)), sorted(callset(a) - callset(b))
            # A: libniji issues a call the reference does not (an allowlist built on the reference kills it);
            # B: libniji omits a call the reference makes; C: same calls, other counts or order.
            kind = "A" if extra else "B" if missing else "C"
            flag = " (unstable)" if e["ref"]["unstable"] or e["niji"]["unstable"] else ""
            rows.append((kind, p, w, flag, extra, missing, show(a), show(b)))
    rows.sort(key=lambda r: (r[0], r[1], r[2]))
    with open(os.path.join(args.out, "report.md"), "w") as h:
        h.write("| kind | probe | window | libniji only | reference only | reference | libniji |\n")
        h.write("|---|---|---|---|---|---|---|\n")
        for kind, p, w, flag, extra, missing, a, b in rows:
            h.write(f"| {kind} | {p}{flag} | {w} | {' '.join(extra)} | {' '.join(missing)} | {a} | {b} |\n")
        h.write(f"\nEqual: {len(same)} of {len(results)} probes.\n")
        # Start-up (execve to MARK1) of the getpid probe, libniji's loader started by the kernel as PT_INTERP.
        h.write("\nStart-up, call counts (reference / libniji):\n\n")
        a, b = startup["ref"] or {"main": [], "kids": []}, startup["niji"] or {"main": [], "kids": []}
        for n in sorted(callset(a) | callset(b)):
            ca, cb = a["main"].count(n), b["main"].count(n)
            mark_ = "" if ca and cb else " (reference only)" if ca else " (libniji only)"
            h.write(f"- {n}: {ca} / {cb}{mark_}\n")
    if failed:
        print("could not trace:", " ".join(failed), file=sys.stderr)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
