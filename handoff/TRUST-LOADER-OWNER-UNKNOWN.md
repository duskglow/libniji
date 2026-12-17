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

## Exact next step
Find what SIGTERMs the gate after niji-locale (jobs.tsv, ~/bin/gate, the next target, which is probably the niji-products build). Then run the remaining targets: `cargo xtask affected --run --only <target names from --list>` in pieces under `~/bin/gate 16G`, or run the whole gate again if the cause was transient. Then `ops handback-check TRUST-LOADER-OWNER-UNKNOWN --head <sha> --jobs "<labels>"` and hand back. No code change is expected.
