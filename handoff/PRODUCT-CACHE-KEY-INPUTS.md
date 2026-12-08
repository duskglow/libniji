# PRODUCT-CACHE-KEY-INPUTS handoff (shift 3)

Branch task/product-cache-key-inputs; role shiki:~/w/sh2; scratch ~/w/.scratch/PRODUCT-CACHE-KEY-INPUTS/ (on the
role host: ~/work/product-cache-key-inputs/). Decision record D-X.191 (narrows D-X.181's tree part).

## Done
- Shift 1: premise confirmed; gate question answered from logs (CI gate runs NIJI_TRAIN=1: cache off; ci-instr misses
  set and trace every train; posts #7 claim, #8 finding; flag #9180). strict strace cannot trace a traced-layout build
  (gdb's inferior); unprivileged fanotify watcher tools/so_reads.py instead.
- Shift 2: key list from a full fast and release build's reads (1579 tree files each, 0 unknown, 0 overflow);
  partial_write::source_digest follows in_key; unit tests; plants file handoff/PRODUCT-CACHE-KEY-INPUTS-plants.txt.
- Shift 3: proof2 failed (a docs-only change missed after a strict build). Cause, found by diffing key texts (new:
  each key's text is left in target/so-cache/{set,trace}.key): layout_verdict::host_inputs hashes every NIJI_*
  variable, so NIJI_SO_READS reached the key through the version lines. Fix: so_cache::key_env_names, used by
  Ctx::of_process (via of_names) and env_lines; unit test the_strict_read_switch_is_in_no_part_of_the_host_key
  (real host_inputs). Unit tests 16 + 8 and clippy green (unit5). proof3 (shiki) ok:
  fast so/total 255.7 s (NIJI_SO_CACHE=0) -> docs-only 2.4 s, test-only 2.4 s (hits);
  release 247.5 s -> docs-only 5.3 s, test-only 4.6 s (hits). proof3 ran under load (load avg ~11); on a quiet host
  (proof2/diag1) an uncached fast build is 203.3 s and a watched miss 207.8-209.2 s (+2-3 %), strict 219.7 s.
- Decisions in force: strict is opt-in (fanotify sees every process; a concurrent reader of the tree would fail a
  correct build; non-strict only loses the store). The trace key keeps D-X.181's rule (key minus crates/**/*.rs).

## Next
1. Plants (plants-1, 10 plants) and the gate on the final head; precheck --jobs --head; report json; handback-check.
2. Hand-back RULING NEEDED: stale-product risk (bounded per entry by the watcher); the CI gate gains only if the cache
   is used under NIJI_TRAIN (flag #9180).
