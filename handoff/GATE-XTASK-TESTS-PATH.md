# GATE-XTASK-TESTS-PATH handoff (shift 2 -> shift 3)

Branch task/gate-xtask-tests-path. Role keke:~/w/n3. Decision id reserved: D-X.192 (record not written yet).
Measurement jobs: `SLOT_SIZE=L` must be in jobrun's OWN environment (`ssh keke 'SLOT_SIZE=L setsid nohup ~/bin/jobrun
<label> probe -- sh -c "~/bin/gate 16G bash <script> ..."' `): jobrun takes the slot itself; inside gate it is ignored.
Then taskset to 6 CPUs (the scripts do).

## Before (shift 1; job gxtp-before2, keke, 6 CPUs, LDCONFIG-QUIET replay @87b02b5ea)
Replay tree keke:/mnt/nvme/claude/GATE-XTASK-TESTS-PATH/replay-before (warm target/). Scripts keke:~/work/GATE-XTASK-TESTS-PATH/.

| what | s |
|---|---|
| gate warm (twice) | 768 / 766 |
| warm "xtask tests that run no products" | 705 (build 0.1 s: all run) |
| unit tests alone (716) | 534 wall, 1679 s sum of per-test |
| s12 network_headers_pass_header_check alone | 375 wall (1184 user + 858 sys) |
| s19 diagnostic_attributes_match_the_reference / nonnull_columns_are_the_probes | 189 / 166 (single-threaded) |
| headers::tests::every_table_row_is_emitted_and_matches_the_tables | 74 |

Shift 2 trial (try3, uncached because of the bug below): header_check.py whole, 6 CPUs: 362 / 385 s wall,
~1150 user + 810 sys; 28,737 subprocess.run calls seen in header_check's processes (27,526 compiler units).

## Done in shift 2 (uncommitted work committed as WIP at the end of shift 2)
- NEW spec/tools/unit_cache.py: wraps subprocess.run; gcc/g++ `-fsyntax-only` runs only. Key: canonical argv (input
  files by content, absolute include dirs by position), stdin text, compiler identity (driver + cc1 + cc1plus content),
  gcc's env vars, recursive name listing of every search dir (explicit, or implicit without -nostdinc) + which are one
  dir. Valid only if every `-MD` dep has the same content. Stores rc + stdout + stderr (any rc; outputs <= 256 KiB) with
  input/dir paths replaced by position tokens and put back on replay. Refuses: main file naming a header other than
  `<...>`, outputs the caller lets through or merges (stderr=STDOUT), -o/-c/-S/-E/-M*, path-moving options, unknown
  options with '/'. `-print-file-name=` memo per process. Store target/header-check-cache/store.pkl (or
  NIJI_HEADER_CHECK_CACHE_DIR), shards per process merged under flock, 30-day prune. Off: NIJI_HEADER_CHECK_CACHE=0,
  NIJI_TRAIN=1 (the train gate runs every compiler: put in D-X.192 as RULING NEEDED, recommend keep it off there).
  NIJI_HEADER_CHECK_CACHE_STATS=1 prints counts by reason.
- spec/tools/header_check.py: imports unit_cache; `--no-cache`; install after limit_compilers (a hit takes no slot);
  `unit_cache.flush()` in the forked problems children; summary line to stderr at the end.
- xtask/src/headers/slices/s12.rs: parallel test now sets NIJI_HEADER_CHECK_CACHE=0; NEW test fn
  header_check_cache_follows_its_inputs (same file: cached == uncached output/list; unchanged tree all reused;
  features.h #error; put back -> reused; stdarg.h shadow; wrapper compilers; direct python section: `"..."` include
  rule and stdin key). NOT COMPILED YET.
- handoff/GATE-XTASK-TESTS-PATH-plants.txt: 7 plants on unit_cache.py.
- BUG FIXED just now (not yet re-tried): the arg loop started at args[0] ("gcc" parsed as an input: everything was
  "not cacheable: input language"). Now `i = 1`.

## Findings
- attr_probe.py (s19) compiles objects (-c -o, -O2, then nm -u; warnings need the optimiser), so the exact cache does
  not reach it (object has the source path). s19 stays out of this cut; say so in the report (next lever: its
  compiles are independent units, could run in threads; after s12 is cut the step is roughly CPU-bound, ~210-250 s est.).
- Plants copies prune target/ except cargo cache, so the header-check cache starts empty in each plants run.

## Next steps
1. Sync role; rerun trial: `SLOT_SIZE=L ... jobrun gate-xtask-tests-path-try4 probe -- sh -c "~/bin/gate 16G bash
   ~/work/GATE-XTASK-TESTS-PATH/try.sh ~/w/n3 2"` (try.sh: 2 cached runs + 1 uncached, compares out/list). Look at the
   not-cacheable reasons; fix what is cheap.
2. cargo xtask clippy + `cargo test -p xtask --bin xtask -- header_check` on the role; fix the new test.
3. Write records/decisions/D-X/D-X.192.toml (cache design, NIJI_TRAIN off, s19 not reached) and
   docs/release-notes.d/GATE-XTASK-TESTS-PATH.md if user-visible (tooling only: probably not needed); mention cache in
   header_check.py docstring.
4. After-measurement: copy unit_cache.py + header_check.py + s12.rs into a copy of the replay tree, measure.sh twice.
5. Commit, precheck, gate, plants (`cargo xtask plants handoff/GATE-XTASK-TESTS-PATH-plants.txt --dir
   /dev/shm/claude/GATE-XTASK-TESTS-PATH/plants-1`), full tier once (`cargo xtask affected --tier full --run`).
6. Correct developer KNOWLEDGE.md line about SLOT_SIZE (done in shift 2), report json, hand-back.
