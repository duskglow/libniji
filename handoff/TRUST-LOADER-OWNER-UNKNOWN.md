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
