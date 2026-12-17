# TRUST-UIDMAP-FALLBACK handoff

Branch `task/trust-uidmap-fallback`, code at 32f5e8498 (D-X.1010, the issued id; D-X.1009 was never issued). Jobs on the tip (only this
report on top): `trust-uidmap-fallback-gate-2`, `trust-uidmap-fallback-plants-2` on shiki (role sh3). Superseded: `-gate` and `-plants` (green on the D-X.1009 tree).

## What changed
- `crates/core/src/time.rs`: `unmapped_owner[_in]` renamed `owner_map[_in]` (owe #825). When overflowuid cannot be
  read, `uid_map` is scanned for the owner itself: uncovered -> `Unmapped`, covered -> `Mapped`; a refused, failed or
  unparseable `uid_map` stays `Unknown` (D-X.1008). The read-loop comment now says a malformed or too-long line (or too
  many lines) also ends the scan. `UID_MAP_REFUSED` may now be set after a *failed* overflowuid read too.
- `crates/trust/src/trust.rs`: `Who::unmapped_owner` renamed `Who::owner_map`; `loader_owner_of`'s parameter is
  renamed to match. The `OwnerMap`, `Unmapped` and `UidMapScan` docs now describe "an owner ID no range covers".
  Callers renamed: `core/src/trust_report.rs`, `boundary/src/ld/trusted.rs`, tests.
- Tests (`crates/core/tests/overflow_uid.rs`): `refused_overflow_read_falls_back_to_uid_map` (under `unshare -r`,
  overflowuid refused (`Faulty`), uid_map read: the overflow-owned `Asia/Tokyo` gives +9 h when not secure and UTC when
  secure; a covered owner is Mapped, root's is Unmapped). `refused_overflow_and_uid_map_trust_no_zone_file` (both
  refused: UTC). `loader`: overflowuid refused alone gives the successful read's verdict. Open counts in `owners` and
  `refused` are now 2 (overflowuid, then uid_map). Both new cases skip visibly without a user namespace or without a
  host-owned 0644 `Asia/Tokyo`.
- D-X.1010 (records/decisions/D-X/), release-note fragment, and the differences fragment (zone row: when the map is
  read). The generated views (`plan/07-decisions`, `docs/differences-from-glibc.md`) are train-owned, so not regenerated here.

## Probe (step 1, stop line not hit)
A C probe in scratch (not committed). It refuses overflowuid with Landlock (EACCES) and stats a user-owned file plus
root-owned `/etc/localtime`, `Asia/Tokyo` and `/usr/bin/env`. Layouts: the initial namespace, `unshare -r`,
`--map-user=<own uid>` (the Firefox layout), `--map-auto` (a subordinate-ID map that covers 65534), nested, and
`unshare -U` (empty map). On shiki (6.8) all six ran with Landlock; locally (7.0, which has no Landlock) five ran
(no newuidmap there), with no refusal. Every uncovered owner was the overflow ID, and the uid_map-only answer equalled
the successful-read answer in all 11 runs. Under `--map-auto`, root's file shows the *covered* overflow ID, so both
answers say Mapped (D-X.281's overlap case). It is not a counter-example.

## Decisions in force / open
- The fallback also applies to the loader-owner clause, which secure processes use too. A loader owned by a mapped
  non-root user is that owner again when overflowuid is refused, which is what a successful read gives. D-X.1008 had
  given no owner in that case. The secure-mode owner clause still takes no unmapped owner. Ruling requested: keep this
  uniform (my recommendation) or keep D-X.1008's "no loader owner" in secure processes.
- Cost: one uid_map read per query on the failed-overflowuid path only. No counts were taken: the path is reached only
  in such sandboxes, and the readable path is unchanged.

## Next step
If a named job is red, read `~/logs/<label>.log` on shiki and fix. Otherwise review, then land.
