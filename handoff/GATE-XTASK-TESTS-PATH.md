# GATE-XTASK-TESTS-PATH handoff (shift 3 -> shift 4)

Branch task/gate-xtask-tests-path. Role keke:~/w/n3. Decision id reserved: D-X.192 (record NOT written yet).
Measurement jobs: `SLOT_SIZE=L` must be in jobrun's OWN environment (`ssh keke 'SLOT_SIZE=L setsid nohup ~/bin/jobrun
<label> probe -- sh -c "~/bin/gate 16G bash <script> ..."' `); the scripts taskset to 6 CPUs. Scripts in
keke:~/work/GATE-XTASK-TESTS-PATH/ (measure.sh, try.sh, try-warm.sh, t12b.sh = self-test + cargo cache test).

## Before (shift 1; keke:~/logs/gxtp-before2.log, LDCONFIG-QUIET replay @87b02b5ea, 6 CPUs)
gate cold 2016.6 s; gate warm 767.8 / 766.3 s; "xtask tests that run no products" 704.8 / 703.7 s (build 0.1 s: all
run); unit tests alone 534.3 s wall; build-unit-after-touch 126.1 s; build-xtask-bin-after-touch 98.1 s;
s12 network_headers_pass_header_check alone 375 s; s19 diagnostic_attributes / nonnull_columns 189 / 166 s.

## After: RUNNING at shift end: job keke `gate-xtask-tests-path-after` (measure.sh on
keke:/mnt/nvme/claude/GATE-XTASK-TESTS-PATH/replay-after = replay-before + unit_cache.py/header_check.py/s12.rs of
48cd8e6ea). Read `grep MEASURE ~/logs/gate-xtask-tests-path-after.log` and the step line
`grep "xtask tests that run no products" ~/logs/gate-xtask-tests-path-after.log`. gate-warm (1st) includes the xtask
rebuild and a cold cache store; gate-warm2 is the steady state to report. Cold gate not re-run: the change does not
touch any compile input but one test fn (say so; build-unit-after-touch is the proxy measured in the same script).

## Trial numbers (shift 3, whole header_check.py, 6 CPUs, keke ~/logs/gate-xtask-tests-path-try4/try5.log)
uncached 356.8 s; cold store 432.7 s (miss overhead ~50 s); warm store 210.6 s (47,977 of 66,615 runs reused;
not cacheable: 7,733 nm, 4,446 gcc -c (form.py probe_one: -c -o then nm -S), 3,783 readelf, 1,432 -E (dup.py -E -dD),
1,211 clang). Output and --list identical in all runs. (try5 predates the walk fix below; it may be faster now.)

## Done in shift 3 (commit 48cd8e6ea + uncommitted at handover -> committed in the shift-end commit)
- argv fix confirmed; store keeps up to VARIANTS=4 results per key (by dep content; VERSION 2); stdin unit with no
  deps stored only when rc 0 (gcc writes no -MD list on a fatal error); per-tree walk lock + per-directory listing memo
  (young dir re-lists only itself): summed hit time 176 s -> 13 s on a small run; stats print seconds per category
  and the program name of "not a compiler".
- s12 test reworked: 3 header_check runs (uncached, cold, warm) with a shadowing <stdarg.h>, then
  `unit_cache.py --self-test` (direct gcc steps vs uncached; store merged+reopened after each step). Test 149 s -> 44 s;
  self-test 0.67 s, green on keke (cargo test green at 48cd8e6ea; the reopen/fatal steps after it: self-test green,
  cargo test not yet re-run).
- Plants file rewritten: handoff/GATE-XTASK-TESTS-PATH-plants.txt (10 plants, every literal matches once).
- clippy clean at the earlier head (rerun in precheck).

## Next steps
1. Wait for `gate-xtask-tests-path-after`; table before/after (gate warm2, the xtask step, run-unit, per-test top).
2. Write records/decisions/D-X/D-X.192.toml (format: D-X.188.toml; story/date fields): content-keyed result cache
   for header_check.py's gcc/g++ -fsyntax-only runs; key; validity (-MD deps content); refusals; 4 variants; store
   target/header-check-cache; off with NIJI_HEADER_CHECK_CACHE=0 and under NIJI_TRAIN=1 (RULING NEEDED in hand-back:
   recommend keep off on the train, it runs every compiler); s19 attr_probe and form.py -c/nm not reached (objects);
   numbers. One line in header_check.py docstring pointing at unit_cache.py.
3. Commit (no WIP subject), sync, `cargo xtask precheck --jobs <labels> --head <sha>` on the role, then gate
   (`cargo xtask affected --run`), plants (`cargo xtask plants handoff/GATE-XTASK-TESTS-PATH-plants.txt --dir
   /dev/shm/claude/GATE-XTASK-TESTS-PATH/plants-1 --timeout 600`, plain jobrun, not gate), full tier once
   (`cargo xtask affected --tier full --run`, brief asks for it).
4. Report json, handback-check, hand-back. INFORMATIONAL: next levers = form.py -c/nm (object cache) and s19
   attr_probe (independent compiles could run in threads).
