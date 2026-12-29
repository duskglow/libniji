#!/usr/bin/env python3
"""Snapshot validation as one scripted job: run every step, then judge it against the previous snapshot.

The procedure of a snapshot story (build and stage the debs, the header rows and sweeps, fixincludes, the configure
diff, the package units and builds, the compiler units, start-up and the comparison with the previous snapshot) is
data: `steps.toml` lists each step, the host class it runs on, the kit script and arguments it runs, the steps it
needs and the rule its result must meet. The differences from the previous snapshot that are already explained are
data too: `allowed.toml`, changed only by a reviewed commit. The agent's part is reading the verdict and looking into
what it calls new.

Commands (see README.md):
  plan     list the steps, their host class, needs and state
  kit      copy the previous snapshot's job kit to this snapshot's kit dir on every host class (rsync -a, then an
           inventory check: every file, directory and symbolic link of the source is in the copy)
  lint     scan a kit for literal snapshot inputs (heads, serials, labels) and for bash syntax in sh scripts
  run      start every step whose needs have passed and that is not done for the same inputs; collect what ended;
           --wait repeats until nothing is left to start or wait for; --retry forces ended steps to start a new attempt
  verdict  judge the collected evidence against the previous snapshot's: verdict.json and report.txt
  ingest   turn a hand-run snapshot's jobrun logs into an evidence dir (so it can be the previous snapshot)

Inputs are parameters (head, serial, previous snapshot's state dir); jobs get them as SNAP_* variables and as
expanded arguments. No job script is ever rewritten.
"""
import argparse
import collections
import fnmatch
import hashlib
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
import time
import tomllib
from pathlib import Path

HERE = Path(__file__).resolve().parent
CHANGES = ("added", "removed", "rc", "row-added", "row-removed", "new-step", "gone-step")

# Result lines: the summary lines the kit's jobs print. A step may set its own `results` pattern.
DEFAULT_RESULTS = (r"^(=== |[\w.+-]+: (RESULT|TOTAL)\b|TOTAL |SUMMARY |RESULT |COUNT |KCOUNT |TWO-SIDE |"
                   r"header_check: |plants: \d+ plants:)")
# Masks applied to every result line before comparison: values that change with every snapshot by construction.
DEFAULT_MASKS = [
    (r"/tmp/tmp\.\w+", "/tmp/T"),
    (r"/home/[^/\s]+", "~"),
    (r"~/work/[^/\s]+", "<kit>"),
    (r"/(dev/shm|mnt/zram)/[^\s:]+", "<ram>"),
    (r"\b(release-snapshot|snap)-[\w.-]+", "<label>"),
    (r"\bRELEASE-SNAPSHOT-\w+", "<story>"),
    (r"2\.39\+niji[\w.~+-]+", "<version>"),
    (r"0\.0~snapshot[\w.~+-]+", "<version>"),
    (r"\b20\d\d-?\d\d-?\d\d\.\d+\b", "<serial>"),
    (r"\b[0-9a-f]{9,40}\b", "<sha>"),
    (r"-ref\d{3}\b", "-ref"),
    (r"\bp\d{3}\b", "p<n>"),
    (r"/\.build-id/[0-9a-f]{2}/", "/.build-id/XX/"),
]
KV = re.compile(r"(?<![\w.+-])([A-Za-z_][\w.+-]*)=(-?\d+)\b")
COND = re.compile(r"^\s*([\w.+-]+)\s*(==|!=|>=|<=|>|<)\s*(prev|-?\d+)\s*$")
RAM_FS = {"tmpfs", "ramfs"}
LOCAL = "local"  # a host class whose ssh target is this value runs on the driver's machine
HOST_ONLY = {"ssh", "logs", "jobrun"}  # host keys the driver uses itself, never passed to a job
# Comment lines that lint skips, by file suffix (shell, Python, TOML and lists use #).
COMMENT_PREFIX = {".c": ("//", "/*", "*"), ".h": ("//", "/*", "*"), ".cc": ("//", "/*", "*"),
                  ".cpp": ("//", "/*", "*"), ".hh": ("//", "/*", "*"), ".adb": ("--",), ".ads": ("--",)}


class Error(Exception):
    pass


# ----------------------------------------------------------------------------------------------- data files

def load_steps(path=HERE / "steps.toml"):
    """The step registry, in file order, each step with its defaults filled in."""
    data = tomllib.loads(Path(path).read_text())
    d = data.get("defaults", {})
    steps = collections.OrderedDict()
    for s in data.get("step", []):
        sid = s["id"]
        if sid in steps:
            raise Error(f"steps: duplicate id {sid}")
        unknown = set(s) - {"id", "area", "class", "script", "shell", "args", "env", "kind", "needs", "after", "blocking",
                            "pass", "results", "masks", "extract", "rows", "keep", "note", "report", "outputs"}
        if unknown:
            raise Error(f"steps: {sid}: unknown keys {sorted(unknown)}")
        st = {
            "id": sid, "area": s.get("area", "other"), "class": s["class"],
            "script": s.get("script", f"{sid}.sh"), "shell": s.get("shell", d.get("shell", "sh")),
            "args": list(s.get("args", [])), "env": dict(s.get("env", {})), "kind": s.get("kind", "test"),
            "needs": list(s.get("needs", d.get("needs", []) if sid not in d.get("roots", []) else [])),
            "blocking": bool(s.get("blocking", False)), "pass": list(s.get("pass", d.get("pass", ["rc == prev"]))),
            "results": s.get("results", DEFAULT_RESULTS), "masks": [tuple(m) for m in s.get("masks", [])],
            "extract": dict(s.get("extract", {})), "rows": s.get("rows"), "keep": list(s.get("keep", [])),
            "note": s.get("note", ""), "report": bool(s.get("report", False)),
            "outputs": list(s.get("outputs", [])),
            # after: order only (the step waits for these to end, whatever their rc; needs wants rc 0)
            "after": list(s.get("after", [])),
        }
        if st["shell"] not in ("sh", "bash", "python3", "none"):
            raise Error(f"steps: {sid}: shell {st['shell']!r} (sh, bash, python3 or none)")
        for c in st["pass"]:
            if not COND.match(c):
                raise Error(f"steps: {sid}: pass condition {c!r} is not '<key> <op> <int|prev>'")
        for _, pat in st["extract"].items():
            re.compile(pat)
        re.compile(st["results"])
        steps[sid] = st
    for st in steps.values():
        for n in st["needs"] + st["after"]:
            if n not in steps:
                raise Error(f"steps: {st['id']}: needs unknown step {n}")
    order(steps)  # rejects a cycle
    return steps


def order(steps):
    """Steps in an order where every step follows its needs (file order otherwise); a cycle is an error."""
    done, out, busy = set(), [], set()

    def visit(sid):
        if sid in done:
            return
        if sid in busy:
            raise Error(f"steps: needs cycle through {sid}")
        busy.add(sid)
        for n in steps[sid]["needs"] + steps[sid].get("after", []):
            visit(n)
        busy.discard(sid)
        done.add(sid)
        out.append(sid)

    for sid in steps:
        visit(sid)
    return out


def load_allowed(path=HERE / "allowed.toml"):
    data = tomllib.loads(Path(path).read_text())
    out, ids = [], set()
    for a in data.get("allow", []):
        for k in ("id", "steps", "change", "text", "reason"):
            if k not in a:
                raise Error(f"allowed: entry {a.get('id', '?')} lacks {k}")
        if a["id"] in ids:
            raise Error(f"allowed: duplicate id {a['id']}")
        ids.add(a["id"])
        ch = a["change"].split("|")
        if any(c not in CHANGES + ("any",) for c in ch):
            raise Error(f"allowed: {a['id']}: change {a['change']!r}")
        out.append({**a, "_steps": re.compile(a["steps"]), "_text": re.compile(a["text"]), "_change": set(ch),
                    "_serial": re.compile(a["serial"]) if "serial" in a else None})
    return out


# ----------------------------------------------------------------------------------------------- judging

def mask_line(line, masks):
    for pat, rep in list(masks) + DEFAULT_MASKS:
        line = re.sub(pat, rep, line)
    return line.rstrip()


PRODUCT = re.compile(r"\bp(\d{3})\b")
DEFAULT_RX = re.compile(DEFAULT_RESULTS)


def result_lines(text, step):
    """The step's numbers' lines (its result lines and the default summary lines, raw) and its compared lines
    (masked). A job that measures several product builds (p233 = the previous snapshot's, p234 = this one's) names
    them pNNN; only the newest one's lines are compared, as p<n>: the older ones were judged by the previous run."""
    pat = re.compile(step["results"])
    lines = text.splitlines()
    nums = [l for l in lines if pat.search(l) or DEFAULT_RX.search(l)]
    ids = sorted({int(m) for m in PRODUCT.findall(text)})
    raw = [l for l in lines if pat.search(l)]
    if len(ids) > 1:
        old = {f"p{i}" for i in ids[:-1]}
        raw = [l for l in raw if not (set("p" + m for m in PRODUCT.findall(l)) & old)]
    return nums, [mask_line(l, step["masks"]) for l in raw]


def values(text, lines, step, rc):
    """The numbers a step's rule can test: rc, every key=value on a result line, and the step's `extract` patterns
    over the whole log (the last match wins)."""
    v = {}
    for l in lines:
        for k, n in KV.findall(l):
            v[k] = int(n)
    for k, pat in step["extract"].items():
        rx = re.compile(pat, re.M)
        found = rx.findall(text)
        if rx.groups == 0:
            v[k] = len(found)
        elif found:
            last = found[-1]
            v[k] = int(last[0] if isinstance(last, tuple) else last)
    if rc is not None:
        v["rc"] = rc
    return v


def check(conds, cur, prev):
    """Each failed condition, as text. A missing value fails: a job that printed no result (an empty or NODATA run)
    must not pass."""
    bad = []
    for c in conds:
        key, op, want = COND.match(c).groups()
        if key not in cur:
            bad.append(f"{key}: no value in the log ({c})")
            continue
        if want == "prev":
            if prev is None:
                continue  # a step new since the previous snapshot: its new-step difference is judged instead
            if key not in prev:
                bad.append(f"{key}: no previous value to compare ({c})")
                continue
            w = prev[key]
        else:
            w = int(want)
        x = cur[key]
        ok = {"==": x == w, "!=": x != w, ">=": x >= w, "<=": x <= w, ">": x > w, "<": x < w}[op]
        if not ok:
            bad.append(f"{key}={x}, wanted {op} {w}" + (" (previous)" if want == "prev" else ""))
    return bad


def read_rows(path, key_cols):
    rows = set()
    p = Path(path)
    if not p.is_file():
        return None
    lines = p.read_text(errors="replace").splitlines()
    for l in lines[1:]:
        f = l.split("\t")
        if len(f) > max(key_cols):
            rows.add("\t".join(f[i] for i in key_cols))
    return rows


def classify(diff, allowed, serial=None):
    for a in allowed:
        if a["_steps"].search(diff["step"]) and ("any" in a["_change"] or diff["change"] in a["_change"]) \
                and a["_text"].search(diff["text"]) \
                and (a["_serial"] is None or (serial is not None and a["_serial"].search(serial))):
            return {**diff, "class": "recorded", "allowed": a["id"], "reason": a["reason"]}
    return {**diff, "class": "new", "allowed": None, "reason": None}


def load_evidence(state):
    """{step id: {"rc", "log", "label", "files": dir}} from a state dir."""
    ev = {}
    sd = Path(state) / "steps"
    if not sd.is_dir():
        return ev
    for f in sorted(sd.glob("*.json")):
        s = json.loads(f.read_text())
        if s.get("ended"):
            d = Path(state) / "evidence" / s["id"]
            log = d / "log"
            ev[s["id"]] = {"rc": s.get("rc"), "label": s.get("label"), "dir": d,
                           "log": log if log.is_file() else None, "wall": s.get("wall"),
                           "missing": s.get("missing") or [],
                           "start": s.get("start"), "end": s.get("end")}
    return ev


def judge(steps, cur, prev, allowed, serial=None):
    """Per-step status and every difference from the previous snapshot, classed."""
    out_steps, diffs = [], []
    for sid, st in steps.items():
        c = cur.get(sid)
        p = prev.get(sid) if prev is not None else None
        rec = {"id": sid, "area": st["area"], "class": st["class"], "blocking": st["blocking"]}
        if c is None:
            out_steps.append({**rec, "status": "not-run", "why": ["no evidence"], "evidence": None})
            continue
        ctext = c["log"].read_text(errors="replace") if c["log"] else ""
        craw, clines = result_lines(ctext, st)
        cv = values(ctext, craw, st, c["rc"])
        pv, plines = None, None
        if p is not None:
            ptext = p["log"].read_text(errors="replace") if p["log"] else ""
            praw, plines = result_lines(ptext, st)
            pv = values(ptext, praw, st, p["rc"])
        why = check(st["pass"], cv, pv)
        if c["log"] is None:
            why.insert(0, "no log")
        if c.get("missing"):
            why.append("missing outputs: " + ", ".join(c["missing"]))
        out_steps.append({**rec, "status": "fail" if why else "pass", "why": why, "label": c["label"],
                          "rc": c["rc"], "evidence": str(c["dir"]), "values": cv})
        if prev is None:
            continue
        if p is None:
            diffs.append({"step": sid, "change": "new-step", "text": f"{sid}: no previous run"})
            continue
        if c["rc"] != p["rc"]:
            diffs.append({"step": sid, "change": "rc", "text": f"rc {p['rc']} -> {c['rc']}"})
        if st["report"]:
            # The job compares with the previous snapshot itself: each of its result lines is a difference.
            for l in clines:
                diffs.append({"step": sid, "change": "added", "text": l})
            continue
        cc, pc = collections.Counter(clines), collections.Counter(plines)
        for l in sorted((pc - cc).elements()):
            diffs.append({"step": sid, "change": "removed", "text": l})
        for l in sorted((cc - pc).elements()):
            diffs.append({"step": sid, "change": "added", "text": l})
        if st["rows"]:
            r = st["rows"]
            cr = read_rows(c["dir"] / r["file"], r["key"])
            pr = read_rows(p["dir"] / r["file"], r["key"])
            if cr is None:
                out_steps[-1]["status"] = "fail"
                out_steps[-1]["why"].append(f"no {r['file']} kept")
            elif pr is None:
                diffs.append({"step": sid, "change": "row-added", "text": f"{r['file']}: no previous rows"})
            else:
                for row in sorted(pr - cr):
                    diffs.append({"step": sid, "change": "row-removed", "text": row})
                for row in sorted(cr - pr):
                    diffs.append({"step": sid, "change": "row-added", "text": row})
    if prev is not None:
        for sid in prev:
            if sid in steps and sid not in cur:
                diffs.append({"step": sid, "change": "gone-step", "text": f"{sid}: ran at the previous snapshot"})
    return out_steps, [classify(d, allowed, serial) for d in diffs]


def verdict(head, out_steps, diffs):
    stop = []
    for s in out_steps:
        if s["blocking"] and s["status"] != "pass":
            stop.append(s["id"])
    for d in diffs:
        if d["class"] == "new" and d["step"] not in stop:
            stop.append(d["step"])
    return f"SNAPSHOT-READY {head}" if not stop else "NOT-READY: " + ", ".join(stop)


def report(v, params, out_steps, diffs):
    n = collections.Counter(s["status"] for s in out_steps)
    lines = [v, f"head {params.get('head')} serial {params.get('serial')} previous {params.get('prev_serial')}",
             f"steps: {n['pass']} pass, {n['fail']} fail, {n['not-run']} not run; differences: "
             f"{sum(d['class'] == 'new' for d in diffs)} new, {sum(d['class'] == 'recorded' for d in diffs)} recorded"]
    for s in out_steps:
        if s["status"] != "pass" and (s["blocking"] or s["status"] == "fail"):
            tag = "BLOCKING" if s["blocking"] else "advisory"
            lines.append(f"{s['status'].upper()} {tag} {s['id']}: {'; '.join(s['why'])} [{s.get('evidence')}]")
    for d in diffs:
        if d["class"] == "new":
            lines.append(f"NEW {d['step']} {d['change']}: {d['text']}")
    rec = collections.Counter((d["allowed"], d["reason"]) for d in diffs if d["class"] == "recorded")
    for (aid, why), k in sorted(rec.items()):
        lines.append(f"recorded {aid} x{k}: {why}")
    return "\n".join(lines) + "\n"


def cmd_verdict(a):
    steps = load_steps(a.steps)
    allowed = load_allowed(a.allowed)
    params = json.loads((Path(a.state) / "params.json").read_text())
    prev_dir = a.prev or params.get("prev_state")
    cur = load_evidence(a.state)
    prev = load_evidence(prev_dir) if prev_dir else None
    if prev_dir:
        params["prev_serial"] = json.loads((Path(prev_dir) / "params.json").read_text()).get("serial")
    out_steps, diffs = judge(steps, cur, prev, allowed, params.get("serial"))
    v = verdict(params["head"], out_steps, diffs)
    starts = [e["start"] for e in cur.values() if isinstance(e.get("start"), (int, float))]
    ends = [e["end"] for e in cur.values() if isinstance(e.get("end"), (int, float))]
    doc = {"verdict": v, "params": params, "steps": out_steps, "differences": diffs,
           "wall_s": (max(ends) - min(starts)) if starts and ends else None,
           "job_s": sum(e["wall"] for e in cur.values() if isinstance(e.get("wall"), (int, float)))}
    (Path(a.state) / "verdict.json").write_text(json.dumps(doc, indent=1, default=str) + "\n")
    text = report(v, params, out_steps, diffs)
    (Path(a.state) / "report.txt").write_text(text)
    sys.stdout.write(text)
    return 0 if v.startswith("SNAPSHOT-READY") else 1


# ----------------------------------------------------------------------------------------------- kit checks

BASHISMS = [
    (re.compile(r"<\(|>\("), "process substitution"),
    (re.compile(r"(^|[\s;&|(!])\[\[\s"), "[[ ]]"),
    (re.compile(r"^\s*function\s+\w+"), "function keyword"),
    (re.compile(r"\$\{\w+//|\$\{\w+/[^}]*/|\$\{\w+:(\d| -\d)"), "bash parameter expansion"),
    (re.compile(r"&>"), "&> redirection"),
    (re.compile(r"\bset -o pipefail\b"), "pipefail"),
    (re.compile(r"^\s*(source)\s"), "source"),
]
LITERALS = [
    (re.compile(r"\b(release-snapshot|rs)-?1\d{3}[a-z]\b|\bRELEASE-SNAPSHOT-1\d{3}[A-Z]\b"), "a run's story or label"),
    (re.compile(r"-ref\d{3}\b"), "a previous snapshot's label suffix"),
    (re.compile(r"(?<!\d)20\d{6}\.\d+\b|(?<!\d)20\d\d-\d\d-\d\d\.\d+\b"), "a serial"),
]


def dollar_quote(code):
    """Whether a line uses $'...' quoting: a $' outside single quotes (inside them, '...$' is a regex anchor at the
    end of a quoted string)."""
    sq = dq = False
    for i, c in enumerate(code):
        if sq:
            sq = c != "'"
        elif c == "\\":
            continue
        elif c == '"':
            dq = not dq
        elif c == "'" and not dq:
            if i and code[i - 1] == "$" and (i < 2 or code[i - 2] != "\\"):
                return True
            sq = True
    return False


def bashisms(text):
    hits = []
    for i, l in enumerate(text.splitlines(), 1):
        code = l.split("#", 1)[0] if not l.lstrip().startswith("#!") else ""
        for pat, what in BASHISMS:
            if pat.search(code):
                hits.append((i, what))
        if dollar_quote(code):
            hits.append((i, "$'...' quoting"))
    return hits


def lint_kit(root, forbid=(), sh_scripts=None, exclude=()):
    """Problems in a kit dir: literal snapshot inputs in any text file outside logs-* (a copy that a substitution
    must rewrite is how a label list kept the previous run's labels), and bash syntax in a script run with sh."""
    root = Path(root)
    probs = []
    pats = list(LITERALS) + [(re.compile(re.escape(f)), "a head or input given with --forbid") for f in forbid if f]
    for p in sorted(root.rglob("*")):
        rel = p.relative_to(root)
        # An exclude names a top-level entry or a deeper path (g14/src: an input source tree), as a glob.
        if any(fnmatch.fnmatch("/".join(rel.parts[:i]), e) for e in exclude for i in range(1, len(rel.parts) + 1)):
            continue
        if rel.parts and rel.parts[0].startswith("logs-") or p.is_symlink() or not p.is_file():
            continue
        if p.stat().st_size > 2 << 20:
            continue
        try:
            text = p.read_text()
        except (UnicodeDecodeError, OSError):
            continue
        skip = ("#",) + COMMENT_PREFIX.get(p.suffix, ())
        for i, l in enumerate(text.splitlines(), 1):
            if l.lstrip().startswith(skip):
                continue
            for pat, what in pats:
                if pat.search(l):
                    probs.append(f"{rel}:{i}: literal input ({what}); take it from a SNAP_* variable")
                    break
        if p.suffix == ".sh":
            for i, l in enumerate(text.splitlines(), 1):
                if re.search(r"\bjobrun\b", l.split("#", 1)[0]):
                    probs.append(f"{rel}:{i}: starts a job from a job script (jobrun ends a parent's waiting "
                                 "subshells); the driver starts each step")
                    break
        if p.suffix == ".sh" and (sh_scripts is None or str(rel) in sh_scripts):
            first = text.split("\n", 1)[0]
            if "bash" in first:
                if sh_scripts is not None:
                    probs.append(f"{rel}: a bash script run with sh")
                continue
            for i, what in bashisms(text):
                probs.append(f"{rel}:{i}: {what} in a script run with sh")
    return probs


def inventory(root, exclude=()):
    """{relative path: kind} for every entry under root (kind 'd', 'f' or 'l -> target'), skipping excluded
    top-level names (glob patterns)."""
    root = Path(root)
    inv = {}
    for dirpath, dirnames, filenames in os.walk(root, followlinks=False):
        for name in dirnames + filenames:
            p = Path(dirpath) / name
            rel = str(p.relative_to(root))
            top = rel.split("/", 1)[0]
            if any(fnmatch.fnmatch(top, e) for e in exclude):
                continue
            if p.is_symlink():
                inv[rel] = "l -> " + os.readlink(p)
            elif p.is_dir():
                inv[rel] = "d"
            else:
                inv[rel] = "f"
    return inv


def copy_kit(src, dst, exclude=()):
    """Copy a kit with rsync -a (links stay links, every directory including logs-* comes along), then prove it:
    the copy's inventory must equal the source's. Returns the list of mismatches (empty on success)."""
    if Path(dst).exists() and any(Path(dst).iterdir()):
        raise Error(f"kit: {dst} exists and is not empty")
    Path(dst).mkdir(parents=True, exist_ok=True)
    cmd = ["rsync", "-a"] + [f"--exclude=/{e}" for e in exclude] + [f"{src}/", f"{dst}/"]
    subprocess.run(cmd, check=True)
    return inventory_diff(inventory(src, exclude), inventory(dst, exclude))


def inventory_diff(a, b):
    out = []
    for k in sorted(set(a) | set(b)):
        if a.get(k) != b.get(k):
            out.append(f"{k}: source {a.get(k, 'missing')}, copy {b.get(k, 'missing')}")
    return out


def is_ram_path(path, mounts_text):
    """Whether path is on a RAM file system (tmpfs, ramfs or a zram device), from /proc/mounts' text."""
    best, ram = "", False
    path = os.path.abspath(path)
    for l in mounts_text.splitlines():
        f = l.split()
        if len(f) < 3:
            continue
        mnt = f[1].replace("\\040", " ")
        if (path == mnt or path.startswith(mnt.rstrip("/") + "/")) and len(mnt) >= len(best):
            best, ram = mnt, f[2] in RAM_FS or f[0].startswith("/dev/zram")
    return ram


MOUNTS = "/proc/mounts"


def need_disk(path):
    try:
        mounts = Path(MOUNTS).read_text()
    except OSError:
        return
    if is_ram_path(path, mounts):
        raise Error(f"{path} is on a RAM file system; evidence is kept on disk (a RAM sweep would remove it)")


# ----------------------------------------------------------------------------------------------- running

def serial_parts(serial):
    m = re.fullmatch(r"(\d{4})-(\d\d)-(\d\d)\.(\d+)", serial)
    if not m:
        raise Error(f"serial {serial!r} is not YYYY-MM-DD.N")
    y, mo, d, n = m.groups()
    return {"serial": serial, "date": y + mo + d, "serial_compact": f"{y}{mo}{d}.{n}", "serial_n": n}


def job_vars(params, step, host, attempt):
    v = {k: str(x) for k, x in params.items() if isinstance(x, (str, int))}
    v.update({"id": step["id"], "attempt": str(attempt), "label": label(params, step["id"], attempt)})
    v.update({k: expand(str(x), v) for k, x in host.items() if k in ("kit", "ram", "role", "prev_kit")})
    # Any other string key of the class (a peer address a pull reads, say) reaches the job as SNAP_<KEY>.
    v.update({k: expand(x, v) for k, x in host.items() if isinstance(x, str) and k not in v and k not in HOST_ONLY})
    return v


def peer_vars(params, hosts):
    """Each class's ssh target, kit and ram dir as ssh_<class>, kit_<class> and ram_<class> ('-' becomes '_'):
    what agent-side steps (relay, cdiff-gather) need to copy between host classes."""
    base = {k: str(x) for k, x in params.items() if isinstance(x, (str, int))}
    out = {}
    for cls, h in hosts.items():
        n = cls.replace("-", "_")
        out["ssh_" + n] = h["ssh"]
        out["kit_" + n] = expand(h["kit"], base)
        out["ram_" + n] = expand(h["ram"], base)
    return out


class Strict(dict):
    def __missing__(self, k):
        raise Error(f"unknown parameter {{{k}}}")


def expand(s, v):
    return s.format_map(Strict(v))


def label(params, sid, attempt):
    return f"{params['prefix']}-{sid}-{attempt}"


def inputs_hash(params, step, need_hashes):
    core = {k: params.get(k) for k in ("head", "serial", "prev_head", "prev_serial")}
    keep = {k: step[k] for k in ("class", "script", "shell", "args", "env", "kind", "keep")}
    blob = json.dumps({"p": core, "s": keep, "n": need_hashes}, sort_keys=True)
    return hashlib.sha256(blob.encode()).hexdigest()[:16]


def job_command(step, v):
    env = {"SNAP_" + k.upper(): x for k, x in v.items()}
    env.update({k: expand(x, v) for k, x in step["env"].items()})
    args = [expand(x, v) for x in step["args"]]
    if step["shell"] == "none":
        inner = [expand(step["script"], v)] + args
    else:
        inner = [step["shell"], expand(step["script"], v)] + args
    run = "cd " + shlex.quote(v["kit"]) + " && exec env " + " ".join(
        shlex.quote(f"{k}={x}") for k, x in sorted(env.items())) + " " + " ".join(shlex.quote(x) for x in inner)
    return run


class Ssh:
    """The transport: one ssh target per host class (from the hosts file, which stays outside the repo)."""

    def __init__(self, hosts):
        self.hosts = hosts

    def sh(self, cls, cmd, inp=None):
        h = self.hosts[cls]
        # ssh = "local": the class is the machine the driver runs on (the agent side, which reaches every host; the
        # relay between hosts that cannot reach each other runs there).
        # (bash, as the hosts' login shells run an ssh command: dash execs the last command of a background list,
        # which would hide a start that keeps the session open)
        argv = ["bash", "-c", cmd] if h["ssh"] == LOCAL else ["ssh", "-o", "BatchMode=yes", h["ssh"], cmd]
        r = subprocess.run(argv, input=inp, capture_output=True, text=True)
        return r.returncode, r.stdout + r.stderr

    def fetch(self, cls, remote, local):
        Path(local).parent.mkdir(parents=True, exist_ok=True)
        h = self.hosts[cls]
        src = os.path.expanduser(remote) if h["ssh"] == LOCAL else f"{h['ssh']}:{remote}"
        r = subprocess.run(["rsync", "-a", src, str(local)], capture_output=True, text=True)
        return r.returncode, r.stdout + r.stderr


def poll_rows(text, labels):
    """{label: (rc, start, end, wall)} from jobs.tsv text, the last row of each label."""
    want, out = set(labels), {}
    for l in text.splitlines():
        f = l.split("\t")
        if len(f) > 5 and f[0] in want:
            try:
                out[f[0]] = (int(f[4]), f[2], f[3], float(f[5]))
            except ValueError:
                continue
    return out


def stamp_path(state, sid):
    return Path(state) / "steps" / f"{sid}.json"


def read_stamp(state, sid):
    p = stamp_path(state, sid)
    return json.loads(p.read_text()) if p.is_file() else None


def write_stamp(state, s):
    p = stamp_path(state, s["id"])
    p.parent.mkdir(parents=True, exist_ok=True)
    tmp = p.with_suffix(".tmp")
    tmp.write_text(json.dumps(s, indent=1) + "\n")
    tmp.replace(p)


def plan_state(steps, params, state, retry=()):
    """For each step: (state, hash, stamp). state is done-pass, done-fail, running, ready, blocked or waiting."""
    res, hashes = {}, {}
    for sid in order(steps):
        st = steps[sid]
        after = st.get("after", [])
        nh = {n: hashes.get(n) for n in st["needs"] + after}
        h = inputs_hash(params, st, nh)
        hashes[sid] = h
        s = read_stamp(state, sid)
        if s and s.get("inputs") == h:
            if s.get("ended"):
                if sid not in retry:
                    ok = s.get("rc") == 0 and not s.get("missing")
                    res[sid] = ("done-pass" if ok else "done-fail", h, s)
                    continue
            else:
                res[sid] = ("running", h, s)
                continue
        needs = [res[n][0] for n in st["needs"]]
        ends = [res[n][0] for n in after]
        if any(x in ("done-fail", "blocked") for x in needs) or "blocked" in ends:
            res[sid] = ("blocked", h, s)
        elif all(x == "done-pass" for x in needs) and all(x in ("done-pass", "done-fail") for x in ends):
            res[sid] = ("ready", h, s)
        else:
            res[sid] = ("waiting", h, s)
    return res


def prev_wall(params, sid):
    """The step's wall seconds in the previous snapshot (0 if unknown): ready steps start longest first, so a capped
    class does not leave its longest step (the configure diff) queued behind short ones. A sharded step (<base>-<k>)
    absent from the previous snapshot falls back to the max wall time of sibling <base>-* shards, else <base>."""
    if not params.get("prev_state"):
        return 0.0
    s = read_stamp(params["prev_state"], sid)
    if s is None:
        m = re.fullmatch(r"(.+)-\d+", sid)
        if m:
            base = m.group(1)
            sd = Path(params["prev_state"]) / "steps"
            sibs = []
            if sd.is_dir():
                sib_rx = re.compile(re.escape(base) + r"-\d+")
                for p in sd.glob(f"{base}-*.json"):
                    if sib_rx.fullmatch(p.stem):
                        st = read_stamp(params["prev_state"], p.stem)
                        if st and st.get("wall") is not None:
                            sibs.append(float(st["wall"]))
            if sibs:
                return max(sibs)
            s = read_stamp(params["prev_state"], base)
    return float((s or {}).get("wall") or 0)


def tick(steps, params, hosts, state, transport, only=None, log=None, retry=None):
    """One pass: collect ended jobs, start ready ones. Returns the count of steps still running or waiting."""
    log = log or (lambda m: print(m, flush=True))  # a detached run's log file shows each line as it happens
    retry_set = retry if isinstance(retry, set) else set(retry or ())
    ps = plan_state(steps, params, state, retry_set)
    running = [(sid, s) for sid, (k, _, s) in ps.items() if k == "running"]
    retry_set.difference_update(sid for sid, _ in running)
    by_cls = collections.defaultdict(list)
    for sid, s in running:
        by_cls[steps[sid]["class"]].append((sid, s))
    for cls, items in by_cls.items():
        logs = hosts[cls].get("logs", "~/logs")
        rc, text = transport.sh(cls, "cat " + logs + "/jobs.tsv")
        rows = poll_rows(text, [s["label"] for _, s in items]) if rc == 0 else {}
        for sid, s in items:
            if s["label"] not in rows:
                continue
            jrc, start, end, wall = rows[s["label"]]
            ev = Path(state) / "evidence" / sid
            if ev.exists():
                shutil.rmtree(ev)
            frc, out = transport.fetch(cls, f"{logs}/{s['label']}.log", ev / "log")
            v = job_vars(params, steps[sid], hosts[cls], s["attempt"])
            for k in steps[sid]["keep"]:
                krc, kout = transport.fetch(cls, expand(k, v), ev / Path(expand(k, v)).name)
                if krc != 0:
                    log(f"keep: {sid}: {expand(k, v)}: {kout.strip()[:200]}")
            missing = []
            outs = [expand(o, v) for o in steps[sid]["outputs"]]
            if outs and jrc == 0:
                # A step's declared outputs must exist and be non-empty when it ends rc 0 (a pull that never pulled
                # tree.tgz ended rc 0): otherwise it failed, and the steps that need it do not start.
                q = " ".join(shlex.quote(o) for o in outs)
                orc, oout = transport.sh(cls, f'for f in {q}; do [ -s "$f" ] || echo "MISSING $f"; done')
                missing = [l[len("MISSING "):] for l in oout.splitlines() if l.startswith("MISSING ")]
                if orc != 0 and not missing:
                    missing = [f"output check failed: {oout.strip()[:100]}"]
            s.update({"ended": True, "rc": jrc, "start": _num(start), "end": _num(end), "wall": wall,
                      "fetched": frc == 0, "missing": missing})
            write_stamp(state, s)
            log(f"ended {sid} {s['label']} rc={jrc} wall={wall:.0f}s" + (f" MISSING {missing}" if missing else ""))
    ps = plan_state(steps, params, state, retry_set)
    left = 0
    # A class's `jobs` (hosts file) caps the steps running there at once; the rest start on a later tick.
    busy = collections.Counter(steps[sid]["class"] for sid, (k, _, _) in ps.items() if k == "running")
    for sid in sorted(order(steps), key=lambda x: -prev_wall(params, x)):
        k, h, s = ps[sid]
        if k in ("running", "waiting"):
            left += 1
        if k != "ready" or (only and sid not in only):
            continue
        st = steps[sid]
        cap = hosts[st["class"]].get("jobs")
        if cap is not None and busy[st["class"]] >= int(cap):
            left += 1
            continue
        busy[st["class"]] += 1
        attempt = (s or {}).get("attempt", 0) + 1
        v = job_vars(params, st, hosts[st["class"]], attempt)
        jobrun = hosts[st["class"]].get("jobrun", "~/bin/jobrun")
        inner = job_command(st, v)
        # Only the job is put in the background, with its own redirections: `a && b >/dev/null &` backgrounds a
        # subshell that keeps the ssh session's output open, so ssh (and the driver) waited for each job to end.
        cmd = (f"mkdir -p {shlex.quote(v['ram'])} && {{ setsid nohup {jobrun} {shlex.quote(v['label'])} "
               f"{shlex.quote(st['kind'])} -- sh -c {shlex.quote(inner)} </dev/null >/dev/null 2>&1 & }}")
        rc, out = transport.sh(st["class"], cmd)
        if rc != 0:
            log(f"start failed {sid}: {out.strip()[:200]}")
            continue
        write_stamp(state, {"id": sid, "inputs": h, "attempt": attempt, "label": v["label"], "ended": False,
                            "class": st["class"], "started_at": time.time()})
        retry_set.discard(sid)
        log(f"started {sid} {v['label']}")
        left += 1
    return left


def _num(x):
    """A jobs.tsv time (ISO 8601 UTC, as jobrun writes it, or epoch seconds) as epoch seconds; None if neither."""
    try:
        return float(x)
    except (TypeError, ValueError):
        pass
    try:
        import datetime
        return datetime.datetime.strptime(str(x), "%Y-%m-%dT%H:%M:%SZ").replace(tzinfo=datetime.timezone.utc).timestamp()
    except ValueError:
        return None


def load_hosts(path):
    h = tomllib.loads(Path(path).read_text()).get("class", {})
    for cls, d in h.items():
        for k in ("ssh", "kit", "ram"):
            if k not in d:
                raise Error(f"hosts: class {cls} lacks {k}")
    return h


def make_params(a):
    head = a.head
    if not re.fullmatch(r"[0-9a-f]{40}", head):
        raise Error("--head: the full 40-hex commit id")
    p = {"head": head, "head12": head[:12], "head9": head[:9], **serial_parts(a.serial)}
    if a.epoch is not None:
        p["epoch"] = a.epoch
    else:
        r = subprocess.run(["git", "-C", str(HERE), "show", "-s", "--format=%ct", head], capture_output=True,
                           text=True)
        if r.returncode != 0:
            raise Error(f"--head {head}: not in this repository (give --epoch)")
        p["epoch"] = int(r.stdout.strip())
    p["prefix"] = a.prefix or f"snap-{p['serial_compact'].replace('.', '-')}"
    if a.prev:
        pp = json.loads((Path(a.prev) / "params.json").read_text())
        p.update({"prev_state": str(Path(a.prev).resolve()), "prev_head": pp["head"], "prev_serial": pp["serial"],
                  "prev_prefix": pp["prefix"], "prev_head12": pp["head"][:12], "prev_head9": pp["head"][:9]})
        p.update({"prev_" + k: x for k, x in serial_parts(pp["serial"]).items() if k != "serial"})
    return p


def open_state(a):
    """The state dir with its params; the inputs of an existing state dir must match (no silent mixing)."""
    need_disk(a.state)
    p = make_params(a)
    f = Path(a.state) / "params.json"
    if f.is_file():
        old = json.loads(f.read_text())
        for k in ("head", "serial", "prev_head", "prev_serial", "prefix"):
            if old.get(k) != p.get(k):
                raise Error(f"{a.state}: holds {k}={old.get(k)}, not {p.get(k)}; use a new state dir")
    else:
        Path(a.state).mkdir(parents=True, exist_ok=True)
        f.write_text(json.dumps(p, indent=1) + "\n")
    return p


def check_ram_dirs(hosts, transport):
    """Every class's job scratch dir is on a RAM file system: the configure diff run on a disk dir was disk-bound
    (1.1 packages a minute). What a step must keep is copied to the state dir, which is on disk."""
    for cls, h in hosts.items():
        rc, mounts = transport.sh(cls, "cat /proc/mounts")
        if rc != 0 or not is_ram_path(h["ram"], mounts):
            raise Error(f"hosts: class {cls}: ram {h['ram']} is not on a RAM file system (job scratch runs in RAM; "
                        "results are kept on disk in the state dir)")


def cmd_plan(a):
    steps = load_steps(a.steps)
    p = open_state(a)
    ps = plan_state(steps, p, a.state)
    for sid in order(steps):
        k, h, s = ps[sid]
        st = steps[sid]
        print(f"{sid:18} {st['class']:11} {k:9} {'B' if st['blocking'] else '-'} needs={','.join(st['needs']) or '-'}"
              f"{' label=' + s['label'] if s else ''}")
    return 0


def parse_step_ids(spec, steps, flag):
    ids = set(spec.split(","))
    for sid in sorted(ids):
        if sid not in steps:
            raise Error(f"{flag}: unknown step {sid}")
    return ids


def cmd_run(a):
    steps = load_steps(a.steps)
    only = parse_step_ids(a.only, steps, "--only") if a.only is not None else None
    retry = parse_step_ids(a.retry, steps, "--retry") if a.retry is not None else set()
    p = open_state(a)
    hosts = load_hosts(a.hosts)
    missing = {st["class"] for st in steps.values()} - set(hosts)
    if missing:
        raise Error(f"hosts: no entry for classes {sorted(missing)}")
    if only:
        steps = collections.OrderedDict((k, v) for k, v in steps.items() if k in only)
        for v in steps.values():
            v["needs"] = [n for n in v["needs"] if n in only]
            v["after"] = [n for n in v["after"] if n in only]
    retry = {sid for sid in retry if sid in steps and (read_stamp(a.state, sid) or {}).get("ended")}
    tr = Ssh(hosts)
    for cls, h in hosts.items():
        # A quoted "~/x" is never expanded by the remote shell: resolve it against that host's $HOME once.
        if any(isinstance(x, str) and x.startswith("~/") for x in h.values()):
            rc, home = tr.sh(cls, 'printf %s "$HOME"')
            if rc != 0 or not home.startswith("/"):
                raise Error(f"hosts: class {cls}: cannot read $HOME ({home.strip()[:100]})")
            for k, x in list(h.items()):
                if isinstance(x, str) and x.startswith("~/") and k != "ssh":
                    h[k] = home + x[1:]
    check_ram_dirs(hosts, tr)
    p.update(peer_vars(p, hosts))
    while True:
        left = tick(steps, p, hosts, a.state, tr, only, retry=retry)
        if not a.wait or left == 0:
            print(f"run: {left} step(s) running or waiting")
            return 0 if left == 0 else 3
        time.sleep(a.interval)


def cmd_kit(a):
    excl = a.exclude or []
    probs = copy_kit(a.src, a.dst, excl)
    for x in probs:
        print("kit: MISMATCH " + x)
    inv = inventory(a.dst, excl)
    print(f"kit: {sum(v == 'f' for v in inv.values())} files, {sum(v == 'd' for v in inv.values())} dirs, "
          f"{sum(v.startswith('l') for v in inv.values())} links; mismatches {len(probs)}")
    return 1 if probs else 0


def cmd_lint(a):
    sh_scripts = None
    if a.steps_only:
        sh_scripts = {st["script"] for st in load_steps(a.steps).values() if st["shell"] == "sh"}
    probs = lint_kit(a.kit, a.forbid or [], sh_scripts, a.exclude or [])
    for x in probs[: a.max]:
        print("lint: " + x)
    print(f"lint: {len(probs)} problem(s)")
    return 1 if probs else 0


def cmd_ingest(a):
    """A hand-run snapshot's jobrun logs as an evidence dir. Labels are <prefix>-<stem>-<attempt>; the stem maps to
    a step id directly, after `-refNNN` becomes `-ref`, or through --map (TOML: stem or stem-attempt = step id, or
    "-" to skip). The latest attempt of each step is its evidence."""
    steps = load_steps(a.steps)
    need_disk(a.state)
    amap = tomllib.loads(Path(a.map).read_text()).get(a.prefix, {}) if a.map else {}
    rows = {}
    for jf in a.jobs or []:
        for l in Path(jf).read_text(errors="replace").splitlines():
            f = l.split("\t")
            if len(f) > 5:
                rows[f[0]] = f
    pick, unmapped = {}, []
    for d in a.logs:
        for f in sorted(Path(d).glob(a.prefix + "-*.log")):
            lab = f.name[:-4]
            rest = lab[len(a.prefix) + 1:]
            m = re.fullmatch(r"(.+)-(\d+)", rest)
            stem, att = (m.group(1), int(m.group(2))) if m else (rest, 0)
            sid = amap.get(rest)
            if sid is not None:
                att = 1
            else:
                stem = re.sub(r"-ref\d{3}$", "-ref", stem)
                sid = amap.get(stem, stem)
            if sid == "-":
                continue
            if sid not in steps:
                unmapped.append(lab)
                continue
            if sid not in pick or att > pick[sid][0]:
                pick[sid] = (att, lab, f)
    st_dir = Path(a.state)
    (st_dir / "steps").mkdir(parents=True, exist_ok=True)
    params = {"head": a.head, "serial": a.serial, "prefix": a.prefix, "ingested": True}
    (st_dir / "params.json").write_text(json.dumps(params, indent=1) + "\n")
    files = collections.defaultdict(list)
    for x in a.file or []:
        sid, _, path = x.partition("=")
        files[sid].append(path)
    for sid, (att, lab, f) in sorted(pick.items()):
        ev = st_dir / "evidence" / sid
        ev.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(f, ev / "log")
        for path in files.get(sid, []):
            src, _, name = path.partition(":")
            shutil.copyfile(src, ev / (name or Path(src).name))
        r = rows.get(lab)
        s = {"id": sid, "label": lab, "attempt": att, "ended": True, "ingested": True,
             "rc": int(r[4]) if r and r[4].lstrip("-").isdigit() else None,
             "start": _num(r[2]) if r else None, "end": _num(r[3]) if r else None,
             "wall": _num(r[5]) if r else None}
        write_stamp(st_dir, s)
    print(f"ingest: {len(pick)} steps from {a.prefix}; unmapped labels {len(unmapped)}: {' '.join(unmapped)}")
    return 1 if unmapped else 0


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)

    def common(p, run=True):
        p.add_argument("--steps", default=HERE / "steps.toml")
        if run:
            p.add_argument("--state", required=True, help="this snapshot's state dir (on disk)")
            p.add_argument("--head", required=True)
            p.add_argument("--serial", required=True, help="YYYY-MM-DD.N")
            p.add_argument("--prev", help="the previous snapshot's state dir")
            p.add_argument("--epoch", type=int)
            p.add_argument("--prefix", help="job label prefix (default snap-YYYYMMDD-N)")

    p = sub.add_parser("plan")
    common(p)
    p.set_defaults(fn=cmd_plan)
    p = sub.add_parser("run")
    common(p)
    p.add_argument("--hosts", required=True, help="host classes file (outside the repo)")
    p.add_argument("--only", help="comma-separated step ids")
    p.add_argument("--retry", help="comma-separated step ids to rerun as a new attempt")
    p.add_argument("--wait", action="store_true")
    p.add_argument("--interval", type=int, default=60)
    p.set_defaults(fn=cmd_run)
    p = sub.add_parser("verdict")
    p.add_argument("--steps", default=HERE / "steps.toml")
    p.add_argument("--allowed", default=HERE / "allowed.toml")
    p.add_argument("--state", required=True)
    p.add_argument("--prev")
    p.set_defaults(fn=cmd_verdict)
    p = sub.add_parser("kit")
    p.add_argument("src")
    p.add_argument("dst")
    p.add_argument("--exclude", action="append", help="top-level name or glob not copied (outputs)")
    p.set_defaults(fn=cmd_kit)
    p = sub.add_parser("lint")
    p.add_argument("kit")
    p.add_argument("--steps", default=HERE / "steps.toml")
    p.add_argument("--forbid", action="append")
    p.add_argument("--exclude", action="append", help="top-level name or glob not scanned (input trees)")
    p.add_argument("--steps-only", action="store_true", help="bash checks only on the scripts steps run with sh")
    p.add_argument("--max", type=int, default=40)
    p.set_defaults(fn=cmd_lint)
    p = sub.add_parser("ingest")
    p.add_argument("--steps", default=HERE / "steps.toml")
    p.add_argument("--state", required=True)
    p.add_argument("--head", required=True)
    p.add_argument("--serial", required=True)
    p.add_argument("--prefix", required=True)
    p.add_argument("--logs", action="append", required=True)
    p.add_argument("--jobs", action="append")
    p.add_argument("--map")
    p.add_argument("--file", action="append", help="STEP=PATH[:NAME] kept beside the step's log")
    p.set_defaults(fn=cmd_ingest)
    a = ap.parse_args(argv)
    try:
        return a.fn(a)
    except Error as e:
        print(f"validate: {e}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
