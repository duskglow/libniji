# CI-INSTR-CACHE-STORE: why CI-INSTR's product builds stored nothing, and the guard

Branch `task/ci-instr-cache-store` (stacks on `task/product-cache-attribution-4`, not landed: sync with
`--base origin/task/product-cache-attribution-4`). Role shiki:~/w/sh3. Code head `3ccfcb1fb` (leg 2: env-name fix in `key_change`, D-X.191 record sentence, long lines wrapped).

## Findings (challenge #12111, accepted by the coordinator)

* The opener of the 346-351 `crates/*/tests/**/*.rs` files: `safe_statics::decls`, run by `cargo xtask so` after the
  trace store, added by SAFE-STATIC-CHECK-2 (train `949081c67`, 12-11 10:05) and already fixed by
  SO-CACHE-SAFE-STATICS (`19492bcf0`, merged `920dd704c` 12-11 23:50: the walk uses `in_key`). Evidence: the keke
  ci-instr logs (70 newest): all 22 "not stored: the build read 346/350/351 tree file(s)" runs lie in 12-11
  10:22..23:36; since 12-12 00:00, 35 of 35 misses stored the set (2 hits, 0 product refusals). One trace refusal since:
  candidate `a38ad7742` (FAULT-COUNT-NOISE-3, red train 1294) adds `crates/core/tests/oracle/fault_count.h`, which the
  trace reads (outside `in_key`): that story must key it or move it before it lands (INFORMATIONAL for it).
* Wall (alert #4795, 11.8 -> 16.6 min): not the misses. ci-instr walls are bimodal: a full fat-LTO libc rebuild
  (so/total ~800 s: cargo-libc ~250 s, libc-archive ~390 s, libm ~200 s) gives 17-19 min; otherwise 4-9 min; a hit
  ~2 min. Per day (ops db, wall > 1 min): 12-10 40 runs, 16 long (mean 20.2 min), 14 hits-or-short <= 2.5 min;
  12-11 33 / 13 long (18.0); 12-12 28 / 18 long (17.5), 2 short. The long runs got shorter (21.7 min 12-08 -> 17.5);
  the median rose because more trains change the libc crate (a full LTO rebuild) and fewer runs hit (hits per day
  12-08 7, 12-09 9, 12-10 16, 12-12 2: hits come only from a rerun at the same tip or a tip outside the key).
  The 12-11 refusals cost little wall: a refused store only matters for a rerun at the same tip (3 reruns that day
  took 102-134 s instead of ~3 s).
* Same tip, two keys: `a9905c0ed` stored `ed627730` at 21:42 and missed with `553092dd` at 22:56 after candidate
  `a38ad7742` ran between. Coordinator's suspicion (the `checker` line = xtask binary bytes not reproducible across a
  rebuild) NOT confirmed: on shiki, xtask built, rebuilt through the candidate's own xtask diff (bins.rs,
  affected/tests.rs) and back gives the same sha256 (d65b30967e2a1ed3 all three; the diff does not change the binary);
  through a string-literal change (binary f978e7bd...) and back: the same bytes again. So the 22:56 key differed in
  another class (unknown: keke keeps only the last key text). Not changed: no evidence for keying xtask on sources.

## The change (`0c5b944af`)

* `NIJI_SO_READS=key` (`so_cache::READS_KEY`, `refusal_fails`): set by the agent gate's products step when it runs
  beside other steps (in its own view). A read outside the key there fails the build, naming the file and `in_key`; a
  missing watcher, a queue overflow or a read seen without the view only stores nothing (no flake from another process
  or the kernel queue). Both incidents above would have failed their own story gates.
* A stored set keeps its key text (`<entry>/key.txt`); a miss prints `; against the newest stored entry <key>: <class>
  N line(s) (stored <id>, now <id>)` per differing class (`key_change`). The next same-tip miss is explained from the
  log. Key and store rule unchanged (`set_key` is now test-only; `Sets::open` takes the text itself).
* Tests: `a_read_outside_the_key_fails_only_a_build_in_its_own_view_under_the_gate_switch`,
  `a_miss_names_the_key_lines_that_differ_from_the_newest_stored_entry` (new, so_cache), the products step's env in
  `a_step_that_reads_the_products_waits_for_every_step_that_writes_them` (extended), and `build_and_store` asserts the
  key text is kept. 3 passed on shiki before the gate. Plants: `handoff/CI-INSTR-CACHE-STORE-plants.txt` (5).

## Leg 2 (refresh 1)

* `9dc6cb85d`: a miss against the newest stored entry named an env line `env` (shiki printed `host 11 line(s)
  (stored env, now env)`); it now names the variable (`env LANG`; the value may hold spaces). Test extended, plant
  `cics-miss-env-name` added (6 plants). `e974a1ba2`: D-X.191 records the `key` mode and the kept key text.
* Leg 1's gate (`ci-instr-cache-store-gate`, rc 1, `deb_loader_prefix_built_loader_passes`: ld.so missing) and
  store-hit (`ci-instr-cache-store-storehit`: link of cbench_memref, libc.a missing; both stores refused with 12062
  tree files) ran at the same time in the same role: they share `target/niji`, and the gate read the tree beside the
  bench build. Not a defect of the change; never run two jobs in one role at once. Rerun alone: gate2 green on
  `e974a1ba2` (981 passed, 0 failed, 0 skipped).
* Store then hit, alone (`ci-instr-cache-store-storehit2`, CI-INSTR's bench command, on `e974a1ba2`): run 1 `product
  cache stored 440f7dde... (1693 products)` and trace stored, so/total 235.7 s; xtask rebuilt through another source
  state (e5369d02) and back (d0b37b83); run 2 `product cache hit 440f7dde...`, so/total 3.1 s.
* Seen in the key texts (RULING, not changed: the brief keeps the key): the gate's products build keys
  `host env NIJI_SO_VIEW=...` (from PRODUCT-CACHE-ATTRIBUTION-4's `so_view.py`), plus `LANG` and
  `CARGO_BUILD_JOBS` from the gate/jobrun environment, so a gate entry never serves a plain `cargo xtask so` or bench
  at the same tree. Recommendation: leave `NIJI_SO_VIEW` out of the key like `NIJI_SO_READS` (`key_env_names`);
  the view shows the same tree at the same path, so the products are the same.

## Jobs (shiki)

gate2 (green, e974a1ba2), plants-1 (5/5 caught, 0c5b944af), storehit2 (store then hit); on `9dc6cb85d`: gate3,
plants2 (6/6 caught), gate3 (green: 981 passed). On `3ccfcb1fb` (the final code head: the D-X.191 sentence moved from the generated view to `records/decisions/D-X/D-X.191.toml`, lines wrapped at 120): gate4 (green: 981 passed, 0 failed, 0 skipped), plants3 (6/6 caught).

## Next step

None for this story once gate3 and plants2 are green. Owed after landing: CI-INSTR's hit rate over the runs after it
(no change is expected: its misses are new keys per tip).
