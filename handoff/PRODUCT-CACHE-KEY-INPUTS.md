# PRODUCT-CACHE-KEY-INPUTS handoff (shift 2)

Branch task/product-cache-key-inputs; role shiki:~/w/sh2; scratch /home/claude/w/.scratch/PRODUCT-CACHE-KEY-INPUTS/
(on the role host: ~/work/product-cache-key-inputs/). Decision record D-X.191 (narrows D-X.181's tree part).

## Done
- Shift 1: premise confirmed; gate question answered from logs (CI gate runs NIJI_TRAIN=1: cache off; ci-instr misses
  set and trace every train; posts #7 claim, #8 finding; flag #9180). strict strace cannot trace a traced-layout build
  (gdb's inferior); unprivileged fanotify watcher tools/so_reads.py instead.
- Shift 2: reads of a full fast and release build (measure2): 1579 tree files each, the same set, 0 unknown, 0
  overflow. Attribution: the crates/**/tests, examples, .fit, .md reads all came from partial_write::source_digest
  (libm stamp read by `cargo xtask static`); compat::defined_names reads every crates/**/*.rs outside tests/ (any
  crate) -> key input; spec/abi (11 tables), spec/cldr, spec/encoding, spec/locale-probe, spec/unicode,
  layout/contracts.tsv, tools/deb/manifest.tsv, xtask/Cargo.toml -> key. source_digest now filters by in_key (a hit
  restores the stamp, so it must follow the key). NIJI_SO_READS left out of env_lines (else a strict build stores
  under a key no plain build looks up). Unit tests (so_cache + partial_write, 63 pass incl. a real-watcher test);
  clippy clean (unit2). Plants file handoff/PRODUCT-CACHE-KEY-INPUTS-plants.txt (9 plants, one end to end).
- Decisions in force: strict is opt-in (fanotify sees every process; a concurrent reader of the tree, e.g. a plants
  rsync, would fail a correct build; non-strict only loses the store). The trace key keeps D-X.181's rule (key minus
  crates/**/*.rs).

## Running / next
1. Proof job shiki product-cache-key-inputs-proof2 (script proof.sh in scratch): per profile fast/release:
   a) NIJI_SO_CACHE=0 full build (before), b) strict full build (must store), c) docs file added (must hit, so/total),
   d) test file added (must hit). proof1 was killed (NIJI_SO_READS was a key input: fixed in 5c4aaa75a).
2. After it: plants (`cargo xtask plants handoff/PRODUCT-CACHE-KEY-INPUTS-plants.txt --dir /dev/shm/claude/
   product-cache-key-inputs/plants-<n> --timeout 600`) and the gate (affected --run), NOT concurrently with a strict
   build in the same tree.
3. precheck, report json, handoff-check, hand-back. RULING NEEDED: stale-product risk (bounded per entry by the
   watcher); the CI gate gains only if the cache is used under NIJI_TRAIN (flag #9180).
