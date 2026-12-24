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


class DedupAndShard(unittest.TestCase):
    """Deduplicate package entries (keeping the last occurrence in kept-entry order) before sharding and merging.

    Trace: no spec clause (release tooling).
    """

    def setUp(self):
        self.tmp = tempfile.mkdtemp(prefix="cdiff-dedup-")
        self.first = os.path.join(self.tmp, "first")
        self.debs = os.path.join(self.tmp, "debs")
        self.debs239 = os.path.join(self.tmp, "debs239")
        os.makedirs(self.debs)
        os.makedirs(self.debs239)
        for name in ("libc6_1.deb", "libc-bin_1.deb", "libc6-dev_1.deb", "libc-dev-bin_1.deb"):
            with open(os.path.join(self.debs, name), "w", encoding="utf-8") as f:
                f.write("deb\n")
        for name in ("libc6_2.39-1.deb", "libc-bin_2.39-1.deb", "libc6-dev_2.39-1.deb", "libc-dev-bin_2.39-1.deb"):
            with open(os.path.join(self.debs239, name), "w", encoding="utf-8") as f:
                f.write("deb239\n")
        self.keyring = os.path.join(self.tmp, "keyring.gpg")
        with open(self.keyring, "w", encoding="utf-8") as f:
            f.write("key\n")
        stock = fixture("getcwd.stock.config.log")
        real_s, real_n = fixture("real.stock.config.log"), fixture("real.niji.config.log")
        for pkg, logs in (("alpha", same(stock)), ("beta", same(real_s, niji=real_n)),
                          ("exim4", same(stock)), ("shadow", same(stock))):
            for s in SIDES:
                side_tar(os.path.join(self.first, pkg, s + ".tar"), logs[s])
        self.runner = os.path.join(self.tmp, "fake-pkg.sh")
        with open(self.runner, "w", encoding="utf-8") as f:
            f.write(
                "#!/bin/sh\n"
                "set -u\n"
                'printf "%s %s\\n" "$2" "$3" >> "$CDIFF_TEST_CALLS"\n'
                'mkdir -p "$1/pkgs/$2/out"\n'
                'cp "$CDIFF_TEST_FIRST/$2/"*.tar "$1/pkgs/$2/out/"\n'
                'printf "cdiff: source %s got=%s\\ncdiff: configure niji rc=0 files=1\\n" "$2" "$3" > "$1/pkgs/$2/out/status.txt"\n'
            )

    def tearDown(self):
        shutil.rmtree(self.tmp)

    def test_duplicate_packages_dedup_before_sharding_and_merge(self):
        pkglist = os.path.join(self.tmp, "stage2.list")
        # Duplicate entries sit at opposite parities so without dedup they would land in different shards.
        with open(pkglist, "w", encoding="utf-8") as f:
            f.write(
                "# duplicate source packages with different versions\n\n"
                "exim4 4.98-1\n"
                "alpha 1.0-1\n"
                "beta 2.0-1\n"
                "exim4 4.98-2\n"
                "shadow 1:4.13-1\n"
                "shadow 1:4.13-2\n"
            )
        expected_list = ["alpha 1.0-1", "beta 2.0-1", "exim4 4.98-2", "shadow 1:4.13-2"]

        r_sharded = os.path.join(self.tmp, "sharded")
        os.makedirs(r_sharded)
        with open(os.path.join(r_sharded, "base.tar"), "w", encoding="utf-8") as f:
            f.write("base\n")
        sharded_calls = os.path.join(self.tmp, "sharded.calls")
        open(sharded_calls, "w", encoding="utf-8").close()

        env = dict(os.environ, CDIFF_PKG=self.runner, CDIFF_TEST_FIRST=self.first, CDIFF_TEST_CALLS=sharded_calls)
        base_args = ["sh", os.path.join(HERE, "cdiff.sh"), "-m", "http://mirror.invalid",
                     "-k", self.keyring, "-d", self.debs, "-s", self.debs239, "-j", "2"]

        for k in ("0", "1"):
            r = subprocess.run(base_args + ["-o", r_sharded, "-S", f"{k}/2", pkglist],
                               env=env, capture_output=True, text=True)
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
            with open(os.path.join(r_sharded, f"shard-{k}", "pkglist.full"), encoding="utf-8") as f:
                self.assertEqual(f.read().splitlines(), expected_list)

        self.assertEqual(sorted(os.listdir(os.path.join(r_sharded, "shard-0", "pkgs"))), ["alpha", "exim4"])
        self.assertEqual(sorted(os.listdir(os.path.join(r_sharded, "shard-1", "pkgs"))), ["beta", "shadow"])
        with open(sharded_calls, encoding="utf-8") as f:
            called = sorted(f.read().splitlines())
        self.assertEqual(called, sorted(expected_list))

        m = subprocess.run(["sh", os.path.join(HERE, "merge.sh"), r_sharded, "2", "2"],
                           env=env, capture_output=True, text=True)
        self.assertEqual(m.returncode, 0, m.stdout + m.stderr)
        self.assertNotIn("duplicate package", m.stdout + m.stderr)
        self.assertEqual(sorted(os.listdir(os.path.join(r_sharded, "pkgs"))), ["alpha", "beta", "exim4", "shadow"])
        with open(os.path.join(r_sharded, "pkgs", "exim4", "out", "status.txt"), encoding="utf-8") as f:
            self.assertIn("got=4.98-2", f.read())
        with open(os.path.join(r_sharded, "pkgs", "shadow", "out", "status.txt"), encoding="utf-8") as f:
            self.assertIn("got=1:4.13-2", f.read())

        # Unsharded mode runs the same deduplicated set without configuring older duplicates.
        r_serial = os.path.join(self.tmp, "serial")
        os.makedirs(r_serial)
        with open(os.path.join(r_serial, "base.tar"), "w", encoding="utf-8") as f:
            f.write("base\n")
        serial_calls = os.path.join(self.tmp, "serial.calls")
        open(serial_calls, "w", encoding="utf-8").close()
        serial_env = dict(env, CDIFF_TEST_CALLS=serial_calls)
        s = subprocess.run(base_args + ["-o", r_serial, pkglist], env=serial_env, capture_output=True, text=True)
        self.assertEqual(s.returncode, 0, s.stdout + s.stderr)
        with open(os.path.join(r_serial, "pkglist"), encoding="utf-8") as f:
            self.assertEqual(f.read().splitlines(), expected_list)
        with open(serial_calls, encoding="utf-8") as f:
            self.assertEqual(sorted(f.read().splitlines()), sorted(expected_list))
        with open(os.path.join(r_sharded, "diff.tsv"), encoding="utf-8") as fs, \
             open(os.path.join(r_serial, "diff.tsv"), encoding="utf-8") as fr:
            self.assertEqual(fs.read(), fr.read())

        # merge.sh stays strict if a duplicate package ever appears across shards.
        shutil.copytree(os.path.join(r_sharded, "shard-0", "pkgs", "alpha"),
                        os.path.join(r_sharded, "shard-1", "pkgs", "alpha"))
        m_dup = subprocess.run(["sh", os.path.join(HERE, "merge.sh"), r_sharded, "2", "2"],
                               env=env, capture_output=True, text=True)
        self.assertNotEqual(m_dup.returncode, 0)
        self.assertIn("duplicate package alpha in shard 1", m_dup.stderr)


if __name__ == "__main__":
    unittest.main()
