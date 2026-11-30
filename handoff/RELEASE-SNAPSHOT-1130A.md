# RELEASE-SNAPSHOT-1130A: snapshot 2026-11-30.1 of 4695df006 (GAPS-S and GAPS-T) through tools/snapshot/validate.py

## State
* Branch `task/release-snapshot-1130a`; code head 2eccb4a38 (gate-2, plants-2 and precheck ran on it); the commit
  after it holds only this note, the plants results and the report. Snapshot head
  `4695df0062460be1a09a1578361e2f729a30767b`, serial **2026-11-30.1**, previous 29.2 (1129B's `st292`).
* Stage-1 debs: keke `~/release-staging/snapshot-20261130.1/` (the driver's `stage` step; SHA256SUMS checked).
* Agent side: `~/w/.scratch/RELEASE-SNAPSHOT-1130A/` (`st301/` state: report.txt, verdict.json; `hosts.toml`;
  `status.sh [sleep] [lines]`; `tools/restart.sh`; `kit.sh SRC DST` = kit + lint with this run's excludes;
  `kit/` = the new kit scripts as installed; `run-full-1.log`).
* Kits: keke `~/work/snap-20261130.1/` (zen1), mei `~/work/snap-20261130.1/` (skylake-sp) and
  mei `~/work/snap-20261130.1-role/` (role). Copy these for the next snapshot.

## Verdict: SNAPSHOT-READY 4695df006 (112 pass, 1 fail, 0 not run; differences: 0 new, 19 recorded; wall 10666 s, 1129B 9915 s)
* FAIL advisory hdrdiff: rc=0, wanted == 1 (previous): 29.2 removed two internal guard macros (rc 1), 30.1 removes
  no name (rc 0); recorded as A-14, the rc == prev rule stays advisory-failed this once.
* New steps at 30.1: aaproto diff=0 (35 lines, first IPPROTO_IP, protocol 0 -> ip, as stock and Yohane's repro);
  jemcpp make_rc=0, repro_fail=0 (jemalloc_cpp.o 20 text symbols). hc (GAPS-S and GAPS-T sweeps inside) passed.
* g14b, g14bstock rc 1 as at 29.2; heapnode rc 101 (the known test); cdiff TOTAL packages=436 probes=183016
  differing=5 (29.2: 437, 183016, 5).

## What changed in the kit and the registry
* The role class moved to this story's role (mei `~/w/s1`). Its kit is a separate dir (`-role` suffix) because the
  relay cleans the skylake-sp kit (`rm -rf debs tree ...`) on the same host; shiki's 29.2 role kit was copied to mei
  `~/work/snap-20261129.2-role/` (excludes as `kit`) and `validate.py kit` ran from there. Done by hand: finding below.
* Kit copy excludes 1129B's list plus `hc-overlay` (1129B), `gai-p23*` and `gn/libgo.sh`, `gn/units.sh`: run outputs
  (gaimass copies its oracle stamps, gn.sh regenerates the two scripts) that made `lint` report 8 + 5 literal
  serials. Removed from the new kits; lint 0 on all three, mismatches 0.
* hc already runs header_check's "macro order" (GAPS-S -dD sweep) and "cxx linkage" (GAPS-T sweep, Yohane's math.h
  repro as units) fragments on system, coexist and tree, so no step for those. New blocking steps (zen1, needs pull)
  for what hc does not run:
  * `aaproto` (aaproto.sh, aa/: apparmor 4.1.0 Debian source + t.c): the af_protos.h rule taken from libapparmor's
    Makefile.am, run by make on stock, system and coexist; table and first-match lookup equal stock's.
  * `jemcpp` (jemcpp.sh, jem/: jemalloc 5.3.0-3 Debian source + repro.cc): jemalloc_cpp.o/.pic.o with jemalloc's
    configure and flags against the system libc6-dev; Yohane's repro for gnu++23, c++17, c++98 (stock control).
  * Controls on 29.2's debs: aaproto diff=112 (first IPPROTO_AH, protocol 0 -> hopopts); jemcpp make_rc=2,
    46 errors, repro_fail=3. At 30.1: diff=0 (35 lines, first IPPROTO_IP, 0 -> ip); make_rc=0, repro_fail=0.
* allowed.toml: A-14 (hdrdiff rc 1 -> 0, serial 30.1), A-15 (aaproto/jemcpp new-step), A-16 (start-up counts moved
  by <= 2 instructions on byte-identical libc.so.6/ld.so, reference moved likewise; serial 30.1).

## Findings for the driver (not fixed here)
* Moving the role class to another host is a hand step (cross-host kit copy; the role kit must not share a dir
  with a class the relay writes to). Fix: `kit` accepts `host:path` as source, and `run` refuses two classes
  that resolve to the same ssh host and kit dir.
* `kit` copies the previous run's outputs (gai-p23x stamps, gn's regenerated scripts). Fix: steps declare their
  outputs under the kit (some do, via `outputs`), and `kit` excludes every declared output.
* Start-up count lines are compared exactly, and the count moves by 1-2 instructions between runs on identical
  binaries (A-8 at 29.2, A-16 now). RULING NEEDED (a bound): compare within the step's own min..max spread when
  products-so.sha equals the previous snapshot's, or keep a per-serial entry each time.

## Exact next step
Publish 30.1 (coordinator). Land this branch (steps, test, allowed entries). The next snapshot copies the three
kits above with `kit.sh` from this scratch (its exclude list) and runs `validate.py run` plus `verdict`.
