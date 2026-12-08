# GATE-XTASK-TESTS-PATH handoff (shift 1 -> shift 2)

Branch task/gate-xtask-tests-path, based on next c356487b9. No code change yet: shift 1 measured and chose the cut.
Role keke:~/w/n3 (synced, cold). keke slots are 4 cores: measurement jobs use `SLOT_SIZE=L` (8) + taskset to 6 CPUs.

## Decision rule (stated before measuring)
Cut whichever is biggest and keeps coverage: build of the xtask test binary if it dominates the beside step; else the
slowest tests (cheaper, proving the same); else the selection (only xtask tests the change can affect).

## Before (job gxtp-before2, keke, 6 CPUs, LDCONFIG-QUIET replay @87b02b5ea)
Replay tree: keke:/mnt/nvme/claude/GATE-XTASK-TESTS-PATH/replay-before (git archive + `.changed`; warm target/).
Scripts: keke:~/work/GATE-XTASK-TESTS-PATH/ (measure.sh, pertest.py, probe-reads.sh, reads.py, execsplit.py).

| what | s |
|---|---|
| gate, cold role | 2016 |
| gate, warm (twice) | 768 / 766 |
| warm "xtask tests that run no products" | 705 (critical path; build 0.1 s: ALL RUN) |
| of it: unit tests (707) / header_p2_fixed_rows / website | 637 / 51 / 13 |
| xtask test binary rebuild after touch / xtask bin | 126 / 98 |
| unit tests alone (716) | 534 wall, 1679 s sum of per-test |
| s12 network_headers_pass_header_check (contended / alone) | 441 / 375 wall, alone 1184 user + 858 sys |
| s19 diagnostic_attributes_match_the_reference / nonnull_columns_are_the_probes | 189 / 166 (attr_probe.py) |
| headers::tests::every_table_row_is_emitted_and_matches_the_tables | 74 |
| next-longest chain beside it (test -p niji, then native) | 122 + 141 |

Why LDCONFIG-QUIET runs the whole xtask suite: glibc-functional-spec.md is named by xtask/src/spec.rs and
spec/clauses.tsv by affected.rs (readers_of / bounded set -> `sel.xtask_tests = true`, the whole suite).

## Findings that decide the design
- Selection is NOT the honest cut: header_check.py imports header_probe.py, which reads glibc-functional-spec.md
  (line ~185, `candidates()`), so a spec edit can reach the s12 header test through Python; a Rust module closure
  (/home/claude/w/.scratch/GATE-XTASK-TESTS-PATH/closure.py estimate: 35/117 modules kept, 777 s of 1679 s) would drop it unsoundly.
- The s12 test is CPU-bound alone (2042 CPU-s / 375 s): 63,770 compiler runs (strace, gxtp-reads), 46,296
  `-fsyntax-only`; ~26,000 are compile_unit's config units (header_check.py), 11,938 form.py, 11,044 a C++
  linkage check (temp dir niji-cxx-linkage-*), 9,826 from stdin (`-`), 2,082 `gcc -print-file-name=include`.
- gcc 13.3 writes `-MD -MF` deps with -fsyntax-only, for stdin (`-: inc/a.h`) and even when the unit fails.

## Chosen cut (shift 2 implements)
A content-keyed result cache for the header check's compiler runs, sound by construction:
- new spec/tools/unit_cache.py; header_check.py installs it as a wrapper of `subprocess.run` BEFORE fork_problems,
  so the slice modules' compiles (form, dup, features, aliases, s11, s12, s26) are covered without editing them.
  Same for attr_probe.py (s19) and the standalone header_checks/s12.py run if they use subprocess.run.
- Cached: gcc/g++ with `-fsyntax-only`, no `-M*` already, no `-o`; and `-print-file-name=include` (memo per run).
- Key: sha256(cmd with the run's work dir normalized, stdin/unit text, compiler identity (`--version` + stat of
  `-print-prog-name=cc1/cc1plus`), the recursive file-name listing of every -isystem/-I/-iquote/-idirafter dir).
- Entry valid only if every dep (from -MD) still has the same content digest (memoized per run).
- Store only rc 0 with empty stdout and stderr (replay is then path-independent and identical).
- Store: target/header-check-cache/ (one pickle, dep sets interned; merge-on-write via tmp + rename).
- Off switch (env NIJI_HEADER_CHECK_CACHE=0 or --no-cache): header_check_parallel_prints_the_serial_result counts
  live compilers, so it must run uncached.
- Tests (extend s12.rs tests, no new file): on a copy of libc-include, run twice (second all hits), then (a) edit an
  included header to #error -> must FAIL; (b) add a shadowing file to an include dir -> must miss; (c) change the
  compiler identity -> miss. Plants via `cargo xtask plants`: drop the dep check, drop the listing, cache a failing
  result, skip the work-dir normalization.
- Then: claim posted on the team channel (header_check.py, new unit_cache.py, s12.rs tests).

## Next steps
1. Implement unit_cache.py + header_check.py hook; measure on the replay (warm twice) with measure.sh.
2. Same hook in attr_probe.py if its compiles go through subprocess.run.
3. Precheck, gate (`cargo xtask affected --run`), plants, full tier once (`--tier full --run`), after-table.

## Still running at handoff
keke job gxtp-reads (probe-reads.sh, strace of the other heavy tests); traces in /dev/shm/claude/GATE-XTASK-TESTS-PATH/reads/.
