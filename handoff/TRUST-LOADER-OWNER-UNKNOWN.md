# TRUST-LOADER-OWNER-UNKNOWN

Branch `task/trust-loader-owner-unknown` (from origin/next 69722140d). Head: see the report json.

## What changed
- `trust::OwnerMap { Mapped, Unmapped(Unmapped), Unknown }` replaces `Option<Unmapped>` as the overflow-owner
  probe's answer (`niji::time::unmapped_owner[_in]`, `Who::unmapped_owner`, `loader_owner_of`).
- The probe gives `Unknown` when overflowuid can't be read, when uid_map is refused (including a remembered refusal),
  absent, fails to read or is cut short, and when the scan can't parse the map. A malformed map, a line that is too
  long or too many lines used to count as covering (Mapped). They are Unknown now.
- Each caller and what it does with each answer:
  - owner clause (`trust::owner_ok` via `Who::unmapped_owner`; used by `trust_report::judge_file` for zone/locale and
    by `ld::trusted::open_trusted`): only `Unmapped` with the same uid admits. Mapped and Unknown are not admitted,
    as before.
  - loader owner clause (`trust::loader_owner_of`, called from `ld::trusted::loader_owner`): `Mapped` gives
    Some(uid), as before. `Unmapped` gives None, as before. `Unknown` gives None (before: Some(uid)).
  - `RootOnly` and probe-free tests pass `Unknown`.
- Consequence: if overflowuid can't be read, no non-root loader owner is known (any uid might be the overflow ID).
  Root's loader asks nothing, so it is unaffected.
- Record: D-X.1008. The time.rs comment on `unmapped_owner` now says what a failed read means for each caller.

## Tests
- `overflow_uid.rs`: new `loader` case. It builds a secure verdict with an overflow-owned loader with overflowuid
  refused, then with uid_map refused (both must be Ignored(Owner)), and with a successful read (Use in the initial
  namespace, Ignored under `unshare -r`). It runs both outside and inside a user namespace. `uid_map_refused` also
  runs under `unshare -r` (review note 2). Every probe assert now checks the exact tri-state answer.
- `trust.rs` unit tests: scan answers, `loader_owner_of` with Unknown, `unknown_loader_mapping_admits_nothing`.
- Plant `loader-unknown-mapped` (maps Unknown to Some(uid) in `loader_owner_of`) must fail
  `overflow_loader_failed_read_admits_nothing`.

## Open / not to redo
- Option not taken (out of scope): when overflowuid can't be read, the probe could still say Mapped for a uid that
  some uid_map range covers. That would cost a uid_map read per non-root loader owner.
- Review note 3 (the second atomic load, D-X.1007's cost sentence) was not in the brief. It is not addressed.

## Next step
If any job is red, read its log on the role and fix it. Otherwise nothing is left.

## Gate status (this leg)
- keke role n2. Green on head b2b75964a: `trust-loader-owner-unknown-tlou-precheck4` (clippy + static) and `trust-loader-owner-unknown-tlou-plants4` (1/1 CAUGHT; baseline overflow_uid green).
- Direct gate NOT finished. gate4 failed in its native pass set-up: xtask was deleted while the plants job ran at the same time (a job collision). gate5 and gate6 (gate6 with CARGO_BUILD_JOBS=8) were each SIGTERMed (rc 143, around 14-15 min, peak 17.2G/16.3G against the 16G guard) right after `test -p niji-locale`. The wrapper printed no "gate: peak memory" line, so it was killed from outside; the cause was not found. Passed before the kill: niji, niji (products, native), niji-boundary (all four), niji-ld (two), niji-legacy, niji-locale. Not run: niji-products (18), niji-rt (primitives, unwind), xtask (23), test set niji-boundary+ld, conformance s23_timefmt/s23_tzfresh/s23_tz_secure/s23_zones.
- `--only` takes test target names (for example `primitives,unwind`), not crate names (gate7 rc 1 at once: "no test target niji-rt").

## Gate status (leg 2)
- Likely cause of the rc 143 kills (not confirmed: dmesg and the system journal can't be read without root): the gate
  scope reached its 16G MemoryMax. In gate4, gate5 and gate6, memory.peak was 17.19e9 B, which is the 16 GiB limit
  itself, and anon was sampled at up to 16.27e9 B with no swap. niji-locale took 318 s in gate6 against about 50 s
  before, which fits thrashing. A cgroup OOM kill makes systemd stop the whole scope (TERM), and that ends the
  wrapper before it prints its peak line. No CAPPED or PREEMPT line was in any log. kill-mine (cwd ~/w/n1) can't
  reach n2.
- I ran the targets left after niji-locale in two pieces on the same tree (code b2b75964a), each under `~/bin/gate 16G`:
  - `trust-loader-owner-unknown-tlou-gate8p`: the 18 niji-products targets. rc 0, 91 passed, 71 ignored, 1 SKIPPED
    line, peak 3.2G, oom_kill=0.
  - `trust-loader-owner-unknown-tlou-gate8r`: primitives and unwind, the 4 s23 conformance programs, and
    `cargo test -p niji-boundary --features ld --lib` (the test set, which `--only` can't name). rc 0, 19 + 4 + 38
    passed, peak 1.2G.
  - `trust-loader-owner-unknown-tlou-gate8t`: `cargo test -p niji-trust --lib` (the `lib: niji-trust` row; its crate
    comes after niji-locale, so gate6 never got to it). rc 0, 17 passed, `unknown_loader_mapping_admits_nothing`
    included.
- Between gate6 (up to niji-locale) and the two pieces, every target in `affected --list` is green. The xtask tests,
  fuzz-check and static ran green in gate6 and precheck4.

- handback-check on be27a9b01 is red: gate6 rc 143 counts. It must go on the SUPERSEDED: line, not in JOBS:, so the
  targets it reached need a green job of their own.
- `trust-loader-owner-unknown-tlou-gate8f` (~/work/TRUST-LOADER-OWNER-UNKNOWN/first.sh on keke: `--only` with the 103
  niji/niji-abi/niji-boundary/niji-ld/niji-legacy/niji-locale targets, then `cargo test --lib` for those crates):
  **rc 143 after 300 s, again right after `47.5s ok test -p niji-locale`**, peak at the 16 GiB limit, anon sampled
  at up to 16.45e9 B. No niji-products targets were selected. So the memory blow-up is in the step after
  niji-locale for these crates, not in niji-products. It reproduces on every run (4 of 4). A runaway allocation
  caused by this change (for example a retry or loop in a locale or loader path that now gets Unknown) is a REAL
  SUSPECT. Rule it out before calling it a pipeline issue.

## Exact next step (leg 3)
1. Find the step after `test -p niji-locale` in the gate for these crates (xtask/src/affected run order: a
   niji-locale native or products pass, or the `cargo test --lib` part). Run that step alone under `~/bin/gate 16G`
   and watch which process grows (ps rss inside the job, or the log).
2. If it is a test, run it on origin/next (69722140d, a baseline role) to see whether next blows up too. Blows up
   only on this branch: fix it in the code (overflow-owner Unknown path) and add a plant. Blows up on next too:
   INFORMATIONAL with the test name and numbers, and flag it with `ops flag`.
3. Then get one green job covering gate6's targets (or the whole `affected --run`), and put gate6 and gate8f on
   SUPERSEDED: with the reason. Then handback-check with JOBS gate8p, gate8r, gate8t, the new job, plants4,
   precheck4 (re-run precheck and plants if the code changes).

## Leg 3: the 16G kills are a next problem, not this change
- The step after `test -p niji-locale` is `test -p niji-locale (products targets)` (the `reference` binary). Run
  alone under `~/bin/gate 16G` (scratch script locref.sh; `--only reference`), it is TERMed (rc 143) within about 10 s
  of its tests starting:
  - `tlou-locref9` (this branch): anon 17.00e9 B at the kill.
  - `tlou-locref9b` (kind baseline, merge base 69722140d synced to n2): rc 143 too, anon 16.17e9 B.
  The growth is the 3 `collate_root::generated_root_collation_is_the_references_en_us_shard_*` tests. GATE-LONG-TESTS
  starts them first, so they always run together, each at 3 to 4.5 GB RSS and still growing when killed. There is
  no diff in crates/locale since the merge base, and earlier trust gates passed this step at "peak 16G/17G" (right at
  the limit). Flagged as #13314 (info).
- So this story's direct gate ran under `~/bin/gate 24G` (same command, larger guard):
  - `tlou-gate10`: rc 1. Peak 19G (this step needs more than 16G), oom_kill=0, niji-locale products targets ok
    (172 s). Its only failure was `catalogs_products::gencat::catalogs_from_both_gencats_are_interchangeable`:
    "NIJI_PRIVATE build tag differs" for `target/niji-test/libc-by-path.so`. That file was built at 01:47 by the
    baseline run on the same role, and gate10's `xtask so` step (2.6 s) did not replace it. This is stale products
    after a tree swap on the role, not this change.
  - `tlou-gate11`: the same command, after removing the role's target/niji and target/niji-test so the products
    are rebuilt from this branch. Its result is in the report json and the hand-back.
- Not to redo: the memory hunt (above). Don't sync a baseline into the role you gate on without a products rebuild.
  - gate11 result: rc 1, peak 17G under the 24G guard, niji-locale products targets ok (149 s). The same test
    failed, now with "the products are missing" (`target/niji-test/gencat` absent). Cause: `cargo xtask so` hit
    its product cache (`so: product cache hit <key>`, 4.5 s). The hit restores target/niji but neither builds nor
    refreshes target/niji-test (`xtask/src/so/utils.rs` GETENT_TEST/ICONV_TEST/LOCALE_TEST...). That is also why
    gate10 kept the baseline's niji-test. Tooling bug, INFORMATIONAL (not this story's to fix).
  - Every other target in gate10/gate11 is green on code b2b75964a (role head a45311698).

## Leg 4: direct gate green
- `NIJI_SO_CACHE=0` turns the product cache off (xtask/src/so_cache.rs `OFF_ENV`). With it the full build also
  rebuilds target/niji-test.
- `trust-loader-owner-unknown-tlou-gate12` on n2: `~/bin/gate 24G` with `NIJI_SO_CACHE=0 cargo xtask affected --run
  --base origin/next`. Code b2b75964a, role synced from 1a582d683. rc 0: 19 suites ok, 5583 passed, 0 failed,
  90 ignored, conformance 4/4, 3 SKIPPED lines, peak 18G, oom_kill=0. niji-locale products targets ok (184 s).
- Superseded: gate4 (job collision), gate5/gate6/gate8f (16G OOM, on next too, #13314), gate10 (stale niji-test
  after the baseline swap), gate11 (niji-test missing after the cache hit), locref9/locref9b (memory probes,
  rc 143 by design). gate8p/8r/8t are covered by gate12.

## Next step
None. gate12 (green), plants5 (1/1 CAUGHT) and precheck5 (GREEN) went stale only on `.issued` (this branch
is older than XTASK-ROLE-SKIP-ISSUED). They are rerun unchanged on the head that adds this line, as gate13, plants6
and precheck6. Their results are in the hand-back.
Superseded too: plants4 and precheck4 (they tested older role content).  
