# PRODUCT-CACHE-KEY-INPUTS handoff (shift 1 -> 2)

Branch task/product-cache-key-inputs; role shiki:~/w/sh2; scratch /home/claude/w/.scratch/PRODUCT-CACHE-KEY-INPUTS/
(on the role host: ~/work/product-cache-key-inputs/). Head: the WIP commit that carries this note (NOT compiled yet).

## Done (shift 1)
- Premise confirmed (so_cache.rs: set_key = whole tree, trace_key = tree minus crates/**/*.rs).
- Step 1 (gate) answered from logs: the CI gate exports NIJI_TRAIN=1 -> `so: product cache off` (mei
  ci-gate-c356487b9-1796329517.affected.log: so/total 210.1 s, libc-archive 148.8 s); ci-instr (keke
  ci-instr-{c356487b9,c17149fb3,9ee980d0d}) misses set AND trace every train. Posted #8 finding, #7 claim; flag #9180
  (info: CI gate gain needs the cache used under NIJI_TRAIN = RULING NEEDED; not changed here).
- BUILD-TAG-NARROW (#9) will not move tag_covers/product_crates; it links the tag at link time (fine for us).
- strace -f CANNOT trace a traced-layout build: gdb's inferior cannot PTRACE_TRACEME under strace (measure1 failed in
  the trace step). Chosen instead: unprivileged fanotify (works on shiki and keke, kernel 6.8; 532 tree dirs; no ptrace,
  sees every process incl. gdb). Watcher = tools/so_reads.py (new, written, ran OK in measure2).
- Design (implemented, uncompiled): key = files `in_key` (so_cache.rs: KEY_FILES, KEY_DIRS, every crates/*/Cargo.toml,
  so::tag_covers = the build tag's list, now pub(crate) with product_crates). On a set miss (Use mode) so.rs calls
  so_cache::watch_reads(root); set store and trace store are guarded by so_cache::reads_in_key(root, what): stores only
  if every tree file opened so far is in the key (NOT_INPUTS = .synced allowed); else prints `not stored: ...`;
  NIJI_SO_READS=strict makes it an error (for the proof job and the plant). Per-entry proof: no stale entry can be
  stored even if the list drifts; a noise read costs only a store.

## Measured
- measure1 (fast, NIJI_SO_CACHE=0, warm cargo): so/total 242.6 s untraced.
- measure2 (fanotify watcher, fast): so/total 277.2 s (vs 242.6: overhead or noise; re-measure in one job before
  claiming), 1579 distinct tree files opened, 0 unknown, 0 overflow. Release part was still running at handoff
  (label product-cache-key-inputs-measure2; reads in ~/work/product-cache-key-inputs/reads2-release.txt).
- Opened besides the expected (cargo inputs, libc-include/, tools/hottext/, scripts/niji-cc, spec/abi (11),
  spec/cldr (4), spec/encoding (45), spec/locale-probe (4), spec/unicode (5), .cargo/config.toml, rust-toolchain.toml,
  manifests): ALL of crates/*/tests (core 296, boundary 96, ld 35, math 41...), crates/*/examples, crates/mathtools/src,
  crates/native, layout/contracts.tsv, tools/deb (1), xtask/Cargo.toml. Content opens, not stats. Unattributed
  (unprivileged fanotify gives no pid): FIRST find which step reads every crates/**/tests file (grep xtask so's
  steps for a walk of crates/ that reads files: a lint? labnames? startup-state?). If it is a pass/fail check that does
  not change products, decide (and record) whether it may be skipped on a hit, as D-X.181 already does for the layout
  checks; otherwise those files are inputs and the key must take them (and the gain shrinks).

## Next steps (exact)
1. Read the release reads: `ssh shiki 'grep "^read " ~/work/product-cache-key-inputs/reads2-release.txt | cut -c6- | ...'`
   (summarise by dir; never cat). Attribute the crates/**/tests reads (above).
2. Fill KEY_FILES/KEY_DIRS (spec/abi files or dir, spec/cldr, spec/encoding, spec/locale-probe, spec/unicode,
   layout/contracts.tsv, tools/deb/<file>, ...) from the reads; keep NOT_INPUTS minimal with a reason each.
3. Compile on shiki (sync first; no local cargo): cargo xtask clippy; fix. Unit tests in so_cache.rs tests: the
   fixture's spec/abi/versions.tsv and spec/tools/probe.py must be in-key paths or the tests change (a_modification_
   time_alone_keeps_the_key asserts spec/tools/probe.py is a key input: now NOT, rewrite: a docs file keeps the key,
   a key file changes it); add tests for in_key/outside_key/parse_reads (and a docs-only change keeps the set key).
4. Proof job: on shiki, a docs-only change -> `cargo xtask so` hit, so/total before (~261 s) / after (<10 s);
   NIJI_SO_READS=strict full build passes (no outside reads), release and fast.
5. Plant (docs/plants.md format, via cargo xtask plants): drop a KEY_DIRS entry (e.g. "tools/hottext") with cmd
   `NIJI_SO_READS=strict NIJI_SO_CACHE= cargo xtask so` msg:`outside the product cache key`; plus unit-test plants.
6. Record: records/decisions/D-X/ (ops reserve --story PRODUCT-CACHE-KEY-INPUTS D-X) extending D-X.181; release note
   not needed (tooling) unless users notice. Update module doc (so_cache.rs lines 1-25) for the new key.
7. Gate (affected --run), plants, handback-check. RULING NEEDED: stale-product risk (bounded per entry by the watcher);
   CI gate: use the cache under NIJI_TRAIN (gate saves ~200 s per product build on non-product trains).
