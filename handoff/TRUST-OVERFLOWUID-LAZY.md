# TRUST-OVERFLOWUID-LAZY (libniji#44 item 4)

Branch `task/trust-overflowuid-lazy`, on origin/next 9bb29eb6f. Decision D-X.1007 (reserved with `ops reserve`).

## What changed
- `crates/core/src/time.rs`: `OverflowUid`, a per-image word that holds the overflow ID as read once, a failed
  read included (0 unread, KNOWN|id, FAILED). `unmapped_owner(sys, uid)` uses the image's static;
  `unmapped_owner_in(cache, sys, uid)` takes a cache of the caller's (tests). A failed read is silent, not
  retried, and gives `None` (not trusted on that ground). `uid_map` is still read per query, only when the owner
  is the overflow ID (a process may enter another user namespace, so it is not kept).
- `crates/trust/src/trust.rs`: `loader_owner_of(uid, unmapped)`: root's loader asks nothing (the loader owner
  clause is reached only for a file root does not own, so the answer cannot change a verdict). Before, a secure
  process judging a file of its real user read overflowuid for the root-owned loader.
- `crates/boundary/src/ld/trusted.rs`: the loader's `loader_owner` uses it; its `unmapped_owner` gets the cache
  through `niji::time::unmapped_owner` (the loader's own image copy).
- The trust rule (D-X.281, D-X.284 probe order) is unchanged.

## Tests and plants
- `crates/core/tests/overflow_uid.rs` (new file: each case needs a process whose cache no other test touched; it
  re-runs itself as a child, `once` and `refused` under `unshare -r`): root/real-user files open nothing (and a
  control third owner does); an overflow-owned file passes non-secure with one read; a refused read is silent,
  not retried, and the file is not trusted even where a real read would admit it.
- `trust::tests::loader_owner_of_root_reads_nothing`.
- Plants: handoff/TRUST-OVERFLOWUID-LAZY-plants.txt, 4/4 CAUGHT.

## Open / not done
- libc and ld.so are separate images: each reads at most once (at most two per process; the loader's read is
  normally before a sandbox starts). One read per process would need a loader-to-libc hand-over (a new
  interface); not done.
- Not probed: in a sandbox whose user namespace leaves root unmapped and whose broker refuses overflowuid, host
  root's files (e.g. /etc/localtime) show as the overflow ID and are still not trusted (D-X.281 unchanged), so
  such a process may get UTC. Worth a probe in Firefox's content process.

## Jobs
Final head: this commit; gate-7 (`gate 20G`) and plants-4 on it. gate-6 and plants-3 (green, 4/4) ran on the
same code before the report commit.
Superseded: gate (static: trace tag), gate-2/3/4 (SIGTERM at the 16G cap), gate-5 (static: harness-contain),
plants, plants-2 (older heads).

## Next step
None if the gate is green: land.
