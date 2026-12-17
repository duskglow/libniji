# TRUST-LOADER-OWNER-UNKNOWN

Branch `task/trust-loader-owner-unknown-2` (continues `task/trust-loader-owner-unknown`, from origin/next 69722140d).
Head and jobs: see `handoff/reports/TRUST-LOADER-OWNER-UNKNOWN-2.json`.

## Decisions in force
- D-X.1008: `trust::OwnerMap { Mapped, Unmapped(Unmapped), Unknown }` is the overflow-owner probe's answer
  (`niji::time::unmapped_owner[_in]`, `Who::unmapped_owner`, `loader_owner_of`). Unknown: overflowuid unreadable,
  uid_map refused (also a remembered refusal), absent, short or unparseable.
- Owner clause: only `Unmapped` with the same uid admits. Loader-owner clause: `Mapped` gives Some(uid); `Unmapped`
  and `Unknown` give None. So with overflowuid unreadable no non-root loader owner is known; root's loader asks nothing.

## Tests and plants
- `crates/core/tests/overflow_uid.rs` `loader` case (outside and under `unshare -r`): overflowuid refused and uid_map
  refused must give Ignored(Owner); a successful read gives Use where the overflow ID is mapped. Where it is unmapped
  (userns run, or a host already in such a namespace) the case cannot tell the answers apart and prints
  `ok:loader (skip: ...)`, which `expect` shows on stderr.
- Plant `loader-unknown-mapped` (Unknown mapped to Some(uid) in `loader_owner_of`) must fail
  `overflow_loader_failed_read_admits_nothing`.
- Release note: `docs/release-notes.d/TRUST-LOADER-OWNER-UNKNOWN.md`.

## Gate notes (what not to redo)
- On this branch the direct gate needs `~/bin/gate 24G` and `NIJI_SO_CACHE=0`. Before GATE-COLLATE-SHARD-MEMORY
  (now on next), the en_US collation shard tests go past 16G. A product-cache hit does not refresh
  target/niji-test (INFORMATIONAL, tooling).

## Open (not done here)
- Review note 1 (owed separately, with a probe): when overflowuid can't be read, fall back to the uid_map scan
  (a covered uid is Mapped, an uncovered one is Unmapped). That changes behaviour.
- Review note 3, not done because crates/core/src/time.rs is off limits for this leg (TIME-GATE-COARSE overlap):
  rename `unmapped_owner` to `owner_map` (time.rs and trust.rs), and the time.rs read-loop comment should say that a
  malformed or too-long line also ends the scan. Done: the `loader_owner` doc in boundary ld/trusted.rs and
  D-X.1007's cost sentence (a second atomic load on an overflow-owned query).

## Next step
If a job named in the report is red, read its log on the role and fix it. Otherwise review, then land.
