#!/usr/bin/env python3
"""CONFIGURE-DIFF: the differing packages whose difference may come from a conftest ended by a signal.

A configure check whose conftest is killed (by its own alarm under load, say) answers as if the feature were
missing, and only on the side where it was killed: a configure diff row that is timing, not the C library
(RELEASE-SNAPSHOT-1201C-CDIFF A-28, RELEASE-SNAPSHOT-1202A-CDIFF A-31). cdiff.sh reruns each package this lists
once, on every side, and `diff.py --rerun` keeps a row only if the rerun still has it.

A package is listed when it has at least one row in <run>/diff.tsv and one of its config.log checks
("configure:NNN: checking ..." block) has, on some side, a command that ended with an exit status of 128 or more
("configure:NNN: $? = 142": a signal, as the shell reports it) while that check's result line differs between the
sides. A check whose conftest is killed the same way with the same result on every side (a check that expects a
crash) does not list the package: it cannot be what differs. config.log does not name the cache variable a check
sets, so the check is tied to the package's difference by its differing result, not to one row.

Usage: signals.py <run dir> [<side> ...]   (default sides stockA stockB niji s239; a missing side is skipped)
Writes <run>/signals.tsv (pkg, side, status, config.log, check; one line per signalled check that differs) and
prints the listed packages, one "<pkg> <version|->" line each, in <run>/pkglist's form (the rerun's list).
"""
import os
import re
import sys
import tarfile

SIDES = ("stockA", "stockB", "niji", "s239")
CHECK = re.compile(r"^configure:\d+: checking (.*)$")
STATUS = re.compile(r"^configure:\d+: \$\? = (\d+)\s*$")
RESULT = re.compile(r"^configure:\d+: result: (.*)$")
SIGNAL_MIN = 128


def checks(text):
    """{check text: (max exit status, result)} of one config.log. A check that runs twice (two sub-configures share
    one config.log only in odd trees) keeps its first block's answer and the larger status."""
    out = {}
    name = None
    worst, result = 0, None
    for line in text.splitlines():
        m = CHECK.match(line)
        if m:
            if name is not None:
                prev = out.get(name)
                out[name] = (max(worst, prev[0]) if prev else worst, prev[1] if prev else result)
            name, worst, result = m.group(1).strip(), 0, None
            continue
        if name is None:
            continue
        m = STATUS.match(line)
        if m:
            worst = max(worst, int(m.group(1)))
            continue
        m = RESULT.match(line)
        if m and result is None:
            result = m.group(1).strip()
    if name is not None:
        prev = out.get(name)
        out[name] = (max(worst, prev[0]) if prev else worst, prev[1] if prev else result)
    return out


def side_logs(tar_path):
    """{config.log path in the tree: checks()} of one side's tar; {} if the tar is missing or unreadable."""
    logs = {}
    try:
        with tarfile.open(tar_path) as tf:
            for ti in tf.getmembers():
                if not ti.isfile() or ti.name.rsplit("/", 1)[-1] != "config.log":
                    continue
                logs[ti.name] = checks(tf.extractfile(ti).read().decode("utf-8", "replace"))
    except (tarfile.TarError, OSError):
        return {}
    return logs


def signalled(run, pkg, sides=SIDES):
    """[(side, status, config.log, check)] for every check that ended by a signal on a side and whose result is not
    the same on every side that ran it."""
    per = {}
    for s in sides:
        t = os.path.join(run, "pkgs", pkg, "out", s + ".tar")
        if os.path.exists(t):
            per[s] = side_logs(t)
    found = []
    for s, logs in sorted(per.items()):
        for log, cks in sorted(logs.items()):
            for name, (st, res) in sorted(cks.items()):
                if st < SIGNAL_MIN:
                    continue
                answers = {res}
                for o, ologs in per.items():
                    if o != s:
                        answers.add(ologs.get(log, {}).get(name, (0, "<absent>"))[1])
                if len(answers) > 1:
                    found.append((s, st, log, name))
    return found


def differing_packages(run):
    path = os.path.join(run, "diff.tsv")
    if not os.path.exists(path):
        return []
    with open(path, encoding="utf-8", errors="replace") as f:
        next(f, None)
        return sorted({line.split("\t", 1)[0] for line in f if line.strip()})


def versions(run):
    v = {}
    path = os.path.join(run, "pkglist")
    if os.path.exists(path):
        for line in open(path, encoding="utf-8", errors="replace"):
            f = line.split()
            if f:
                v[f[0]] = f[1] if len(f) > 1 else "-"
    return v


def main():
    run = sys.argv[1]
    sides = tuple(sys.argv[2:]) or SIDES
    ver = versions(run)
    listed, rows = [], []
    for p in differing_packages(run):
        found = signalled(run, p, sides)
        if found:
            listed.append(p)
            rows += [(p,) + f for f in found]
    with open(os.path.join(run, "signals.tsv"), "w") as f:
        f.write("pkg\tside\tstatus\tconfig.log\tcheck\n")
        for p, s, st, log, name in rows:
            f.write("%s\t%s\t%d\t%s\t%s\n" % (p, s, st, log, name.replace("\t", " ")))
    for p in listed:
        print("%s %s" % (p, ver.get(p, "-")))


if __name__ == "__main__":
    main()
