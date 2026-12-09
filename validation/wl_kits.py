#!/usr/bin/env python3
# LAB-ONLY: this script drives the project's own test hosts and is not needed to build or test libniji.
# The table of validation/wl_kits.sh (WL-DYNAMIC-KIT): static vs dynamic libniji vs glibc per workload.
#
#   wl_kits.py RAW.tsv
#
# RAW rows (tab-separated): run W COL ROUND instr_u instr_k faults task_clock_ms wall_us | md5 W COL MD5 |
# exec W PROG N | start PROG COL ROUND instr_u instr_k faults. Every number shown is the median over the rounds.
# Ratios are to glibc. "start-up share" = sum over the workload's program starts of (dynamic - static) instructions of
# one `<prog> --version`, divided by the workload's dynamic - static instructions:u: how much of the dynamic column's
# extra cost is paid once per start (loader, relocation, IFUNC resolution) rather than per call (PLT).
# "dyn@glibc-start" = the dynamic column with each start priced at glibc's per-start instructions instead: the level
# the dynamic kit would reach if libniji's dynamic start-up matched glibc's (what DYN-START-SPEED works on).
#
# Output column "out": SAME, or per libniji column "=" (md5 = glibc's), "k" (differs, and the differing lines'
# fingerprint (dfp row, count:sha1 as wl_run.sh makes it) is allowed for the workload by wl_known_diffs.tsv, the list
# the workload gate's wl_report.py reads) or "!" (differs, unexplained): KNOWN(sk,dk) when nothing is "!", else DIFF(...).
#
# THE RULE NAMES ITS HOST AND INPUT (WL-KITS-ONE-INPUT, D-X.207). The verdict is the RELEASE VERDICT only from the
# Zen 1 host (RELEASE_CPU) measuring the pinned input tree: tree.tar with sha256 TREE_TAR_SHA256, its extracted tree
# equal to it (every file's path and content, every symbolic link's target) and read in the pinned directory order
# TREE_ORDER (ext4 orders a directory's entries by a hash seeded per file system, so one tree.tar extracted on another
# file system is another input: `du -s` faults moved 334 -> 308 with identical content, ext4 -> tmpfs). Instruction rows
# also follow the CPU's IFUNC choices. Any other host or input prints the same verdict marked ADVISORY. RAW rows
# `host cpu MODEL` and `input tree.tar SHA256 CHECK ORDER` (wl_kits.sh); `wl_kits.py --tree-check TAR TREE` prints
# CHECK (match, differs:N or absent) and ORDER; `wl_kits.py --pinned` prints the pinned values.
#
# ROW_NOTES: a measurement fact printed on the line under a workload's row (what the row's ratio depends on).
import hashlib
import math
import os
import statistics
import sys
import tarfile
from collections import defaultdict

COLS = ("glibc", "static", "dynamic")

RELEASE_CPU = "AMD EPYC 7551 32-Core Processor"
# tree.tar of the Zen 1 host (`tar -cf tree.tar -C /usr include share/man`, wl_prep.sh, 2026-10-09; 82964480 bytes).
TREE_TAR_SHA256 = "80f81c96208161f72a911f3d1f9dbdd58d83c878d4320846bfe5ec41b5d9fb74"
TREE_ORDER = "f310bff191f7bd31"  # the order of the Zen 1 host's extracted tree (its ext4), 2026-12-09

ROW_NOTES = {
    "sed-s": "launch context: sed's heap here is 27 pages for glibc under the kit's `sh -c`/`env` launch and 68-73 run "
             "directly (WL-NIGHTLY-1121), so the page-fault ratio depends on the launch form (run directly libniji "
             "static 105 vs glibc 136); about 22 pages of libniji heap remain in this form (WL-KITS-RED-CAUSES G3)",
}


def _norm(name):
    while name.startswith("./"):
        name = name[2:]
    return name.rstrip("/")


def tree_check(tar_path, tree):
    """(check, order) for an extracted tree: check is "match" when every non-directory entry of the tar (path, file
    content digest or link target) is in the tree and the tree holds no other one, "differs:N" (N paths differ) or "absent";
    order is a sha256 prefix of the tree's paths in the order the file system lists them (os.scandir)."""
    if not os.path.isfile(tar_path) or not os.path.isdir(tree):
        return "absent", "-"
    want = {}
    with tarfile.open(tar_path, "r:") as tf:
        members = tf.getmembers()
        digest = {_norm(m.name): hashlib.sha256(tf.extractfile(m).read()).hexdigest() for m in members if m.isfile()}
    for m in members:
        n = _norm(m.name)
        if m.isdir():
            continue
        if m.issym():
            want[n] = ("l", m.linkname)
        elif m.islnk():
            want[n] = ("f", digest.get(_norm(m.linkname)))
        elif m.isfile():
            want[n] = ("f", digest[n])
        else:
            want[n] = ("o",)
    have = {}
    order = hashlib.sha256()

    def walk(d, rel):
        with os.scandir(d) as it:
            for e in it:
                r = rel + e.name
                order.update(r.encode("utf-8", "surrogateescape") + b"\0")
                if e.is_symlink():
                    have[r] = ("l", os.readlink(e.path))
                elif e.is_dir(follow_symlinks=False):
                    walk(e.path, r + "/")
                elif e.is_file(follow_symlinks=False):
                    with open(e.path, "rb") as fh:
                        have[r] = ("f", hashlib.sha256(fh.read()).hexdigest())
                else:
                    have[r] = ("o",)

    walk(tree, "")
    n = sum(1 for p in set(want) | set(have) if want.get(p) != have.get(p))
    return ("match" if n == 0 else "differs:%d" % n), order.hexdigest()[:16]


def scope(cpu, inp):
    """The reasons this table is not the release verdict (empty: it is). cpu: the host row's model or None; inp: the
    input row's fields [sha256, check, order] or None."""
    why = []
    if cpu is None:
        why.append("host CPU not recorded")
    elif cpu != RELEASE_CPU:
        why.append("host CPU %s is not the release host's" % cpu)
    if inp is None or len(inp) < 3:
        why.append("input tree not recorded")
        return why
    sha, check, order = inp[:3]
    if sha != TREE_TAR_SHA256:
        why.append("tree.tar sha256 %s is not the pinned %s" % (sha[:16], TREE_TAR_SHA256[:16]))
    if check != "match":
        why.append("extracted tree %s against tree.tar" % check)
    if order != TREE_ORDER:
        why.append("directory order %s is not the pinned %s (another file system or extraction)" % (order, TREE_ORDER))
    return why


def num(x):
    try:
        return float(x)
    except ValueError:
        return float("nan")


def med(xs):
    xs = [x for x in xs if not math.isnan(x)]
    return statistics.median(xs) if xs else float("nan")


def geo(xs):
    xs = [x for x in xs if x > 0 and not math.isnan(x)]
    return math.exp(sum(math.log(x) for x in xs) / len(xs)) if xs else float("nan")


def load_known(path):
    """(workload, fingerprint) pairs of wl_known_diffs.tsv (header row workload, fingerprint, ...; # comments)."""
    known = set()
    if not os.path.exists(path):
        return known
    hdr = None
    for line in open(path):
        if line.startswith("#") or not line.strip():
            continue
        f = line.rstrip("\n").split("\t")
        if hdr is None:
            hdr = f
            continue
        r = dict(zip(hdr, f))
        known.add((r.get("workload"), r.get("fingerprint")))
    return known


def out_mark(w, md5, dfp, known):
    """The "out" column: SAME, KNOWN(sk,dk) or DIFF(s!,d=) (see the header)."""
    ref = md5.get((w, "glibc"))
    marks = []
    for col in ("static", "dynamic"):
        if md5.get((w, col)) == ref:
            marks.append("=")
        elif (w, dfp.get((w, col))) in known:
            marks.append("k")
        else:
            marks.append("!")
    if marks == ["=", "="]:
        return "SAME"
    return "%s(s%s,d%s)" % ("DIFF" if "!" in marks else "KNOWN", marks[0], marks[1])


def main(path, known_path):
    known = load_known(known_path)
    unexplained, allowed = [], []
    runs = defaultdict(lambda: defaultdict(list))   # (w, col) -> field -> values
    md5 = {}
    dfp = {}
    execs = defaultdict(dict)
    start = defaultdict(lambda: defaultdict(list))  # (prog, col) -> field -> values
    order = []
    cpu, inp = None, None
    for line in open(path):
        f = line.rstrip("\n").split("\t")
        if f[0] == "host" and len(f) >= 3 and f[1] == "cpu":
            cpu = f[2]
        elif f[0] == "input" and len(f) >= 3 and f[1] == "tree.tar":
            inp = f[2:]
        elif f[0] == "run":
            w, col = f[1], f[2]
            if w not in order:
                order.append(w)
            for k, v in zip(("iu", "ik", "pf", "tc", "wall"), f[4:9]):
                runs[(w, col)][k].append(num(v))
        elif f[0] == "md5":
            md5[(f[1], f[2])] = f[3]
        elif f[0] == "dfp":
            dfp[(f[1], f[2])] = f[3]
        elif f[0] == "exec":
            execs[f[1]][f[2]] = int(f[3])
        elif f[0] == "start":
            for k, v in zip(("iu", "ik", "pf"), f[4:7]):
                start[(f[1], f[2])][k].append(num(v))
    m = {key: {k: med(v) for k, v in d.items()} for key, d in runs.items()}
    s = {key: {k: med(v) for k, v in d.items()} for key, d in start.items()}

    print("Per start (`<prog> --version`, median of 3): instructions:u / page faults")
    print("%-8s %12s %12s %12s %8s %8s %8s" % ("prog", "glibc", "static", "dynamic", "pf g", "pf s", "pf d"))
    for p in sorted({k[0] for k in s}):
        r = [s.get((p, c), {}) for c in COLS]
        print("%-8s %12.0f %12.0f %12.0f %8.0f %8.0f %8.0f" % ((p,) + tuple(x.get("iu", float("nan")) for x in r) + tuple(x.get("pf", float("nan")) for x in r)))
    print()
    hdr = ("workload", "iu glibc", "iu static", "iu dyn", "s/g", "d/g", "d/s", "pf g", "pf s", "pf d", "pf s/g", "pf d/g",
           "tc s/g", "tc d/g", "starts", "start share", "dyn@g-start/g", "out")
    print("%-12s %13s %13s %13s %6s %6s %6s %7s %7s %7s %6s %6s %6s %6s %6s %6s %8s %s" % hdr)
    ratios = defaultdict(list)
    over = defaultdict(lambda: defaultdict(list))
    for w in order:
        g, st, dy = (m.get((w, c), {}) for c in COLS)
        r = {}
        for k in ("iu", "pf", "tc"):
            r["s" + k] = st.get(k, float("nan")) / g.get(k, float("nan"))
            r["d" + k] = dy.get(k, float("nan")) / g.get(k, float("nan"))
            ratios["s" + k].append(r["s" + k])
            ratios["d" + k].append(r["d" + k])
        nstarts = sum(execs[w].values())
        extra = sum(n * (s[(p, "dynamic")]["iu"] - s[(p, "static")]["iu"]) for p, n in execs[w].items() if (p, "dynamic") in s and (p, "static") in s)
        diff = dy["iu"] - st["iu"]
        share = extra / diff if diff > 0 else float("nan")
        excess = sum(n * (s[(p, "dynamic")]["iu"] - s[(p, "glibc")]["iu"]) for p, n in execs[w].items() if (p, "dynamic") in s and (p, "glibc") in s)
        atg = (dy["iu"] - excess) / g["iu"]
        ratios["datg"].append(atg)
        out = out_mark(w, md5, dfp, known)
        (unexplained if out.startswith("DIFF") else allowed if out.startswith("KNOWN") else []).append(w)
        for col, key in (("static", "s"), ("dynamic", "d")):
            for k in ("iu", "pf", "tc"):
                v = r[key + k]
                if v > 1.10:
                    over[(col, k)]["1.10"].append("%s %.3f" % (w, v))
                if v > 1.00:
                    over[(col, k)]["1.00"].append("%s %.3f" % (w, v))
        print("%-12s %13.0f %13.0f %13.0f %6.3f %6.3f %6.3f %7.0f %7.0f %7.0f %6.3f %6.3f %6.3f %6.3f %6d %6s %8.3f %s" % (
            w, g["iu"], st["iu"], dy["iu"], r["siu"], r["diu"], dy["iu"] / st["iu"], g["pf"], st["pf"], dy["pf"], r["spf"], r["dpf"],
            r["stc"], r["dtc"], nstarts, ("%.0f%%" % (100 * share)) if not math.isnan(share) else "-", atg, out))
        if w in ROW_NOTES:
            print("  note %s: %s" % (w, ROW_NOTES[w]))
    print()
    print("geomean over %d workloads (ratio to glibc): instructions:u static %.4f dynamic %.4f (dynamic at glibc's per-start cost %.4f); "
          "page faults static %.4f dynamic %.4f; task-clock (advisory) static %.4f dynamic %.4f" % (
              len(order), geo(ratios["siu"]), geo(ratios["diu"]), geo(ratios["datg"]), geo(ratios["spf"]), geo(ratios["dpf"]),
              geo(ratios["stc"]), geo(ratios["dtc"])))
    names = {"iu": "instructions:u", "pf": "page faults", "tc": "task-clock (advisory)"}
    for col in ("static", "dynamic"):
        for k in ("iu", "pf", "tc"):
            for lim in ("1.10", "1.00"):
                lst = over[(col, k)][lim]
                print("%-7s %-22s > %s: %2d  %s" % (col, names[k], lim, len(lst), ", ".join(lst)))
    print("output differs from glibc, unexplained (no wl_known_diffs.tsv row for its fingerprint): %d  %s"
          % (len(unexplained), ", ".join(unexplained)))
    print("output differs from glibc, known (wl_known_diffs.tsv): %d  %s" % (len(allowed), ", ".join(allowed)))
    # The nightly / release-candidate sweep (WL-DYNAMIC-GATE, D-X.141): the INVIOLABLE rule reported for both kits, the
    # held rows of validation/wl_holds.tsv not applied (the dynamic column's binding verdict is wl_count's).
    # The verdict is the release verdict only from the release host on the pinned input (D-X.207, header).
    why = scope(cpu, inp)
    print("release scope (D-X.207): host CPU %s; tree.tar sha256 %s; extracted tree %s; directory order %s: %s" % (
        cpu or "-", (inp[0][:16] if inp else "-"), (inp[1] if inp and len(inp) > 1 else "-"),
        (inp[2] if inp and len(inp) > 2 else "-"),
        "RELEASE VERDICT" if not why else "ADVISORY (%s; the release verdict is the %s host's on the pinned tree)"
        % ("; ".join(why), RELEASE_CPU)))
    for col, key in (("static", "s"), ("dynamic", "d")):
        bad = len(over[(col, "iu")]["1.10"]) + len(over[(col, "pf")]["1.10"])
        g = geo(ratios[key + "iu"])
        print("%-7s INVIOLABLE rule (rows <= 1.10x glibc in instructions:u and page faults, geomean instructions:u <= 1.00,"
              " no holds): %s (%d rows over 1.10, geomean %.4f)%s" % (col, "PASS" if bad == 0 and g <= 1.00 else "FAIL", bad, g,
                                                                     "" if not why else " [ADVISORY: not the release host or input]"))


if __name__ == "__main__":
    a = sys.argv[1:]
    if len(a) == 3 and a[0] == "--tree-check":
        print("%s\t%s" % tree_check(a[1], a[2]))
        sys.exit(0)
    if a == ["--pinned"]:
        print("cpu\t%s\nsha256\t%s\norder\t%s" % (RELEASE_CPU, TREE_TAR_SHA256, TREE_ORDER))
        sys.exit(0)
    kp = os.path.join(os.path.dirname(os.path.abspath(__file__)), "wl_known_diffs.tsv")
    if len(a) == 3 and a[1] == "--known":
        kp = a[2]
    elif len(a) != 1:
        sys.stderr.write("usage: wl_kits.py RAW.tsv [--known wl_known_diffs.tsv]\n")
        sys.exit(2)
    main(a[0], kp)
