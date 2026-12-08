#!/usr/bin/env python3
"""CDIFF-RERUN-ON-SIGNAL: the configure diff reruns a package once when a conftest behind its difference was killed.

Trace: no spec clause (release tooling: the snapshot's configure diff, tools/snapshot/steps.toml step cdiff).

Fixtures (testdata/, written by a generator from the config.log files of a real cdiff run (inetutils, 2026-12-03.2 debs, job
cdiff-rerun-on-signal-real1 on mei; compiler flags shortened): the recorded check blocks and their cache lines.
  getcwd.stock.config.log   the getcwd long-file-name check as the stock side ran it ($? = 0, result yes)
  getcwd.killed.config.log  the same block with its conftest run ended by SIGALRM ($? = 142) and the answer it then
                            gives (result no, cache no), as config.log showed it in A-31 (RELEASE-SNAPSHOT-1202A-CDIFF)
  real.stock.config.log     a check whose answer really differs (no status >= 128 on any side), stock side
  real.niji.config.log      the same check, niji side
after.sh runs with CDIFF_PKG set to a recorded runner that copies prepared side tars instead of configuring, and
counts its calls, so "one rerun only" is checked by count.
"""
import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
DATA = os.path.join(HERE, "testdata")
sys.path.insert(0, HERE)
import signals  # noqa: E402

SIDES = ("stockA", "stockB", "niji", "s239")
RUNNER = """#!/bin/sh
# recorded pkg.sh: <run> <pkg> <ver>; copies $CDIFF_TEST_RERUN/<pkg>/*.tar into <run>/pkgs/<pkg>/out/
echo "$2" >> "$CDIFF_TEST_CALLS"
mkdir -p "$1/pkgs/$2/out"
cp "$CDIFF_TEST_RERUN/$2/"*.tar "$1/pkgs/$2/out/"
echo "cdiff: configure niji rc=0 files=1" > "$1/pkgs/$2/out/status.txt"
"""


def fixture(name):
    with open(os.path.join(DATA, name), encoding="utf-8") as f:
        return f.read()


def side_tar(path, log_text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    src = path + ".log"
    with open(src, "w", encoding="utf-8") as f:
        f.write(log_text)
    with tarfile.open(path, "w") as tf:
        tf.add(src, arcname="./config.log")
    os.unlink(src)


def package(root, pkg, logs):
    """pkgs/<pkg>/out/<side>.tar for every side, from {side: config.log text}."""
    for s in SIDES:
        side_tar(os.path.join(root, "pkgs", pkg, "out", s + ".tar"), logs[s])


def same(text, **over):
    d = {s: text for s in SIDES}
    d.update(over)
    return d


def tsv(path):
    with open(path, encoding="utf-8") as f:
        return [l.rstrip("\n").split("\t") for l in f][1:]


class Rerun(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="cdiff-rerun-")
        self.run_dir = os.path.join(self.tmp, "run")
        self.rec = os.path.join(self.tmp, "recorded")
        self.calls = os.path.join(self.tmp, "calls")
        self.runner = os.path.join(self.tmp, "runner.sh")
        with open(self.runner, "w") as f:
            f.write(RUNNER)
        open(self.calls, "w").close()
        self.stock = fixture("getcwd.stock.config.log")
        self.killed = fixture("getcwd.killed.config.log")
        self.real = (fixture("real.stock.config.log"), fixture("real.niji.config.log"))

    def tearDown(self):
        shutil.rmtree(self.tmp)

    def after(self, pkgs):
        with open(os.path.join(self.run_dir, "pkglist"), "w") as f:
            f.write("".join("%s 1.0-1\n" % p for p in pkgs))
        env = dict(os.environ, CDIFF_PKG=self.runner, CDIFF_TEST_RERUN=self.rec, CDIFF_TEST_CALLS=self.calls)
        r = subprocess.run(["sh", os.path.join(HERE, "after.sh"), self.run_dir, "2"], env=env,
                           capture_output=True, text=True)
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        with open(self.calls) as f:
            return r.stdout, f.read().split()

    def recorded_rerun(self, pkg, logs):
        for s in SIDES:
            side_tar(os.path.join(self.rec, pkg, s + ".tar"), logs[s])

    def test_fixtures_are_the_pair_described(self):
        st = signals.checks(self.stock)
        kl = signals.checks(self.killed)
        self.assertEqual(set(st), set(kl), "the killed log is the stock log's checks")
        hit = [n for n in kl if kl[n][0] >= 128]
        self.assertEqual(len(hit), 1, kl)
        self.assertEqual(kl[hit[0]][0], 142)
        self.assertNotEqual(kl[hit[0]][1], st[hit[0]][1], "the killed check answers differently")
        self.assertLess(st[hit[0]][0], 128)
        rs, rn = (signals.checks(t) for t in self.real)
        self.assertTrue(all(v[0] < 128 for v in list(rs.values()) + list(rn.values())), "no signal in the real pair")
        self.assertTrue(any(rs[n][1] != rn.get(n, (0, None))[1] for n in rs), "the real pair differs")

    def test_killed_then_rerun_agrees_drops_the_rows_and_a_real_difference_is_not_rerun(self):
        package(self.run_dir, "inetutils", same(self.stock, niji=self.killed))
        package(self.run_dir, "realpkg", same(self.real[0], niji=self.real[1]))
        self.recorded_rerun("inetutils", same(self.stock))
        out, calls = self.after(["inetutils", "realpkg"])
        self.assertEqual(calls, ["inetutils"], "one rerun, of the killed package only")
        sig = tsv(os.path.join(self.run_dir, "signals.tsv"))
        self.assertEqual([(r[0], r[1], r[2]) for r in sig], [("inetutils", "niji", "142")])
        rows = tsv(os.path.join(self.run_dir, "diff.tsv"))
        self.assertFalse([r for r in rows if r[0] == "inetutils"], "the rerun agrees: the row is dropped")
        self.assertTrue([r for r in rows if r[0] == "realpkg"], "the real difference stays")
        rr = tsv(os.path.join(self.run_dir, "rerun.tsv"))
        self.assertTrue(rr and all(r[0] == "inetutils" and r[2:] == ["dropped", "rerun-agrees"] for r in rr), rr)
        self.assertIn("cdiff: RESULT rerun=1 rerun-kept=0 rerun-dropped=%d" % len(rr), out)
        with open(os.path.join(self.run_dir, "summary.txt")) as f:
            self.assertIn("rerun:kept=0,dropped=%d" % len(rr), f.read())
        with tarfile.open(os.path.join(self.run_dir, "differing.tar")) as tf:
            names = sorted(tf.getnames())
        self.assertEqual(names, ["pkgs/realpkg/out/%s.tar" % s for s in sorted(SIDES)],
                         "differing.tar keeps the differing package's tars only")

    def test_killed_then_rerun_still_differs_keeps_the_rows_and_never_reruns_twice(self):
        package(self.run_dir, "inetutils", same(self.stock, niji=self.killed))
        self.recorded_rerun("inetutils", same(self.stock, niji=self.killed))
        out, calls = self.after(["inetutils"])
        self.assertEqual(calls, ["inetutils"], "the rerun is killed again: still only one rerun")
        rows = tsv(os.path.join(self.run_dir, "diff.tsv"))
        self.assertTrue(rows and all(r[0] == "inetutils" and r[6] == "libniji-vs-both" for r in rows), rows)
        rr = tsv(os.path.join(self.run_dir, "rerun.tsv"))
        self.assertEqual(len(rr), len(rows))
        self.assertTrue(all(r[2:] == ["kept", "still-differs"] for r in rr), rr)
        self.assertIn("cdiff: RESULT rerun=1 rerun-kept=%d rerun-dropped=0" % len(rows), out)
        with tarfile.open(os.path.join(self.run_dir, "differing.tar")) as tf:
            names = sorted(tf.getnames())
        self.assertEqual(names, sorted(["pkgs/inetutils/out/%s.tar" % s for s in SIDES] +
                                       ["rerun/pkgs/inetutils/out/%s.tar" % s for s in SIDES]))

    def test_no_signal_no_rerun(self):
        package(self.run_dir, "realpkg", same(self.real[0], niji=self.real[1]))
        out, calls = self.after(["realpkg"])
        self.assertEqual(calls, [])
        self.assertTrue(tsv(os.path.join(self.run_dir, "diff.tsv")))
        self.assertEqual(tsv(os.path.join(self.run_dir, "rerun.tsv")), [])
        self.assertIn("cdiff: RESULT rerun=0 rerun-kept=0 rerun-dropped=0", out)

    def test_a_check_killed_alike_on_every_side_does_not_rerun(self):
        # The killed log on all four sides: no row, and no differing result for signals.py either.
        package(self.run_dir, "inetutils", same(self.killed))
        package(self.run_dir, "realpkg", same(self.real[0], niji=self.real[1]))
        self.assertEqual(signals.signalled(self.run_dir, "inetutils"), [])
        _, calls = self.after(["inetutils", "realpkg"])
        self.assertEqual(calls, [])


if __name__ == "__main__":
    unittest.main()
