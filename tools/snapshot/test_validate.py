#!/usr/bin/env python3
"""Tests of tools/snapshot/validate.py (run: python3 -I tools/snapshot/test_validate.py; xtask/tests/snapshot_validate.rs
runs it in the gate). Trace: no spec clause (release tooling). Each harness defect of the hand-run snapshots
(#8882, #8883, #8908, #8909, #8910) and of RELEASE-SNAPSHOT-1129A (#8930, #8934, #8935) has a test named after
what the driver does instead."""
import json
import os
import shutil
import signal
import subprocess
import sys
import tarfile
import tempfile
import time
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import validate as v  # noqa: E402

HEAD = "1df640847f9fb43231aa84e45a183b3f334fcd3a"
PREV = "051f93be210345e5462bca75432433cdf0457fff"


def step(sid="s", **kw):
    st = {"id": sid, "area": "x", "class": "c1", "script": f"{sid}.sh", "shell": "sh", "args": [], "env": {},
          "kind": "test", "needs": [], "blocking": True, "pass": ["rc == 0"], "results": v.DEFAULT_RESULTS,
          "masks": [], "extract": {}, "rows": None, "keep": [], "note": "", "report": False,
          "outputs": []}
    if "rule" in kw:
        kw["pass"] = kw.pop("rule")
    st.update(kw)
    return st


def fake_jobrun(job, bound=2400):
    """A stand-in for jobrun (`jobrun LABEL KIND -- CMD...`) that holds its job until JOB/go exists. It is bounded and
    owned: it records its pid (the leader of its process group, as the driver starts it with setsid) in JOB/pid, ends
    without running the job once JOB is gone, and gives up after `bound` polls."""
    return (f'shift 3\necho $$ > "{job}/pid"\nn=0\n'
            f'while [ -d "{job}" ] && [ ! -e "{job}/go" ] && [ "$n" -lt {bound} ]; do sleep 0.05; n=$((n + 1)); done\n'
            f'[ -e "{job}/go" ] || exit 0\n"$@"\n')


def poll(cond, tries):
    """cond() within `tries` polls 0.05 s apart (an iteration budget; a hang guard only)."""
    for _ in range(tries):
        if cond():
            return True
        time.sleep(0.05)
    return cond()


def running(pid, script):
    """Whether pid is still the fake jobrun running `script` (not ended, not a zombie, not a reused pid)."""
    try:
        stat = Path(f"/proc/{pid}/stat").read_text()
        cmd = Path(f"/proc/{pid}/cmdline").read_bytes().split(b"\0")
    except OSError:
        return False
    return stat.rsplit(")", 1)[1].split()[0] != "Z" and script.encode() in cmd


def end_group(pid, script):
    """End the fake jobrun's process group (the fake and its sleep) if the fake still leads it."""
    try:
        if running(pid, script) and os.getpgid(pid) == pid:
            os.killpg(pid, signal.SIGKILL)
    except ProcessLookupError:
        pass


class Tmp(unittest.TestCase):
    def setUp(self):
        self.d = Path(tempfile.mkdtemp(prefix="snapval-"))
        # The host's TMPDIR may be a RAM dir (the gate's is): the tests' state dirs are on disk by this table.
        (self.d / "mounts").write_text("/dev/sda1 / ext4 rw 0 0\n")
        self.saved_mounts, v.MOUNTS = v.MOUNTS, str(self.d / "mounts")

    def tearDown(self):
        v.MOUNTS = self.saved_mounts
        shutil.rmtree(self.d, ignore_errors=True)

    def evidence(self, name, logs, head=HEAD, serial="2026-11-28.2", rcs=None, files=None):
        """A state dir holding one ended step per {id: log text}."""
        st = self.d / name
        (st / "steps").mkdir(parents=True)
        (st / "params.json").write_text(json.dumps({"head": head, "serial": serial, "prefix": name}))
        for sid, text in logs.items():
            ev = st / "evidence" / sid
            ev.mkdir(parents=True)
            (ev / "log").write_text(text)
            for fname, body in (files or {}).get(sid, {}).items():
                (ev / fname).write_text(body)
            v.write_stamp(st, {"id": sid, "label": f"{name}-{sid}-1", "ended": True,
                               "rc": (rcs or {}).get(sid, 0), "wall": 1.0, "start": 0.0, "end": 1.0})
        return st


class CopyKeepsLinksAndEveryDir(Tmp):
    """#8882: a copier that took regular files only lost 66 symbolic links (false header DIFFs) and the logs-*
    inputs a comparison job reads (bad=4). The kit copy is rsync -a, proven by an inventory of the copy."""

    def make_src(self):
        src = self.d / "src"
        (src / "logs-ystage2-stock").mkdir(parents=True)
        (src / "logs-ystage2-stock" / "out.log").write_text("x\n")
        (src / "x" / "r241" / "asm-generic").mkdir(parents=True)
        (src / "x" / "r241" / "asm-generic" / "types.h").write_text("/* t */\n")
        os.symlink("asm-generic", src / "x" / "r241" / "asm")
        os.symlink("/nonexistent/target", src / "dangling")
        (src / "empty").mkdir()
        (src / "run.sh").write_text("echo hi\n")
        (src / "debs").mkdir()
        (src / "debs" / "old.deb").write_text("old\n")
        return src

    def test_copy_keeps_links_dirs_and_logs_inputs(self):
        src = self.make_src()
        probs = v.copy_kit(src, self.d / "dst", exclude=["debs"])
        self.assertEqual(probs, [])
        inv = v.inventory(self.d / "dst")
        self.assertEqual(inv["x/r241/asm"], "l -> asm-generic")
        self.assertEqual(inv["dangling"], "l -> /nonexistent/target")
        self.assertEqual(inv["logs-ystage2-stock/out.log"], "f")
        self.assertEqual(inv["empty"], "d")
        self.assertNotIn("debs", inv, "an excluded output dir must not be copied")

    def test_inventory_names_what_a_files_only_copy_lost(self):
        src = self.make_src()
        dst = self.d / "bad"
        for p in src.rglob("*"):  # the old copier: regular files only, logs-* skipped
            rel = p.relative_to(src)
            if p.is_file() and not p.is_symlink() and not str(rel).startswith("logs-"):
                (dst / rel).parent.mkdir(parents=True, exist_ok=True)
                shutil.copyfile(p, dst / rel)
        probs = "\n".join(v.inventory_diff(v.inventory(src, ["debs"]), v.inventory(dst, ["debs"])))
        self.assertIn("x/r241/asm: source l -> asm-generic, copy missing", probs)
        self.assertIn("logs-ystage2-stock/out.log: source f, copy missing", probs)
        self.assertIn("empty: source d, copy missing", probs)

    def test_copy_refuses_a_non_empty_target(self):
        src = self.make_src()
        (self.d / "dst").mkdir()
        (self.d / "dst" / "old").write_text("x")
        with self.assertRaises(v.Error):
            v.copy_kit(src, self.d / "dst")


class EvidenceStaysOnDisk(Tmp):
    """#8883: the previous snapshot's configure-diff rows lived in a RAM dir and were swept before the next run
    compared with them. The state dir must be on disk, and the evidence is a copy, not a pointer."""

    MOUNTS = ("/dev/sda1 / ext4 rw 0 0\ntmpfs /dev/shm tmpfs rw 0 0\n/dev/zram0 /mnt/zram ext4 rw 0 0\n"
              "/dev/sdb1 /mnt/raid ext4 rw 0 0\ntmpfs /mnt/raid/tmp tmpfs rw 0 0\n")

    def test_ram_paths_are_refused(self):
        for p in ("/dev/shm/claude/x", "/mnt/zram/claude/snap", "/mnt/raid/tmp/a"):
            self.assertTrue(v.is_ram_path(p, self.MOUNTS), p)
        for p in ("/srv/snapshots/2026-11-29.1", "/mnt/raid/state", "/mnt/zramx/y"):
            self.assertFalse(v.is_ram_path(p, self.MOUNTS), p)

    def test_a_state_dir_on_ram_is_refused(self):
        (self.d / "mounts").write_text(f"/dev/sda1 / ext4 rw 0 0\ntmpfs {self.d} tmpfs rw 0 0\n")
        logs = self.d / "logs"
        logs.mkdir()
        rc = v.main(["ingest", "--state", str(self.d / "state"), "--head", HEAD, "--serial", "2026-11-28.2",
                     "--prefix", "release-snapshot-1128b", "--logs", str(logs)])
        self.assertEqual(rc, 2)
        self.assertFalse((self.d / "state").exists())

    def test_ingest_copies_logs_and_kept_rows(self):
        logs = self.d / "logs"
        logs.mkdir()
        (logs / "release-snapshot-1128b-cdiff-1.log").write_text("TOTAL packages=1 probes=5\n")
        rows = self.d / "diff.tsv"
        rows.write_text("pkg\tclass\tprobe\tstock\tlibniji\tstock239\tvs\n")
        jobs = self.d / "jobs.tsv"
        jobs.write_text("release-snapshot-1128b-cdiff-1\ttest\t2026-11-29T03:00:00Z\t2026-11-29T03:00:10Z\t0\t10.0\n")
        st = self.d / "state"
        rc = v.main(["ingest", "--state", str(st), "--head", HEAD, "--serial", "2026-11-28.2", "--prefix",
                     "release-snapshot-1128b", "--logs", str(logs), "--jobs", str(jobs), "--file",
                     f"cdiff={rows}:diff.tsv"])
        self.assertEqual(rc, 0)
        shutil.rmtree(logs)
        rows.unlink()
        ev = v.load_evidence(st)
        self.assertEqual(ev["cdiff"]["rc"], 0)
        self.assertTrue((ev["cdiff"]["dir"] / "diff.tsv").is_file())
        self.assertIn("probes=5", ev["cdiff"]["log"].read_text())
        self.assertEqual(ev["cdiff"]["end"] - ev["cdiff"]["start"], 10.0, "jobrun times are ISO 8601 UTC")


class NoDataIsNotAPass(Tmp):
    """#8908: the gcc-14 configure diff's root failed on its first try and the job still ended rc 0 with NODATA.
    A step's rule needs positive evidence: a missing value fails, and NODATA is counted."""

    def setUp(self):
        super().setUp()
        self.st = v.load_steps()["cdiffg14"]

    def judge_one(self, text, rc=0):
        cur = v.load_evidence(self.evidence("cur", {"cdiffg14": text}, rcs={"cdiffg14": rc}))
        steps = {"cdiffg14": self.st}
        out, _ = v.judge(steps, cur, None, [])
        return out[0]

    def test_nodata_with_rc0_fails(self):
        s = self.judge_one("gcc-14                       NODATA \nTOTAL packages=0 probes=0 noisy=0 differing=0\n")
        self.assertEqual(s["status"], "fail")
        self.assertTrue(any("probes=0" in w for w in s["why"]), s["why"])

    def test_an_empty_log_fails(self):
        s = self.judge_one("")
        self.assertEqual(s["status"], "fail")
        self.assertTrue(any("no value" in w for w in s["why"]), s["why"])

    def test_real_data_passes(self):
        s = self.judge_one("gcc-14  probes=1142   noisy=0    differing=0\n"
                           "TOTAL packages=1 probes=1142 noisy=0 differing=0\n")
        self.assertEqual(s["status"], "pass", s["why"])

    def test_consumer_proofs_fail_on_their_controls_even_at_rc0(self):
        # RELEASE-SNAPSHOT-1130A: aaproto (GAPS-S) and jemcpp (GAPS-T) logs from 29.2's debs, which predate both
        # stories, must fail the registry's rule from their numbers alone; the fixed side's lines must pass.
        steps = v.load_steps()
        aa = ("aaproto: {s} 35 table lines, first: AA_GEN_PROTO_ENT(IPPROTO_{f}); protocol 0 -> 0 {p}\n"
              "AAPROTO: RESULT diff={d} bad=0 lines=35\n")
        jem = ("jemcpp: configure rc=0\njemcpp: make jemalloc_cpp rc={m}\njemcpp: repro c++17 system {r}\n"
               "JEMCPP: RESULT make_rc={m} errors={e} repro_fail={n}\n")
        cases = {"aaproto": (aa.format(s="system", f='AH, "ah"', p="hopopts", d=112),
                             aa.format(s="system", f='IP, "ip"', p="ip", d=0)),
                 "jemcpp": (jem.format(m=2, r="FAIL", e=46, n=3), jem.format(m=0, r="ok", e=0, n=0))}
        for sid, (control, fixed) in cases.items():
            for text, want in ((control, "fail"), (fixed, "pass")):
                cur = v.load_evidence(self.evidence(f"{sid}-{want}", {sid: text}))
                s = v.judge({sid: steps[sid]}, cur, None, [])[0][0]
                self.assertEqual(s["status"], want, f"{sid}: {s['why']}")


class PlantsCountsTheTotalCaught(Tmp):
    """RELEASE-SNAPSHOT-1212B (snapshot 2026-12-12.2): xtask plants' summary gained "0 CAUGHT (timeout)" after the
    total (d0f48d3d8), and the step's caught pattern took that last match, so 6 of 6 caught judged caught=0 and
    failed. The total is the number before "CAUGHT,", in the old summary and the new. no spec clause (tooling)."""

    OLD = "plants: 6 plants: 6 CAUGHT, 0 SURVIVED, 0 EQUIVALENT, 0 WARN-RC-ONLY, 0 WARN-NO-MSG, 0 BUILD-TIMEOUT\n"
    NEW = ("plants: snap-swap-not-done: CAUGHT\n"
           "plants: 6 plants: 6 CAUGHT, 0 CAUGHT (timeout), 0 SURVIVED, 0 EQUIVALENT, 0 WARN-RC-ONLY, 0 WARN-NO-MSG, "
           "0 WARN-SKIP, 0 BUILD-TIMEOUT\n")

    def judge_plants(self, name, text):
        cur = v.load_evidence(self.evidence(name, {"plants": text}))
        return v.judge({"plants": v.load_steps()["plants"]}, cur, None, [])[0][0]

    def test_both_summary_forms_count_the_total(self):
        for name, text in (("old", self.OLD), ("new", self.NEW)):
            s = self.judge_plants(name, text)
            self.assertEqual(s["status"], "pass", f"{name}: {s['why']}")

    def test_none_caught_still_fails(self):
        s = self.judge_plants("none", self.NEW.replace("6 CAUGHT,", "0 CAUGHT,"))
        self.assertEqual(s["status"], "fail", s["why"])


class FakeHosts:
    """A transport that records starts and answers polls from a jobs.tsv text the test writes."""

    def __init__(self):
        self.started, self.rows = [], ""

    def sh(self, cls, cmd, inp=None):
        if cmd.startswith("cat "):
            return 0, self.rows
        self.started.append((cls, cmd))
        return 0, ""

    def fetch(self, cls, remote, local):
        Path(local).parent.mkdir(parents=True, exist_ok=True)
        Path(local).write_text(f"fetched {remote}\n")
        return 0, ""

    def end(self, lab, rc=0):
        self.rows += f"{lab}\ttest\t10\t20\t{rc}\t10.0\n"


class EachStepIsItsOwnJob(Tmp):
    """#8909: the hand-run driver started dependent jobs from waiting subshells inside a job, and jobrun ended them
    with their parent. Here the driver itself holds the order: a step starts only after its needs ended, as its own
    detached job; a second pass over the same inputs starts nothing."""

    def setUp(self):
        super().setUp()
        self.steps = {"debs": step("debs"), "hp": step("hp", needs=["debs"]), "yl": step("yl", needs=["hp"])}
        self.params = {"head": HEAD, "head12": HEAD[:12], "serial": "2026-11-29.1", "prefix": "snap-t",
                       "prev_head": PREV, "prev_serial": "2026-11-28.2"}
        self.hosts = {"c1": {"ssh": "h", "kit": "/k", "ram": "/r"}}
        self.st = self.d / "state"
        self.tr = FakeHosts()

    def labels(self):
        return [c.split("jobrun ", 1)[1].split()[0] for _, c in self.tr.started]

    def tick(self):
        return v.tick(self.steps, self.params, self.hosts, self.st, self.tr, log=lambda *_: None)

    def test_needs_order_and_idempotence(self):
        self.assertEqual(self.tick(), 3)
        self.assertEqual(self.labels(), ["snap-t-debs-1"])
        self.tick()
        self.assertEqual(self.labels(), ["snap-t-debs-1"], "nothing new while debs runs")
        self.tr.end("snap-t-debs-1")
        self.tick()
        self.assertEqual(self.labels(), ["snap-t-debs-1", "snap-t-hp-1"])
        self.tr.end("snap-t-hp-1")
        self.tick()
        self.tr.end("snap-t-yl-1")
        self.assertEqual(self.tick(), 0)
        n = len(self.tr.started)
        self.assertEqual(self.tick(), 0)
        self.assertEqual(len(self.tr.started), n, "a done step is not redone for the same inputs")
        for _, c in self.tr.started:
            self.assertIn("setsid nohup", c)
            self.assertTrue(c.rstrip().endswith("2>&1 & }"), c)  # only the job goes to the background

    def test_a_failed_need_blocks_and_changed_inputs_rerun(self):
        # after = order only: ee waits for debs to end and then starts whatever debs' rc (eetwet after y14r).
        self.steps["ee"] = {**step("ee"), "after": ["debs"]}
        self.tick()
        self.assertEqual(self.labels(), ["snap-t-debs-1"], "ee waits while debs runs")
        self.tr.end("snap-t-debs-1", rc=1)
        self.tick()
        ps = v.plan_state(self.steps, self.params, self.st)
        self.assertEqual(ps["hp"][0], "blocked")
        self.assertEqual(self.labels(), ["snap-t-debs-1", "snap-t-ee-1"])
        del self.steps["ee"]
        self.steps["debs"]["args"] = ["--fixed"]
        self.tick()
        self.assertEqual(self.labels()[-1], "snap-t-debs-2", "a new attempt gets a new label")

    def test_a_state_dir_keeps_its_inputs(self):
        args = ["plan", "--state", str(self.st), "--head", HEAD, "--serial", "2026-11-29.1", "--epoch", "1"]
        self.assertEqual(v.main(args), 0)
        other = "0" * 40
        self.assertEqual(v.main(["plan", "--state", str(self.st), "--head", other, "--serial", "2026-11-29.1",
                                 "--epoch", "1"]), 2)


class ShellIsDeclared(Tmp):
    """#8909 (kcmp-1 rc 2): a script with process substitution ran under sh. A step names its shell; lint finds bash
    syntax in scripts run with sh, and a bash script run with sh."""

    def test_bash_syntax_in_sh_script(self):
        kit = self.d / "kit"
        kit.mkdir()
        (kit / "kcmp.sh").write_text("#!/bin/sh\nwhile read l; do :; done < <(ls)\ndiff <(a) <(b)\n")
        (kit / "ok.sh").write_text("#!/bin/sh\n# [[ in a comment ]] is fine\n[ -n \"$x\" ] && echo ok\n")
        probs = v.lint_kit(kit)
        self.assertTrue(any(p.startswith("kcmp.sh:2: process substitution") for p in probs), probs)
        self.assertFalse(any(p.startswith("ok.sh") for p in probs), probs)

    def test_bash_script_run_with_sh(self):
        kit = self.d / "kit"
        kit.mkdir()
        (kit / "g.sh").write_text("#!/bin/bash\n[[ -n x ]]\n")
        self.assertEqual(v.lint_kit(kit, sh_scripts={"g.sh"}), ["g.sh: a bash script run with sh"])

    def test_registry_runs_hc_with_bash(self):
        # hc.sh uses process substitution (kcmp.sh did too; the driver's own comparison replaced that step)
        self.assertEqual(v.load_steps()["hc"]["shell"], "bash")


class InputsAreParameters(Tmp):
    """#8910: cmp13b-1 compared the previous run's labels because a substitution rewrote *.sh files only and the
    label list was a .list file. Jobs get their inputs as SNAP_* variables and expanded arguments; no script is
    rewritten, and lint finds a literal run identity in any kit file."""

    def test_literal_labels_and_serials_in_any_file(self):
        kit = self.d / "kit"
        (kit / "logs-old").mkdir(parents=True)
        (kit / "cmp13-b.list").write_text("y13v-ref273\nrelease-snapshot-1128a-y21-1\n")
        (kit / "s.sh").write_text("#!/bin/sh\nV=2.39+niji20261128.1-1\n")
        (kit / "clean.sh").write_text("#!/bin/sh\necho \"$SNAP_HEAD $SNAP_PREFIX\"\n")
        (kit / "logs-old" / "x.log").write_text("release-snapshot-1127c\n")
        (kit / "h.sh").write_text("#!/bin/sh\ngit checkout " + PREV[:9] + "\n")
        probs = v.lint_kit(kit, forbid=[PREV[:9]])
        self.assertTrue(any(p.startswith("cmp13-b.list:1:") for p in probs), probs)
        self.assertTrue(any(p.startswith("cmp13-b.list:2:") for p in probs), probs)
        self.assertTrue(any(p.startswith("s.sh:2:") for p in probs), probs)
        self.assertTrue(any(p.startswith("h.sh:2:") for p in probs), probs)
        self.assertFalse(any(p.startswith(("clean.sh", "logs-old")) for p in probs), probs)

    def test_job_command_passes_parameters(self):
        st = step("hp", args=["{kit}/debs/coexist", "{ram}/hp-{attempt}"], env={"NIJI_DEBS": "{kit}/debs"})
        params = {"head": HEAD, "serial": "2026-11-29.1", "prefix": "snap-x"}
        vv = v.job_vars(params, st, {"ssh": "h", "kit": "/k/{serial}", "ram": "/r"}, 2)
        cmd = v.job_command(st, vv)
        self.assertIn(f"SNAP_HEAD={HEAD}", cmd)
        self.assertIn("SNAP_LABEL=snap-x-hp-2", cmd)
        self.assertIn("NIJI_DEBS=/k/2026-11-29.1/debs", cmd)
        self.assertTrue(cmd.endswith("sh hp.sh /k/2026-11-29.1/debs/coexist /r/hp-2"), cmd)
        with self.assertRaises(v.Error):
            v.expand("{no_such_input}", vv)


class Judging(Tmp):
    """The verdict: per-step status, differences classed by the allowed list, the first line."""

    def allowed(self, text):
        p = self.d / "allowed.toml"
        p.write_text(text)
        return v.load_allowed(p)

    def test_differences_recorded_or_new(self):
        steps = {"hp": step("hp", rule=["rc == 0", "diff == 0"]),
                 "yb9": step("yb9", blocking=False, rule=["rc == prev", "diff == prev"]),
                 "fm": step("fm")}
        prev = v.load_evidence(self.evidence("prev", {"hp": "hp: TOTAL same=104 diff=0\n",
                                                      "yb9": "yb9: TOTAL same=28 diff=20\n"}, rcs={"yb9": 1}))
        cur = v.load_evidence(self.evidence("cur", {"hp": "hp: TOTAL same=105 diff=0\n",
                                                    "yb9": "yb9: TOTAL same=28 diff=20\n", "fm": "fm: RESULT bad=0\n"},
                                            rcs={"yb9": 1}))
        al = self.allowed("[[allow]]\nid = 'A-1'\nsteps = '^fm$'\nchange = 'new-step'\ntext = '.'\nreason = 'first run'\n")
        out, diffs = v.judge(steps, cur, prev, al)
        self.assertEqual([s["status"] for s in out], ["pass", "pass", "pass"])
        cls = sorted((d["step"], d["change"], d["class"]) for d in diffs)
        self.assertEqual(cls, [("fm", "new-step", "recorded"), ("hp", "added", "new"), ("hp", "removed", "new")])
        self.assertEqual(v.verdict(HEAD, out, diffs), "NOT-READY: hp")
        out2, diffs2 = v.judge(steps, cur, cur, al)
        self.assertEqual(v.verdict(HEAD, out2, diffs2), f"SNAPSHOT-READY {HEAD}")
        # An entry with a serial explains that snapshot's differences only; a later snapshot's are new again.
        al3 = self.allowed("[[allow]]\nid = 'A-2'\nsteps = '^hp$'\nchange = 'added|removed'\ntext = 'TOTAL'\n"
                           "reason = 'one run'\nserial = '^2026-11-29\\.2$'\n")
        for serial, want in (("2026-11-29.2", "recorded"), ("2026-11-30.1", "new"), (None, "new")):
            _, d3 = v.judge(steps, cur, prev, al3, serial)
            self.assertEqual(sorted({d["class"] for d in d3 if d["step"] == "hp"}), [want], serial)

    def test_blocking_failure_and_missing_step(self):
        steps = {"gate": step("gate", rule=["rc == 0", "bad == 0"]), "hc": step("hc")}
        cur = v.load_evidence(self.evidence("cur", {"gate": "=== GATE bad=1\n"}, rcs={"gate": 1}))
        out, diffs = v.judge(steps, cur, None, [])
        self.assertEqual(v.verdict(HEAD, out, diffs), "NOT-READY: gate, hc")
        self.assertEqual(out[1]["status"], "not-run")

    def test_rows_compared_by_key(self):
        hdr = "pkg\tclass\tprobe\tstock\tlibniji\tstock239\tvs\n"
        r4 = "\tfunc\tac:.:gl_cv_func_pthread_rwlock_good_waitqueue\tyes\tno\tyes\tlibniji-vs-both\n"
        steps = {"cdiff": step("cdiff", rows={"file": "diff.tsv", "key": [0, 2, 6]})}
        prev = v.load_evidence(self.evidence("prev", {"cdiff": "x\n"}, files={"cdiff": {"diff.tsv": hdr + "gnutls28" + r4}}))
        cur = v.load_evidence(self.evidence("cur", {"cdiff": "x\n"},
                                            files={"cdiff": {"diff.tsv": hdr + "libunistring" + r4 + "bash\tfunc\tac:.:ac_cv_func_new\tno\tyes\tno\tlibniji-vs-both\n"}}))
        al = self.allowed("[[allow]]\nid = 'A-2'\nsteps = '^cdiff$'\nchange = 'row-added|row-removed'\n"
                          "text = 'pthread_rwlock_good_waitqueue'\nreason = 'R4'\n")
        _, diffs = v.judge(steps, cur, prev, al)
        got = sorted((d["change"], d["text"].split("\t")[0], d["class"]) for d in diffs)
        self.assertEqual(got, [("row-added", "bash", "new"), ("row-added", "libunistring", "recorded"),
                               ("row-removed", "gnutls28", "recorded")])

    def test_only_the_newest_product_is_compared(self):
        st = step("rstart", results="^KCOUNT ", masks=[[r"kernel\[[^\]]*\]?.*", "kernel[..]"]])
        steps = {"rstart": st}
        prev = v.load_evidence(self.evidence("prev", {"rstart": "KCOUNT res0 p232 user[instr_median 233635] kernel[9]\n"
                                                                "KCOUNT res0 p233 user[instr_median 234302] kernel[8]\n"}))
        same = v.load_evidence(self.evidence("same", {"rstart": "KCOUNT res0 p233 user[instr_median 234302] kernel[1]\n"
                                                                "KCOUNT res0 p234 user[instr_median 234302] kernel[2]\n"}))
        _, diffs = v.judge(steps, same, prev, [])
        self.assertEqual(diffs, [])
        worse = v.load_evidence(self.evidence("worse", {"rstart": "KCOUNT res0 p233 user[instr_median 234302]\n"
                                                                  "KCOUNT res0 p234 user[instr_median 234900]\n"}))
        _, diffs = v.judge(steps, worse, prev, [])
        self.assertEqual(sorted(d["change"] for d in diffs), ["added", "removed"])
        self.assertIn("234900", [d for d in diffs if d["change"] == "added"][0]["text"])

    def test_report_mode_lines_are_differences(self):
        st = step("hdrdiff", blocking=False, rule=["rc == prev"], results="^hdrdiff: REMOVED", report=True)
        line = "hdrdiff: REMOVED x.h [] macros: FOO  | identifiers:\n"
        prev = v.load_evidence(self.evidence("prev", {"hdrdiff": line}, rcs={"hdrdiff": 1}))
        cur = v.load_evidence(self.evidence("cur", {"hdrdiff": line}, rcs={"hdrdiff": 1}))
        _, diffs = v.judge({"hdrdiff": st}, cur, prev, [])
        self.assertEqual([(d["change"], d["class"]) for d in diffs], [("added", "new")],
                         "a removal equal to last time's is still this snapshot's removal")


class FromSnapshot1129A(Tmp):
    """RELEASE-SNAPSHOT-1129A (#8930, #8934, #8935): the configure diff's scratch on a disk dir ran disk-bound;
    a job script that started jobs lost its waiting subshells; pull.sh ended rc 0 without tree.tgz."""

    def test_a_ram_dir_that_is_not_ram_is_refused(self):
        class Mounts(FakeHosts):
            def sh(self, cls, cmd, inp=None):
                return 0, "/dev/sda1 / ext4 rw 0 0\n/dev/md0 /mnt/raid ext4 rw 0 0\ntmpfs /dev/shm tmpfs rw 0 0\n"
        ok = {"c1": {"ssh": "h", "kit": "/k", "ram": "/dev/shm/u/snap"}}
        v.check_ram_dirs(ok, Mounts())
        bad = {"c1": {"ssh": "h", "kit": "/k", "ram": "/dev/shm/u/snap"},
               "c2": {"ssh": "h2", "kit": "/k", "ram": "/mnt/raid/u/snap"}}
        with self.assertRaisesRegex(v.Error, "class c2: ram /mnt/raid/u/snap is not on a RAM file system"):
            v.check_ram_dirs(bad, Mounts())

    def test_a_job_script_that_starts_jobs_is_flagged(self):
        kit = self.d / "kit"
        kit.mkdir()
        (kit / "run-yu.sh").write_text("#!/bin/sh\n( ~/bin/jobrun x-fm-1 test -- sh fm.sh ) &\nwait\n")
        (kit / "fm.sh").write_text("#!/bin/sh\n# no jobrun here, only in this comment\necho ok\n")
        probs = v.lint_kit(kit)
        self.assertTrue(any(p.startswith("run-yu.sh:2: starts a job from a job script") for p in probs), probs)
        self.assertFalse(any(p.startswith("fm.sh") for p in probs), probs)

    def test_a_missing_output_fails_the_step_and_blocks_its_needers(self):
        class NoTree(FakeHosts):
            def sh(self, cls, cmd, inp=None):
                if cmd.startswith("for f in "):
                    return 0, "MISSING /k/tree.tgz\n"
                return super().sh(cls, cmd, inp)
        steps = {"pull": step("pull", outputs=["{kit}/tree.tgz", "{kit}/debs"]), "hc": step("hc", needs=["pull"])}
        params = {"head": HEAD, "serial": "2026-11-29.1", "prefix": "snap-t"}
        hosts = {"c1": {"ssh": "h", "kit": "/k", "ram": "/r"}}
        tr = NoTree()
        st = self.d / "state"
        v.tick(steps, params, hosts, st, tr, log=lambda *_: None)
        tr.end("snap-t-pull-1", rc=0)
        v.tick(steps, params, hosts, st, tr, log=lambda *_: None)
        self.assertEqual(v.plan_state(steps, params, st)["hc"][0], "blocked")
        self.assertFalse(any("snap-t-hc-1" in c for _, c in tr.started))
        out, _ = v.judge(steps, v.load_evidence(st), None, [])
        self.assertEqual(out[0]["status"], "fail")
        self.assertIn("missing outputs: /k/tree.tgz", out[0]["why"])

    def test_the_registry_declares_the_pull_outputs_and_ram_scratch(self):
        steps = v.load_steps()
        self.assertIn("{kit}/tree.tgz", steps["pull"]["outputs"])
        for sid in ("cdiff-0", "cdiff-1", "cdiff-2", "cdiff-3", "cdiff-4", "cdiff-5", "cdiff"):
            self.assertTrue(steps[sid]["args"] and steps[sid]["args"][0].startswith("{ram}/"),
                            (sid, steps[sid]["args"]))
        self.assertTrue(steps["cdiff"]["keep"])
        # The .debs are built from the snapshot's source package (owner 11-30), which is staged beside them: step
        # source blocks, step debs needs it, and the relay carries it to the zen1 kit that stages it.
        self.assertTrue(steps["source"]["blocking"], "step source must block")
        self.assertIn("source", steps["debs"]["needs"], "step debs must build from step source's .dsc")
        relay = (Path(v.__file__).resolve().parent / "agent" / "relay.sh").read_text()
        self.assertIn("debs/source/*", relay, "the relay must carry the source package")


class Registry(unittest.TestCase):
    def test_registry_and_allowed_list_load(self):
        steps = v.load_steps()
        self.assertGreater(len(steps), 100)
        v.load_allowed()
        for st in steps.values():
            if st["blocking"]:
                absolute = [c for c in st["pass"] if not c.rstrip().endswith("prev")]
                self.assertTrue(absolute, f"{st['id']}: a blocking step needs a rule that does not lean on the "
                                          "previous snapshot")
            for a in st["args"] + [st["script"]] + list(st["env"].values()):
                self.assertNotRegex(a, r"20\d{6}\.\d|-ref\d{3}|release-snapshot-", st["id"])

    def test_bad_registry_is_refused(self):
        d = Path(tempfile.mkdtemp(prefix="snapval-reg-"))
        try:
            for body in ("[[step]]\nid='a'\nclass='c'\nneeds=['b']\n",
                         "[[step]]\nid='a'\nclass='c'\nneeds=['a']\n",
                         "[[step]]\nid='a'\nclass='c'\npass=['rc is 0']\n",
                         "[[step]]\nid='a'\nclass='c'\nscirpt='x.sh'\n"):
                (d / "s.toml").write_text(body)
                with self.assertRaises(v.Error, msg=body):
                    v.load_steps(d / "s.toml")
        finally:
            shutil.rmtree(d)



class FirstFullRun(Tmp):
    """RELEASE-SNAPSHOT-1129B, the driver's first full run: a start that held the ssh session until the job ended,
    every ready step of a class started at once, the longest step queued behind short ones, no way to relay between
    hosts that cannot reach each other, and lint flagging POSIX code and comments as bash or as literal inputs."""

    def params(self):
        return {"head": HEAD, "head12": HEAD[:12], "prefix": "snap-t", **v.serial_parts("2026-11-29.2")}

    def test_start_returns_while_the_job_runs(self):
        kit, job = self.d / "kit", self.d / "job"
        pidf = job / "pid"
        kit.mkdir()
        job.mkdir()
        (kit / "a.sh").write_text("true\n")
        jr = self.d / "jobrun.sh"
        jr.write_text(fake_jobrun(job))
        hosts = {"c1": {"ssh": v.LOCAL, "kit": str(kit), "ram": str(self.d / "ram"), "jobrun": f"sh {jr}",
                        "logs": str(self.d / "logs")}}
        (self.d / "logs").mkdir()
        (self.d / "logs" / "jobs.tsv").write_text("")
        import threading
        t = threading.Thread(target=v.tick, args=({"a": step("a")}, self.params(), hosts, self.d / "st", v.Ssh(hosts)),
                             kwargs={"log": lambda *_: None}, daemon=True)
        t.start()
        t.join(60)  # hang guard only: with the start held by the job, tick returns only after the job ends
        alive = t.is_alive()
        pid = poll(lambda: pidf.exists() and pidf.read_text().strip().isdigit(), 1200) and int(pidf.read_text())
        if pid:
            # The driver starts the job with setsid, so the fake leads its own process group; the test ends that
            # group however the test ends (cleanups run after tearDown has removed the dirs).
            self.addCleanup(end_group, pid, str(jr))
        # The fake must end once its directory is gone, as when tearDown's rmtree wins the race against `go`
        # (12-03: a fake that waited for `go` alone looped for 2.5 days after its tmp dir was removed).
        shutil.rmtree(job)
        self.assertFalse(alive, "tick waited for the job it started")
        self.assertTrue(pid, "the fake jobrun never wrote its pid")
        self.assertTrue(poll(lambda: not running(pid, str(jr)), 1200),  # hang guard: an iteration budget
                        "leak: the fake jobrun outlived its directory")
        self.assertEqual(v.read_stamp(self.d / "st", "a")["label"], "snap-t-a-1")

    def test_cap_starts_the_longest_first(self):
        prev = self.d / "prev"
        for sid, wall in (("short", 10), ("long", 7300), ("mid", 300)):
            v.write_stamp(prev, {"id": sid, "ended": True, "rc": 0, "wall": wall})
        steps = {s: step(s) for s in ("short", "long", "mid")}
        hosts = {"c1": {"ssh": "h", "kit": "/k", "ram": "/r", "jobs": 2}}
        tr = FakeHosts()
        left = v.tick(steps, {**self.params(), "prev_state": str(prev)}, hosts, self.d / "st", tr, log=lambda *_: None)
        self.assertEqual([c.split("jobrun ", 1)[1].split()[0] for _, c in tr.started], ["snap-t-long-1", "snap-t-mid-1"])
        self.assertEqual(left, 3)

    def test_peer_vars_and_host_keys(self):
        hosts = {"skylake-sp": {"ssh": "m", "kit": "/k/snap-{serial_compact}", "ram": "/mnt/zram/u/snap-{serial_compact}"},
                 "zen1": {"ssh": "z", "kit": "/z", "ram": "/dev/shm/u/snap-{serial_compact}", "pull_from": "x:{serial}", "jobs": 4}}
        pv = v.peer_vars(self.params(), hosts)
        self.assertEqual(pv["kit_skylake_sp"], "/k/snap-20261129.2")
        self.assertEqual(pv["ram_skylake_sp"], "/mnt/zram/u/snap-20261129.2")
        self.assertEqual(pv["ssh_zen1"], "z")
        self.assertEqual(pv["ram_zen1"], "/dev/shm/u/snap-20261129.2")
        jv = v.job_vars({**self.params(), **pv}, step("a"), hosts["zen1"], 1)
        self.assertEqual(jv["pull_from"], "x:2026-11-29.2")
        self.assertEqual(jv["ram_skylake_sp"], "/mnt/zram/u/snap-20261129.2")
        self.assertEqual(jv["ram_zen1"], "/dev/shm/u/snap-20261129.2")
        self.assertNotIn("ssh", jv)
        cmd = v.job_command(step("cdiff-gather", args=["4", "5"]), jv)
        self.assertIn("SNAP_RAM_SKYLAKE_SP=/mnt/zram/u/snap-20261129.2", cmd)
        self.assertIn("SNAP_RAM_ZEN1=/dev/shm/u/snap-20261129.2", cmd)

    def test_lint_posix_constructs_are_not_bash(self):
        kit = self.d / "kit"
        kit.mkdir()
        (kit / "p.sh").write_text("#!/bin/sh\nN=${2:-101}\ngrep -E '^[[:space:]]+x$' f\nr='\\[[^]]*\\]'\n"
                                  "grep -q '^a b $' f\n")
        (kit / "b.sh").write_text("#!/bin/sh\nif [[ -n $x ]]; then :; fi\ny=${x:1}\nIFS=$'\\t'\n")
        self.assertEqual(sorted(x.split(":", 1)[1] for x in v.lint_kit(kit)),
                         ["2: [[ ]] in a script run with sh", "3: bash parameter expansion in a script run with sh",
                          "4: $'...' quoting in a script run with sh"])

    def test_lint_skips_source_comments_and_excluded_subtrees(self):
        kit = self.d / "kit"
        (kit / "g14" / "src").mkdir(parents=True)
        (kit / "prog.c").write_text("/* RELEASE-SNAPSHOT-1120C: a probe */\n * RELEASE-SNAPSHOT-1120C\nint x;\n")
        (kit / "g14" / "src" / "install-sh").write_text("scriptversion=2013-12-25.23;\n")
        (kit / "g14" / "run.sh").write_text("W=$HOME/work/RELEASE-SNAPSHOT-1129A\n")
        self.assertEqual(v.lint_kit(kit, exclude=["g14/src"]),
                         ["g14/run.sh:1: literal input (a run's story or label); take it from a SNAP_* variable"])



class CriticalPathDagAndVerdict(Tmp):
    """Critical-path step DAG, fail-closed verdict on split debs/cdiff steps, new-step handling, and shard
    scheduling priority. Trace: no spec clause (release tooling)."""

    def transitive_needs(self, steps, sid):
        seen, stack = set(), list(steps[sid]["needs"])
        while stack:
            n = stack.pop()
            if n not in seen:
                seen.add(n)
                stack.extend(steps[n]["needs"])
        return seen

    def test_critical_path_needs_dag(self):
        steps = v.load_steps()
        # Independent roots: source, stock gcc-14 bootstrap, and previous-snapshot reference controls.
        for sid in ("source", "g14bstock", "ysd-ref", "drp-ref", "y6r-ref", "y13s-ref", "y13v-ref", "y21-ref"):
            self.assertEqual(steps[sid]["needs"], [], f"{sid} must have no needs")

        # Role tests that read only the role tree/products start right after smoke, never waiting on debs.
        for sid in ("gate", "plants", "heapnode"):
            self.assertEqual(steps[sid]["needs"], ["smoke"], f"{sid} must depend only on smoke")
            self.assertNotIn("debs", self.transitive_needs(steps, sid), f"{sid} must not depend on debs")

        # Relay copies both smoke's tree/products and debs' staged .debs; proof-only debs-nmu/debs-web stay off relay.
        self.assertEqual(set(steps["relay"]["needs"]), {"smoke", "debs"})
        self.assertEqual(steps["debs"]["needs"], ["source"])
        for sid in ("debs-nmu", "debs-web"):
            self.assertEqual(steps[sid]["needs"], ["debs"])
            self.assertNotIn(sid, self.transitive_needs(steps, "relay"))

        # Steps that compare {prev_kit} with {kit} or share {ram}/llsrc keep their dependencies.
        for sid in ("addstock", "hdrdiff", "mint"):
            self.assertIn("debs", self.transitive_needs(steps, sid), f"{sid} reads {{kit}} debs")
        self.assertEqual(steps["yl-ref"]["needs"], ["llsrc"])

        # Every step that consumes current-snapshot debs must transitively depend on debs.
        for sid, st in steps.items():
            if sid in ("debs", "g14bstock"):
                continue
            vals = list(st["args"]) + list(st["env"].values())
            uses_cur_debs = any("{kit}/debs" in x or x == "debs/system" for x in vals)
            if uses_cur_debs:
                self.assertIn("debs", self.transitive_needs(steps, sid),
                              f"{sid} consumes current debs without transitive need on debs")
            uses_cur_tree = any("{kit}/tree" in x or x == "tree" for x in vals)
            if uses_cur_tree:
                self.assertIn("smoke", self.transitive_needs(steps, sid),
                              f"{sid} consumes current tree without transitive need on smoke")

        # All split debs and sharded cdiff steps remain blocking on the expected host classes.
        for sid in ("smoke", "source", "debs", "debs-nmu", "debs-web", "gate", "plants", "relay", "pull",
                    "cdiff-0", "cdiff-1", "cdiff-2", "cdiff-3", "cdiff-4", "cdiff-5", "cdiff-gather", "cdiff"):
            self.assertTrue(steps[sid]["blocking"], f"{sid} must be blocking")
        for sid, idx in (("cdiff-0", "0"), ("cdiff-1", "1"), ("cdiff-2", "2"), ("cdiff-3", "3")):
            self.assertEqual(steps[sid]["class"], "skylake-sp")
            self.assertEqual(steps[sid]["needs"], ["relay"])
            self.assertEqual(steps[sid]["script"], "run-cdiff-shard.sh")
            self.assertEqual(steps[sid]["args"], ["{ram}/cdiff", idx, "6"])
            self.assertEqual(steps[sid]["pass"], ["rc == 0"])
        for sid, idx in (("cdiff-4", "4"), ("cdiff-5", "5")):
            self.assertEqual(steps[sid]["class"], "zen1")
            self.assertEqual(steps[sid]["needs"], ["pull"])
            self.assertEqual(steps[sid]["script"], "run-cdiff-shard.sh")
            self.assertEqual(steps[sid]["args"], ["{ram}/cdiff", idx, "6"])
            self.assertEqual(steps[sid]["pass"], ["rc == 0"])
            self.assertIn("debs", self.transitive_needs(steps, sid))
            self.assertIn("smoke", self.transitive_needs(steps, sid))
        self.assertEqual(steps["cdiff-gather"]["class"], "agent")
        self.assertEqual(steps["cdiff-gather"]["needs"], ["cdiff-4", "cdiff-5"])
        self.assertEqual(steps["cdiff-gather"]["script"], "cdiff-gather.sh")
        self.assertEqual(steps["cdiff-gather"]["args"], ["4", "5"])
        self.assertEqual(steps["cdiff-gather"]["pass"], ["rc == 0", "bad == 0"])
        self.assertEqual(steps["cdiff"]["class"], "skylake-sp")
        self.assertEqual(steps["cdiff"]["needs"], ["cdiff-0", "cdiff-1", "cdiff-2", "cdiff-3", "cdiff-gather"])
        self.assertEqual(steps["cdiff"]["script"], "merge-cdiff.sh")
        self.assertEqual(steps["cdiff"]["args"], ["{ram}/cdiff", "6"])
        self.assertEqual(steps["cdiff"]["pass"], ["rc == 0", "probes > 0", "two-side > 0"])
        self.assertEqual(steps["cdiff"]["rows"], {"file": "diff.tsv", "key": [0, 2, 6]})
        self.assertEqual(steps["cdiff"]["outputs"], ["{ram}/cdiff/diff.tsv"])
        self.assertEqual([Path(k).name for k in steps["cdiff"]["keep"]],
                         ["diff.tsv", "rerun.tsv", "signals.tsv", "differing.tar"])

    def _core_subset(self):
        all_steps = v.load_steps()
        ids = ("smoke", "source", "debs", "debs-nmu", "debs-web", "gate", "plants", "relay", "pull",
               "cdiff-0", "cdiff-1", "cdiff-2", "cdiff-3", "cdiff-4", "cdiff-5", "cdiff-gather", "cdiff")
        return {sid: all_steps[sid] for sid in ids}

    def _passing_logs_and_files(self):
        logs = {
            "smoke": "SMOKE: RESULT bad=0\nPACK: RESULT tree=10 products=20\n",
            "source": "SOURCE: RESULT bad=0\n",
            "debs": "DEBS: RESULT bad=0\n",
            "debs-nmu": "DEBS-NMU: RESULT bad=0\n",
            "debs-web": "DEBS-WEB: RESULT bad=0\n",
            "gate": "GATE: RESULT bad=0\n",
            "plants": "plants: 6 plants: 6 CAUGHT, 0 CAUGHT (timeout), 0 SURVIVED\n",
            "relay": "RELAY: RESULT bad=0\n",
            "pull": "PULL: RESULT bad=0\n",
            "cdiff-0": "cdiff: shard 0/6 done\n",
            "cdiff-1": "cdiff: shard 1/6 done\n",
            "cdiff-2": "cdiff: shard 2/6 done\n",
            "cdiff-3": "cdiff: shard 3/6 done\n",
            "cdiff-4": "cdiff: shard 4/6 done\n",
            "cdiff-5": "cdiff: shard 5/6 done\n",
            "cdiff-gather": "=== cdiff-gather shard-4\n=== cdiff-gather shard-5\nCDIFF-GATHER: RESULT shards=4,5 bad=0\n",
            "cdiff": ("TOTAL packages=5 probes=100 noisy=0 differing=2\n"
                      "TWO-SIDE 2.41-only=1 libniji-vs-both=1 no-s239=0 as241=0\n"
                      "cdiff: RESULT rerun=0 rerun-kept=0 rerun-dropped=0\n"),
        }
        files = {"cdiff": {"diff.tsv": "pkg\tclass\tprobe\tstock\tlibniji\tstock239\tvs\n"
                                       "beta\tfunc\tac:.:ac_cv_func_x\tyes\tno\tyes\tlibniji-vs-both\n"}}
        return logs, files

    def test_verdict_fail_closed_on_split_debs_and_cdiff(self):
        sub = self._core_subset()
        logs, files = self._passing_logs_and_files()
        cur = v.load_evidence(self.evidence("cur", logs, files=files))
        out, diffs = v.judge(sub, cur, None, [])
        self.assertEqual(v.verdict(HEAD, out, diffs), f"SNAPSHOT-READY {HEAD}")

        for fail_sid in ("debs", "debs-nmu", "debs-web", "cdiff-0", "cdiff-1", "cdiff-2", "cdiff-3",
                         "cdiff-4", "cdiff-5", "cdiff-gather", "cdiff"):
            bad_logs = dict(logs)
            bad_rcs = {}
            if fail_sid in ("debs", "debs-nmu", "debs-web"):
                bad_logs[fail_sid] = f"{fail_sid.upper()}: RESULT bad=1\n"
                bad_rcs[fail_sid] = 1
            elif fail_sid == "cdiff-gather":
                bad_logs[fail_sid] = "CDIFF-GATHER: RESULT shards=4,5 bad=1\n"
                bad_rcs[fail_sid] = 0
            else:
                bad_rcs[fail_sid] = 1
            ev = v.load_evidence(self.evidence(f"fail-{fail_sid}", bad_logs, rcs=bad_rcs, files=files))
            out, diffs = v.judge(sub, ev, None, [])
            self.assertEqual(v.verdict(HEAD, out, diffs), f"NOT-READY: {fail_sid}",
                             f"failing {fail_sid} must produce NOT-READY")

    def test_new_steps_absent_from_prev_pass_and_compare_on_next_snapshot(self):
        sub = self._core_subset()
        logs, files = self._passing_logs_and_files()
        new_ids = ("debs-nmu", "debs-web", "cdiff-0", "cdiff-1", "cdiff-2", "cdiff-3",
                   "cdiff-4", "cdiff-5", "cdiff-gather")
        prev_logs = {k: val for k, val in logs.items() if k not in new_ids}
        prev = v.load_evidence(self.evidence("prev", prev_logs, files=files))
        cur = v.load_evidence(self.evidence("cur", logs, files=files))

        # First snapshot after adding the new steps: their pass rules pass cleanly with no prev evidence.
        out, diffs = v.judge(sub, cur, prev, [])
        by_id = {s["id"]: s for s in out}
        for sid in new_ids:
            self.assertEqual(by_id[sid]["status"], "pass", (sid, by_id[sid]["why"]))
        self.assertEqual(sorted((d["step"], d["change"]) for d in diffs),
                         sorted((sid, "new-step") for sid in new_ids))

        # With a reviewed new-step allowance, the first snapshot reaches SNAPSHOT-READY.
        al_path = self.d / "allowed.toml"
        al_path.write_text("[[allow]]\nid = 'A-new'\nsteps = '^(debs-nmu|debs-web|cdiff-[0-5]|cdiff-gather)$'\n"
                           "change = 'new-step'\ntext = '.'\nreason = 'first run'\n")
        out2, diffs2 = v.judge(sub, cur, prev, v.load_allowed(al_path))
        self.assertEqual(v.verdict(HEAD, out2, diffs2), f"SNAPSHOT-READY {HEAD}")

        # Subsequent snapshot: identical runs compare with zero diffs, and a changed line is caught.
        out3, diffs3 = v.judge(sub, cur, cur, [])
        self.assertEqual(diffs3, [])
        self.assertEqual(v.verdict(HEAD, out3, diffs3), f"SNAPSHOT-READY {HEAD}")

        changed_logs = dict(logs, **{"debs-nmu": "=== EXTRA CHECK\nDEBS-NMU: RESULT bad=0\n"})
        cur2 = v.load_evidence(self.evidence("cur2", changed_logs, files=files))
        out4, diffs4 = v.judge(sub, cur2, cur, [])
        self.assertEqual(v.verdict(HEAD, out4, diffs4), "NOT-READY: debs-nmu")
        self.assertEqual([(d["step"], d["change"], d["class"]) for d in diffs4],
                         [("debs-nmu", "added", "new")])

    def test_prev_wall_shard_fallback_schedules_cdiff_shards_first(self):
        prev = self.d / "prev"
        for sid, wall in (("cdiff", 4344.0), ("mid", 300.0), ("short", 30.0)):
            v.write_stamp(prev, {"id": sid, "ended": True, "rc": 0, "wall": wall})
        steps = {s: step(s) for s in ("short", "mid", "cdiff-0", "cdiff-1", "cdiff-2", "cdiff-3")}
        hosts = {"c1": {"ssh": "h", "kit": "/k", "ram": "/r", "jobs": 4}}
        params = {"head": HEAD, "head12": HEAD[:12], "prefix": "snap-t", "prev_state": str(prev),
                  **v.serial_parts("2026-12-23.1")}
        tr = FakeHosts()
        v.tick(steps, params, hosts, self.d / "st", tr, log=lambda *_: None)
        started = [c.split("jobrun ", 1)[1].split()[0] for _, c in tr.started]
        self.assertEqual(started, ["snap-t-cdiff-0-1", "snap-t-cdiff-1-1", "snap-t-cdiff-2-1", "snap-t-cdiff-3-1"])

    def test_prev_wall_new_shards_inherit_sibling_shard_wall(self):
        prev = self.d / "prev-4shard"
        for sid, wall in (("cdiff", 105.0), ("cdiff-0", 2477.0), ("cdiff-1", 3069.0),
                          ("g14b", 600.0), ("hc", 120.0)):
            v.write_stamp(prev, {"id": sid, "ended": True, "rc": 0, "wall": wall})
        steps = {s: step(s) for s in ("hc", "g14b", "cdiff-4", "cdiff-5")}
        hosts = {"c1": {"ssh": "h", "kit": "/k", "ram": "/r", "jobs": 2}}
        params = {"head": HEAD, "head12": HEAD[:12], "prefix": "snap-t", "prev_state": str(prev),
                  **v.serial_parts("2026-12-29.2")}
        tr = FakeHosts()
        v.tick(steps, params, hosts, self.d / "st-sib", tr, log=lambda *_: None)
        started = [c.split("jobrun ", 1)[1].split()[0] for _, c in tr.started]
        self.assertEqual(started, ["snap-t-cdiff-4-1", "snap-t-cdiff-5-1"])

    def test_sh_scripts_have_no_bashisms(self):
        repo = Path(v.__file__).resolve().parent.parent.parent
        for rel in ("tools/snapshot/kit/source.sh", "tools/snapshot/agent/relay.sh",
                    "tools/snapshot/agent/cdiff-gather.sh", "handoff/configure-diff/cdiff.sh",
                    "handoff/configure-diff/after.sh", "handoff/configure-diff/merge.sh"):
            hits = v.bashisms((repo / rel).read_text(encoding="utf-8"))
            self.assertEqual(hits, [], f"{rel} has bashisms under sh: {hits}")
        self.assertEqual(v.lint_kit(repo / "tools/snapshot/agent"), [])


class SourceKitScript(Tmp):
    """tools/snapshot/kit/source.sh runs its two deterministic tools/deb/source.sh passes in parallel using
    separate work dirs, verifies sha256 identity, and cleans both work dirs. Trace: no spec clause (release tooling)."""

    def _run_source_sh(self, stub_body):
        repo = Path(v.__file__).resolve().parent.parent.parent
        script = repo / "tools/snapshot/kit/source.sh"
        role = self.d / "role"
        kit = self.d / "kit"
        (role / "tools/deb").mkdir(parents=True)
        kit.mkdir()
        (role / "tools/deb/source.sh").write_text(stub_body, encoding="utf-8")
        env = dict(os.environ, SNAP_ROLE=str(role), SNAP_KIT=str(kit), SNAP_HEAD=HEAD,
                   SNAP_EPOCH="1700000000", SNAP_SERIAL_N="1")
        r = subprocess.run(["sh", str(script)], env=env, capture_output=True, text=True)
        return r, kit

    def test_parallel_passes_succeed_and_clean_work_dirs(self):
        marker = self.d / "workdirs.log"
        stub = (
            "#!/bin/sh\n"
            "out=; work=\n"
            "while [ $# -gt 0 ]; do case $1 in --out) out=$2; shift 2;; --work) work=$2; shift 2;; esac; done\n"
            f"printf '%s\\n' \"$work\" >> '{marker}'\n"
            "mkdir -p \"$work\" \"$out\"\n"
            "echo same-dsc > \"$out/niji_1.dsc\"\n"
            "echo same-tar > \"$out/niji_1.orig.tar.xz\"\n"
        )
        r, kit = self._run_source_sh(stub)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("SOURCE: RESULT bad=0", r.stdout)
        seen = sorted(Path(p).name for p in marker.read_text().splitlines() if p.strip())
        self.assertEqual(seen, ["source-work-1", "source-work-2"])
        self.assertTrue((kit / "debs/source/niji_1.dsc").is_file())
        self.assertFalse((kit / "debs/source-again").exists())
        self.assertFalse((kit / "debs/source-work-1").exists())
        self.assertFalse((kit / "debs/source-work-2").exists())

    def test_differing_passes_fail_closed(self):
        stub = (
            "#!/bin/sh\n"
            "out=; work=\n"
            "while [ $# -gt 0 ]; do case $1 in --out) out=$2; shift 2;; --work) work=$2; shift 2;; esac; done\n"
            "mkdir -p \"$work\" \"$out\"\n"
            "printf '%s\\n' \"$work\" > \"$out/niji_1.dsc\"\n"
        )
        r, _ = self._run_source_sh(stub)
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("source: the two runs differ", r.stdout)
        self.assertIn("SOURCE: RESULT bad=1", r.stdout)


class ConfigureDiffShardAndMerge(Tmp):
    """End-to-end equivalence of sharded cdiff.sh (-S K/N) + merge.sh against a single serial cdiff.sh run on
    recorded probe fixtures. Trace: no spec clause (release tooling)."""

    SIDES = ("stockA", "stockB", "niji", "s239")

    def _side_tar(self, path, log_text):
        Path(path).parent.mkdir(parents=True, exist_ok=True)
        src = str(path) + ".log"
        Path(src).write_text(log_text, encoding="utf-8")
        with tarfile.open(path, "w") as tf:
            tf.add(src, arcname="./config.log")
        os.unlink(src)

    def _setup_fixtures(self):
        repo = Path(v.__file__).resolve().parent.parent.parent
        self.cdiff_dir = repo / "handoff/configure-diff"
        data = self.cdiff_dir / "testdata"
        stock = (data / "getcwd.stock.config.log").read_text(encoding="utf-8")
        killed = (data / "getcwd.killed.config.log").read_text(encoding="utf-8")
        real_s = (data / "real.stock.config.log").read_text(encoding="utf-8")
        real_n = (data / "real.niji.config.log").read_text(encoding="utf-8")

        def same(text, **over):
            d = {s: text for s in self.SIDES}
            d.update(over)
            return d

        self.first_dir = self.d / "first"
        self.rerun_dir = self.d / "rerun"
        first_pkgs = {
            "alpha": same(stock),
            "beta": same(real_s, niji=real_n),
            "gamma": same(stock, niji=killed),
            "delta": same(stock, niji=killed),
            "epsilon": same(real_s, niji=real_n, s239=real_n),
        }
        rerun_pkgs = {
            "gamma": same(stock),
            "delta": same(stock, niji=killed),
        }
        for root, mapping in ((self.first_dir, first_pkgs), (self.rerun_dir, rerun_pkgs)):
            for pkg, logs in mapping.items():
                for side, body in logs.items():
                    self._side_tar(root / pkg / f"{side}.tar", body)

        self.debs = self.d / "debs"
        self.debs239 = self.d / "debs239"
        self.debs.mkdir()
        self.debs239.mkdir()
        for name in ("libc6_1.deb", "libc-bin_1.deb", "libc6-dev_1.deb", "libc-dev-bin_1.deb"):
            (self.debs / name).write_text("deb\n")
        for name in ("libc6_2.39-1.deb", "libc-bin_2.39-1.deb", "libc6-dev_2.39-1.deb", "libc-dev-bin_2.39-1.deb"):
            (self.debs239 / name).write_text("deb239\n")
        self.keyring = self.d / "keyring.gpg"
        self.keyring.write_text("key\n")
        self.pkglist = self.d / "pkgs.list"
        self.pkglist.write_text("# comment\n\nalpha 1.0-1\nbeta 2.0-1\ngamma\ndelta 4.1-2\nepsilon 5.0-1\n")

        self.runner = self.d / "fake-pkg.sh"
        self.runner.write_text(
            "#!/bin/sh\n"
            "set -u\n"
            "case $1 in\n"
            "  */rerun) SRC=\"$CDIFF_TEST_RERUN/$2\" ;;\n"
            "  *) SRC=\"$CDIFF_TEST_FIRST/$2\" ;;\n"
            "esac\n"
            "mkdir -p \"$1/pkgs/$2/out\"\n"
            "cp \"$SRC/\"*.tar \"$1/pkgs/$2/out/\"\n"
            "printf 'cdiff: source %s got=%s\\ncdiff: configure niji rc=0 files=1\\n' \"$2\" \"$3\" > \"$1/pkgs/$2/out/status.txt\"\n"
        )
        self.env = dict(os.environ, CDIFF_PKG=str(self.runner),
                        CDIFF_TEST_FIRST=str(self.first_dir), CDIFF_TEST_RERUN=str(self.rerun_dir))

    def _tar_contents(self, path):
        with tarfile.open(path) as tf:
            return {m.name: tf.extractfile(m).read() for m in sorted(tf.getmembers(), key=lambda x: x.name) if m.isfile()}

    def _summary_lines(self, stdout):
        return [l for l in stdout.splitlines()
                if l.startswith(("TOTAL ", "TWO-SIDE ", "cdiff: RESULT ", "cdiff: kept "))]

    def test_two_shards_plus_merge_matches_serial_run(self):
        self._setup_fixtures()
        r_serial = self.d / "serial"
        r_sharded = self.d / "sharded"
        r_serial.mkdir()
        r_sharded.mkdir()
        (r_serial / "base.tar").write_text("base\n")
        (r_sharded / "base.tar").write_text("base\n")

        base_args = ["sh", str(self.cdiff_dir / "cdiff.sh"), "-m", "http://mirror.invalid", "-k", str(self.keyring),
                     "-d", str(self.debs), "-s", str(self.debs239), "-j", "2"]
        s1 = subprocess.run(base_args + ["-o", str(r_serial), str(self.pkglist)],
                            env=self.env, capture_output=True, text=True)
        self.assertEqual(s1.returncode, 0, s1.stdout + s1.stderr)
        s1b = subprocess.run(["python3", str(self.cdiff_dir / "diff.py"), str(r_serial), "--sides", "stockA,stockB"],
                             env=self.env, capture_output=True, text=True)
        self.assertEqual(s1b.returncode, 0, s1b.stdout + s1b.stderr)

        for k in ("0", "1"):
            sh = subprocess.run(base_args + ["-o", str(r_sharded), "-S", f"{k}/2", str(self.pkglist)],
                                env=self.env, capture_output=True, text=True)
            self.assertEqual(sh.returncode, 0, sh.stdout + sh.stderr)
            self.assertFalse((r_sharded / f"shard-{k}" / "diff.tsv").exists(), "shard must skip after.sh")
            self.assertFalse((r_sharded / f"shard-{k}" / "differing.tar").exists(), "shard must skip after.sh")

        self.assertEqual(sorted(os.listdir(r_sharded / "shard-0/pkgs")), ["alpha", "epsilon", "gamma"])
        self.assertEqual(sorted(os.listdir(r_sharded / "shard-1/pkgs")), ["beta", "delta"])

        m = subprocess.run(["sh", str(self.cdiff_dir / "merge.sh"), str(r_sharded), "2", "2"],
                           env=self.env, capture_output=True, text=True)
        self.assertEqual(m.returncode, 0, m.stdout + m.stderr)

        for fname in ("diff.tsv", "signals.tsv", "rerun.tsv", "as241.tsv", "noise.tsv", "summary.txt",
                      "diff-stockA-stockB.tsv", "summary-stockA-stockB.txt"):
            self.assertEqual((r_sharded / fname).read_text(), (r_serial / fname).read_text(),
                             f"{fname} differs between serial and 2-shard+merge")

        self.assertEqual(self._tar_contents(r_sharded / "differing.tar"),
                         self._tar_contents(r_serial / "differing.tar"))
        self.assertEqual(self._summary_lines(m.stdout), self._summary_lines(s1.stdout + s1b.stdout))

        # The merged stdout and diff.tsv satisfy steps.toml's cdiff step rules.
        st = v.load_steps()["cdiff"]
        cur = v.load_evidence(self.evidence("cdiff-merged", {"cdiff": m.stdout},
                                            files={"cdiff": {"diff.tsv": (r_sharded / "diff.tsv").read_text()}}))
        out, _ = v.judge({"cdiff": st}, cur, None, [])
        self.assertEqual(out[0]["status"], "pass", out[0]["why"])

        # Re-running merge.sh on the same dir is idempotent.
        m2 = subprocess.run(["sh", str(self.cdiff_dir / "merge.sh"), str(r_sharded), "2", "2"],
                            env=self.env, capture_output=True, text=True)
        self.assertEqual(m2.returncode, 0, m2.stdout + m2.stderr)
        self.assertEqual((r_sharded / "diff.tsv").read_text(), (r_serial / "diff.tsv").read_text())

    def test_shard_and_merge_reject_bad_inputs(self):
        self._setup_fixtures()
        r_bad = self.d / "bad"
        r_bad.mkdir()
        (r_bad / "base.tar").write_text("base\n")
        base_args = ["sh", str(self.cdiff_dir / "cdiff.sh"), "-m", "http://mirror.invalid", "-k", str(self.keyring),
                     "-d", str(self.debs), "-o", str(r_bad)]
        for bad_s in ("2/2", "0/0", "bad", "0/2/3"):
            r = subprocess.run(base_args + ["-S", bad_s, str(self.pkglist)], env=self.env, capture_output=True, text=True)
            self.assertEqual(r.returncode, 2, (bad_s, r.stdout, r.stderr))

        # Build shard 0 only; merge expecting 2 shards must fail.
        r0 = subprocess.run(base_args + ["-S", "0/2", str(self.pkglist)], env=self.env, capture_output=True, text=True)
        self.assertEqual(r0.returncode, 0, r0.stdout + r0.stderr)
        m_miss = subprocess.run(["sh", str(self.cdiff_dir / "merge.sh"), str(r_bad), "2"],
                                env=self.env, capture_output=True, text=True)
        self.assertNotEqual(m_miss.returncode, 0)

        # Build shard 1, then corrupt shard-1/pkglist.full; merge must fail.
        r1 = subprocess.run(base_args + ["-S", "1/2", str(self.pkglist)], env=self.env, capture_output=True, text=True)
        self.assertEqual(r1.returncode, 0, r1.stdout + r1.stderr)
        (r_bad / "shard-1/pkglist.full").write_text("other 1.0\n")
        m_mismatch = subprocess.run(["sh", str(self.cdiff_dir / "merge.sh"), str(r_bad), "2"],
                                    env=self.env, capture_output=True, text=True)
        self.assertNotEqual(m_mismatch.returncode, 0)

        # Restore pkglist.full, drop done=1 from shard.meta; merge must fail.
        shutil.copyfile(r_bad / "shard-0/pkglist.full", r_bad / "shard-1/pkglist.full")
        (r_bad / "shard-1/shard.meta").write_text("shard=1/2\n")
        m_incomplete = subprocess.run(["sh", str(self.cdiff_dir / "merge.sh"), str(r_bad), "2"],
                                      env=self.env, capture_output=True, text=True)
        self.assertNotEqual(m_incomplete.returncode, 0)

    def test_concurrent_shards_build_base_tar_once_with_format_tar(self):
        self._setup_fixtures()
        r_conc = self.d / "concurrent"
        r_conc.mkdir()
        stub_bin = self.d / "stub-bin"
        stub_bin.mkdir()
        call_log = self.d / "mmdebstrap.calls"
        mmdeb = stub_bin / "mmdebstrap"
        mmdeb.write_text(
            "#!/bin/sh\n"
            "set -u\n"
            "printf '%s\\n' \"$*\" >> \"$MMDEB_CALL_LOG\"\n"
            "fmt=auto; suite=; target=\n"
            "for a in \"$@\"; do\n"
            "    case $a in\n"
            "        --format=*) fmt=${a#--format=} ;;\n"
            "        --*) ;;\n"
            "        *) if [ -z \"$suite\" ]; then suite=$a; elif [ -z \"$target\" ]; then target=$a; fi ;;\n"
            "    esac\n"
            "done\n"
            "sleep 0.3\n"
            "if [ \"$fmt\" = tar ] || case $target in *.tar) true ;; *) false ;; esac; then\n"
            "    printf 'tar-payload\\n' > \"$target\"\n"
            "else\n"
            "    mkdir -p \"$target\"\n"
            "fi\n",
            encoding="utf-8",
        )
        os.chmod(mmdeb, 0o755)
        env = dict(self.env, PATH=f"{stub_bin}:{os.environ.get('PATH', '')}", MMDEB_CALL_LOG=str(call_log))
        base_args = ["sh", str(self.cdiff_dir / "cdiff.sh"), "-m", "http://mirror.invalid", "-k", str(self.keyring),
                     "-d", str(self.debs), "-s", str(self.debs239), "-j", "2", "-o", str(r_conc)]
        p0 = subprocess.Popen(base_args + ["-S", "0/2", str(self.pkglist)], env=env,
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        p1 = subprocess.Popen(base_args + ["-S", "1/2", str(self.pkglist)], env=env,
                              stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
        out0, err0 = p0.communicate(timeout=30)
        out1, err1 = p1.communicate(timeout=30)
        self.assertEqual(p0.returncode, 0, out0 + err0)
        self.assertEqual(p1.returncode, 0, out1 + err1)

        calls = [l for l in call_log.read_text(encoding="utf-8").splitlines() if l.strip()]
        self.assertEqual(len(calls), 1, f"mmdebstrap must run once under flock, got {len(calls)}: {calls}")
        argv = calls[0].split()
        self.assertIn("--format=tar", argv, calls[0])
        target = argv[argv.index("trixie") + 1]
        self.assertTrue(target.endswith(".tar"), f"temp target must end with .tar: {target}")
        self.assertNotEqual(Path(target).name, "base.tar", f"must build into a temp file before mv: {target}")

        base_tar = r_conc / "base.tar"
        self.assertTrue(base_tar.is_file() and not base_tar.is_dir(), "base.tar must be a regular file")
        self.assertEqual(base_tar.read_text(encoding="utf-8"), "tar-payload\n")

        m = subprocess.run(["sh", str(self.cdiff_dir / "merge.sh"), str(r_conc), "2", "2"],
                           env=env, capture_output=True, text=True)
        self.assertEqual(m.returncode, 0, m.stdout + m.stderr)

    def test_six_shards_across_two_hosts_plus_gather_and_merge_matches_serial(self):
        self._setup_fixtures()
        repo = Path(v.__file__).resolve().parent.parent.parent
        gather_sh = repo / "tools/snapshot/agent/cdiff-gather.sh"
        stub_bin = self.d / "stub-ssh-bin"
        stub_bin.mkdir()
        ssh_log = self.d / "ssh.log"
        stub_ssh = stub_bin / "ssh"
        stub_ssh.write_text(
            "#!/bin/sh\n"
            "set -u\n"
            "while [ $# -gt 0 ]; do case $1 in -o) shift 2;; -*) shift;; *) break;; esac; done\n"
            "host=$1; shift\n"
            "printf '%s\t%s\n' \"$host\" \"$*\" >> \"$STUB_SSH_LOG\"\n"
            "exec sh -c \"$*\"\n",
            encoding="utf-8",
        )
        os.chmod(stub_ssh, 0o755)

        r_serial = self.d / "serial-6"
        skl_ram = self.d / "skl-ram"
        zen_ram = self.d / "zen-ram"
        for d in (r_serial, skl_ram / "cdiff", zen_ram / "cdiff"):
            d.mkdir(parents=True)
            (d / "base.tar").write_text("base\n")

        base_args = ["sh", str(self.cdiff_dir / "cdiff.sh"), "-m", "http://mirror.invalid", "-k", str(self.keyring),
                     "-d", str(self.debs), "-s", str(self.debs239), "-j", "2"]
        s1 = subprocess.run(base_args + ["-o", str(r_serial), str(self.pkglist)],
                            env=self.env, capture_output=True, text=True)
        self.assertEqual(s1.returncode, 0, s1.stdout + s1.stderr)
        s1b = subprocess.run(["python3", str(self.cdiff_dir / "diff.py"), str(r_serial), "--sides", "stockA,stockB"],
                             env=self.env, capture_output=True, text=True)
        self.assertEqual(s1b.returncode, 0, s1b.stdout + s1b.stderr)

        for k in ("0", "1", "2", "3"):
            sh = subprocess.run(base_args + ["-o", str(skl_ram / "cdiff"), "-S", f"{k}/6", str(self.pkglist)],
                                env=self.env, capture_output=True, text=True)
            self.assertEqual(sh.returncode, 0, sh.stdout + sh.stderr)
        for k in ("4", "5"):
            sh = subprocess.run(base_args + ["-o", str(zen_ram / "cdiff"), "-S", f"{k}/6", str(self.pkglist)],
                                env=self.env, capture_output=True, text=True)
            self.assertEqual(sh.returncode, 0, sh.stdout + sh.stderr)

        gather_env = dict(os.environ, PATH=f"{stub_bin}:{os.environ.get('PATH', '')}",
                          STUB_SSH_LOG=str(ssh_log),
                          SNAP_SSH_ZEN1="fake-zen1", SNAP_RAM_ZEN1=str(zen_ram),
                          SNAP_SSH_SKYLAKE_SP="fake-skl", SNAP_RAM_SKYLAKE_SP=str(skl_ram))
        g = subprocess.run(["sh", str(gather_sh), "4", "5"], env=gather_env, capture_output=True, text=True)
        self.assertEqual(g.returncode, 0, g.stdout + g.stderr)
        self.assertIn("CDIFF-GATHER: RESULT shards=4,5 bad=0", g.stdout)

        m = subprocess.run(["sh", str(self.cdiff_dir / "merge.sh"), str(skl_ram / "cdiff"), "6", "2"],
                           env=self.env, capture_output=True, text=True)
        self.assertEqual(m.returncode, 0, m.stdout + m.stderr)

        for fname in ("diff.tsv", "signals.tsv", "rerun.tsv", "as241.tsv", "noise.tsv", "summary.txt",
                      "diff-stockA-stockB.tsv", "summary-stockA-stockB.txt"):
            self.assertEqual((skl_ram / "cdiff" / fname).read_text(), (r_serial / fname).read_text(),
                             f"{fname} differs between serial and 6-shard cross-host+gather+merge")
        self.assertEqual(self._tar_contents(skl_ram / "cdiff" / "differing.tar"),
                         self._tar_contents(r_serial / "differing.tar"))
        self.assertEqual(self._summary_lines(m.stdout), self._summary_lines(s1.stdout + s1b.stdout))


class ConfigureDiffGather(Tmp):
    """tools/snapshot/agent/cdiff-gather.sh copies completed configure-diff shards from zen1's RAM dir to
    skylake-sp's RAM dir over SSH, removes stale copies for retry idempotency, and fails closed when a shard is
    missing, incomplete, or fails transfer. Trace: no spec clause (release tooling)."""

    def _setup_gather(self):
        repo = Path(v.__file__).resolve().parent.parent.parent
        self.script = repo / "tools/snapshot/agent/cdiff-gather.sh"
        self.stub_bin = self.d / "stub-bin"
        self.stub_bin.mkdir()
        self.ssh_log = self.d / "ssh.log"
        stub_ssh = self.stub_bin / "ssh"
        stub_ssh.write_text(
            "#!/bin/sh\n"
            "set -u\n"
            "batch=0\n"
            "while [ $# -gt 0 ]; do\n"
            "    case $1 in\n"
            "        -o) [ \"${2:-}\" = \"BatchMode=yes\" ] && batch=1; shift 2 ;;\n"
            "        -*) shift ;;\n"
            "        *) break ;;\n"
            "    esac\n"
            "done\n"
            "host=$1\n"
            "shift\n"
            "printf '%s\tbatch=%s\t%s\n' \"$host\" \"$batch\" \"$*\" >> \"$STUB_SSH_LOG\"\n"
            "if [ -n \"${STUB_SSH_FAIL_MATCH:-}\" ]; then\n"
            "    case \"$host:$*\" in\n"
            "        *$STUB_SSH_FAIL_MATCH*) exit 255 ;;\n"
            "    esac\n"
            "fi\n"
            "exec sh -c \"$*\"\n",
            encoding="utf-8",
        )
        os.chmod(stub_ssh, 0o755)
        self.zen_ram = self.d / "zen1 ram"
        self.skl_ram = self.d / "skl ram"
        (self.zen_ram / "cdiff").mkdir(parents=True)
        self.skl_ram.mkdir(parents=True)

    def _make_shard(self, root, idx, done=True, extra="fresh"):
        sd = root / "cdiff" / f"shard-{idx}"
        (sd / "pkgs" / f"pkg-{idx}").mkdir(parents=True)
        (sd / "probes").mkdir(parents=True)
        (sd / "pkgs" / f"pkg-{idx}" / "status.txt").write_text(f"ok {extra}\n", encoding="utf-8")
        (sd / "probes" / f"pkg-{idx}.niji.tsv").write_text("probe\tyes\n", encoding="utf-8")
        (sd / "pkglist.full").write_text("pkg-4 1.0\npkg-5 1.0\n", encoding="utf-8")
        (sd / "pkgs.txt").write_text(f"{extra}-{idx}\n", encoding="utf-8")
        meta = f"shard={idx}/6\npackages=1\n" + ("done=1\n" if done else "")
        (sd / "shard.meta").write_text(meta, encoding="utf-8")

    def _run_gather(self, args, fail_match=""):
        env = dict(os.environ, PATH=f"{self.stub_bin}:{os.environ.get('PATH', '')}",
                   STUB_SSH_LOG=str(self.ssh_log), STUB_SSH_FAIL_MATCH=fail_match,
                   SNAP_SSH_ZEN1="fake-zen1", SNAP_RAM_ZEN1=str(self.zen_ram),
                   SNAP_SSH_SKYLAKE_SP="fake-skl", SNAP_RAM_SKYLAKE_SP=str(self.skl_ram))
        return subprocess.run(["sh", str(self.script)] + list(args), env=env, capture_output=True, text=True)

    def test_gather_copies_completed_shards_and_passes_step_rule(self):
        self._setup_gather()
        self._make_shard(self.zen_ram, 4, done=True)
        self._make_shard(self.zen_ram, 5, done=True)
        r = self._run_gather(["4", "5"])
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("CDIFF-GATHER: RESULT shards=4,5 bad=0", r.stdout)
        for idx in (4, 5):
            dst = self.skl_ram / "cdiff" / f"shard-{idx}"
            self.assertTrue((dst / "shard.meta").is_file())
            self.assertIn("done=1", (dst / "shard.meta").read_text(encoding="utf-8"))
            self.assertEqual((dst / "pkgs.txt").read_text(encoding="utf-8"), f"fresh-{idx}\n")
            self.assertEqual((dst / "pkgs" / f"pkg-{idx}" / "status.txt").read_text(encoding="utf-8"), "ok fresh\n")
        calls = [l for l in self.ssh_log.read_text(encoding="utf-8").splitlines() if l.strip()]
        self.assertTrue(calls and all("\tbatch=1\t" in l for l in calls), calls)

        st = v.load_steps()["cdiff-gather"]
        cur = v.load_evidence(self.evidence("gather-ok", {"cdiff-gather": r.stdout}, rcs={"cdiff-gather": r.returncode}))
        out, _ = v.judge({"cdiff-gather": st}, cur, None, [])
        self.assertEqual(out[0]["status"], "pass", out[0]["why"])

    def test_gather_is_idempotent_on_retry(self):
        self._setup_gather()
        self._make_shard(self.zen_ram, 4, done=True, extra="new")
        self._make_shard(self.skl_ram, 4, done=True, extra="stale")
        stale = self.skl_ram / "cdiff" / "shard-4" / "stale.txt"
        stale.write_text("must be removed\n", encoding="utf-8")
        r = self._run_gather(["4"])
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn("CDIFF-GATHER: RESULT shards=4 bad=0", r.stdout)
        self.assertFalse(stale.exists(), "stale files from an earlier attempt must be wiped before extracting")
        self.assertEqual((self.skl_ram / "cdiff" / "shard-4" / "pkgs.txt").read_text(encoding="utf-8"), "new-4\n")

    def test_gather_rejects_missing_or_incomplete_shards(self):
        self._setup_gather()
        self._make_shard(self.zen_ram, 4, done=True)
        # Missing shard-5 on zen1.
        r_miss = self._run_gather(["4", "5"])
        self.assertNotEqual(r_miss.returncode, 0)
        self.assertIn("CDIFF-GATHER: RESULT shards=4,5 bad=1", r_miss.stdout)
        self.assertFalse((self.skl_ram / "cdiff" / "shard-5").exists())

        # Incomplete shard-5 (no done=1 in shard.meta) must be rejected on zen1 before streaming.
        self._make_shard(self.zen_ram, 5, done=False)
        self.ssh_log.write_text("", encoding="utf-8")
        r_inc = self._run_gather(["5"])
        self.assertNotEqual(r_inc.returncode, 0)
        self.assertIn("CDIFF-GATHER: RESULT shards=5 bad=1", r_inc.stdout)
        self.assertFalse((self.skl_ram / "cdiff" / "shard-5").exists())
        self.assertNotIn("tar cf -", self.ssh_log.read_text(encoding="utf-8"),
                         "incomplete shard must be rejected on zen1 before streaming")

        # Empty or invalid shard arguments fail closed.
        r_empty = self._run_gather([])
        self.assertNotEqual(r_empty.returncode, 0)
        self.assertIn("CDIFF-GATHER: RESULT shards=none bad=1", r_empty.stdout)
        r_bad = self._run_gather(["4x"])
        self.assertNotEqual(r_bad.returncode, 0)
        self.assertIn("CDIFF-GATHER: RESULT shards=4x bad=1", r_bad.stdout)

    def test_gather_fails_closed_on_stream_failure(self):
        self._setup_gather()
        self._make_shard(self.zen_ram, 4, done=True)
        r = self._run_gather(["4"], fail_match="fake-zen1:*tar cf -*")
        self.assertNotEqual(r.returncode, 0)
        self.assertIn("CDIFF-GATHER: RESULT shards=4 bad=1", r.stdout)
        self.assertFalse((self.skl_ram / "cdiff" / "shard-4").exists())


class RetrySteps(Tmp):
    """validate.py run --retry: force named ended steps to start attempt + 1 while leaving other done steps untouched,
    and reject unknown step ids. Trace: no spec clause (release tooling)."""

    def setUp(self):
        super().setUp()
        self.steps = {"a": step("a"), "b": step("b"), "c": step("c", needs=["a"])}
        self.params = {"head": HEAD, "head12": HEAD[:12], "serial": "2026-12-24.1", "prefix": "snap-t",
                       "prev_head": PREV, "prev_serial": "2026-12-23.1"}
        self.hosts = {"c1": {"ssh": "h", "kit": "/k", "ram": "/r"}}
        self.st = self.d / "state"
        self.tr = FakeHosts()

    def labels(self):
        return [c.split("jobrun ", 1)[1].split()[0] for _, c in self.tr.started]

    def test_retry_bumps_attempt_for_ended_steps_and_leaves_others_untouched(self):
        v.tick(self.steps, self.params, self.hosts, self.st, self.tr, log=lambda *_: None)
        self.tr.end("snap-t-a-1", rc=0)
        self.tr.end("snap-t-b-1", rc=1)
        v.tick(self.steps, self.params, self.hosts, self.st, self.tr, log=lambda *_: None)
        self.tr.end("snap-t-c-1", rc=0)
        self.assertEqual(v.tick(self.steps, self.params, self.hosts, self.st, self.tr, log=lambda *_: None), 0)
        self.assertEqual(self.labels(), ["snap-t-a-1", "snap-t-b-1", "snap-t-c-1"])

        # Retry both a (rc=0) and b (rc=1); c stays untouched at attempt 1.
        retry = {"a", "b"}
        left = v.tick(self.steps, self.params, self.hosts, self.st, self.tr, log=lambda *_: None, retry=retry)
        self.assertEqual(left, 2)
        self.assertEqual(retry, set(), "started retries are consumed so --wait does not loop")
        self.assertEqual(self.labels(), ["snap-t-a-1", "snap-t-b-1", "snap-t-c-1", "snap-t-a-2", "snap-t-b-2"])
        self.assertEqual(v.read_stamp(self.st, "a")["attempt"], 2)
        self.assertEqual(v.read_stamp(self.st, "b")["attempt"], 2)
        self.assertEqual(v.read_stamp(self.st, "c")["attempt"], 1)

        self.tr.end("snap-t-a-2", rc=0)
        self.tr.end("snap-t-b-2", rc=0)
        self.assertEqual(v.tick(self.steps, self.params, self.hosts, self.st, self.tr,
                                log=lambda *_: None, retry=retry), 0)
        self.assertEqual(self.labels(), ["snap-t-a-1", "snap-t-b-1", "snap-t-c-1", "snap-t-a-2", "snap-t-b-2"])

        # A subsequent retry of b alone bumps 2 -> 3 while a stays at 2 and c stays at 1.
        v.tick(self.steps, self.params, self.hosts, self.st, self.tr, log=lambda *_: None, retry={"b"})
        self.assertEqual(self.labels()[-1], "snap-t-b-3")
        self.assertEqual(v.read_stamp(self.st, "a")["attempt"], 2)
        self.assertEqual(v.read_stamp(self.st, "b")["attempt"], 3)
        self.assertEqual(v.read_stamp(self.st, "c")["attempt"], 1)

    def test_retry_unblocks_dependent_and_orders_retried_chain(self):
        steps = {"a": step("a"), "b": step("b", needs=["a"])}
        v.tick(steps, self.params, self.hosts, self.st, self.tr, log=lambda *_: None)
        self.tr.end("snap-t-a-1", rc=1)
        self.assertEqual(v.tick(steps, self.params, self.hosts, self.st, self.tr, log=lambda *_: None), 0)
        self.assertEqual(v.plan_state(steps, self.params, self.st)["b"][0], "blocked")

        # Retrying failed a unblocks b once a-2 passes.
        retry = {"a"}
        v.tick(steps, self.params, self.hosts, self.st, self.tr, log=lambda *_: None, retry=retry)
        self.assertEqual(self.labels(), ["snap-t-a-1", "snap-t-a-2"])
        self.tr.end("snap-t-a-2", rc=0)
        v.tick(steps, self.params, self.hosts, self.st, self.tr, log=lambda *_: None, retry=retry)
        self.assertEqual(self.labels(), ["snap-t-a-1", "snap-t-a-2", "snap-t-b-1"])
        self.tr.end("snap-t-b-1", rc=0)
        self.assertEqual(v.tick(steps, self.params, self.hosts, self.st, self.tr, log=lambda *_: None), 0)

        # Retrying both a and b waits for a-3 to finish before starting b-2.
        retry2 = {"a", "b"}
        v.tick(steps, self.params, self.hosts, self.st, self.tr, log=lambda *_: None, retry=retry2)
        self.assertEqual(self.labels()[-1], "snap-t-a-3")
        self.assertEqual(retry2, {"b"})
        self.tr.end("snap-t-a-3", rc=0)
        v.tick(steps, self.params, self.hosts, self.st, self.tr, log=lambda *_: None, retry=retry2)
        self.assertEqual(self.labels()[-1], "snap-t-b-2")
        self.assertEqual(retry2, set())
        self.tr.end("snap-t-b-2", rc=0)
        self.assertEqual(v.tick(steps, self.params, self.hosts, self.st, self.tr,
                                log=lambda *_: None, retry=retry2), 0)

    def test_cli_run_retry_rejects_unknown_step_and_reruns_named_step(self):
        steps_file = self.d / "steps.toml"
        steps_file.write_text(
            "[[step]]\nid = 'ok'\nclass = 'c1'\npass = ['rc == 0']\n\n"
            "[[step]]\nid = 'fix'\nclass = 'c1'\npass = ['rc == 0']\n",
            encoding="utf-8",
        )
        hosts_file = self.d / "hosts.toml"
        hosts_file.write_text("[class.c1]\nssh = 'h'\nkit = '/k'\nram = '/r'\n", encoding="utf-8")
        st_dir = self.d / "cli-state"
        base = ["run", "--steps", str(steps_file), "--state", str(st_dir), "--head", HEAD,
                "--serial", "2026-12-24.1", "--epoch", "1", "--hosts", str(hosts_file)]

        # Unknown step id fails fast with exit 2 before creating state or touching hosts.
        self.assertEqual(v.main(base + ["--retry", "ok,no_such_step"]), 2)
        self.assertFalse(st_dir.exists())

        class AutoEndHosts(FakeHosts):
            def __init__(self, hosts):
                super().__init__()
                self.hosts = hosts

            def sh(self, cls, cmd, inp=None):
                rc, out = super().sh(cls, cmd, inp)
                if not cmd.startswith("cat "):
                    if len(self.started) > 8:
                        raise RuntimeError("retry loop exceeded bound")
                    lab = cmd.split("jobrun ", 1)[1].split()[0]
                    self.end(lab, rc=0)
                return rc, out

        saved_ssh, saved_ram = v.Ssh, v.check_ram_dirs
        created = []
        v.Ssh = lambda hosts: (created.append(AutoEndHosts(hosts)) or created[-1])
        v.check_ram_dirs = lambda hosts, tr: None
        try:
            self.assertEqual(v.main(base + ["--wait", "--interval", "0"]), 0)
            self.assertEqual(v.read_stamp(st_dir, "ok")["attempt"], 1)
            self.assertEqual(v.read_stamp(st_dir, "fix")["attempt"], 1)

            # --retry fix bumps fix 1 -> 2 while keeping ok at attempt 1, and exits cleanly under --wait.
            self.assertEqual(v.main(base + ["--retry", "fix", "--wait", "--interval", "0"]), 0)
            self.assertEqual(v.read_stamp(st_dir, "ok")["attempt"], 1)
            self.assertEqual(v.read_stamp(st_dir, "fix")["attempt"], 2)
            self.assertTrue(v.read_stamp(st_dir, "fix")["label"].endswith("-fix-2"))
            self.assertEqual(len(created[-1].started), 1, "only the named retry step should start")
        finally:
            v.Ssh, v.check_ram_dirs = saved_ssh, saved_ram


if __name__ == "__main__":
    unittest.main(verbosity=1)
