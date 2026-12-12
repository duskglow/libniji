# STATIC-DATA-BIN-ROOM-3: final leg of the fork::USED change (D-X.235)

**Branch** `task/static-data-bin-room-3` (continues `task/static-data-bin-room-2`; the parent story has not
landed, so the role is synced with `--base origin/next` and the gate covers the whole chain). Build role keke:~/w/n3.
Design and earlier numbers: handoff/STATIC-DATA-BIN-ROOM-2.md and handoff/STATIC-DATA-BIN-ROOM.md.

## Done

* The decision table is train-owned: the reverted D-X.235 row is now its record,
  `records/decisions/D-X/D-X.235.toml` (amends D-18.8; test `fork::tests::every_reset_is_gated`).
* The inherited head was red: gate5 (STATIC-DATA-BIN-ROOM-2, on e002402f8) and my first gate failed
  `init_startup_data_accesses_are_in_the_data1_cluster` (products and native): the localtime, mktime and
  localtime_mktime probes touch `process::ENV_LOCK` outside `.data1`. The fork tier's removal from the list took the
  lock with it, but `getenv_into` takes it for the first localtime_r's TZ read. It now sits in the first-call
  cluster beside setenv's table (1fdb46082), with a plant (`env-lock-first-call`).
* keke: clippy and `cargo xtask static` clean on the inherited head (3c88c37ff).
* Merged origin/next (coordinator, #10861; c01891ba9): next's getopt `so-only` entries (D-X.226) met this chain's
  reason column (D-X.231) in startup-state.list and coldbss.rs's parser. Both kept: the parser carries the so-only
  flag and still refuses a start-tier entry without a reason, so the getopt entries and next's so-only test
  fixtures name theirs; `locale::PERM_*` stay in the first-call tier.

## Jobs (keke)

* `static-data-bin-room-3-gate3`: `affected --run`, base origin/next.
* `static-data-bin-room-3-plants3`: handoff/STATIC-DATA-BIN-ROOM-3-plants.txt, 7 plants (the six fork::USED plants,
  plus the ENV_LOCK entry).
* `static-data-bin-room-3-counts3`: after gate3, `cargo xtask so` + `init_data_clusters_hold_at_every_text_phase`,
  fast then release; logs ~/work/STATIC-DATA-BIN-ROOM-3/{so,clusters}-{fast,release}.log.
* Superseded: `static-data-bin-room-3-gate` (3c88c37ff: the ENV_LOCK failure above; killed once found),
  `static-data-bin-room-3-plants` (3c88c37ff: 6 of 6 CAUGHT), `static-data-bin-room-3-counts` (killed with it); `static-data-bin-room-3-gate2`, `-plants2`, `-counts2`
  (2a95a5e5a, before the merge: killed when the branch had to take next).

## Numbers

Before (ddc39b6bb, STATIC-DATA-BIN-ROOM-2's run 1, not re-measured on current next): fast `.data1+.bss` bin 12,168 of
12,288 bytes (headroom 120), `.data1` 12,208 (headroom 80); FORK_BOUND 5.
After (`static-data-bin-room-2-counts3` on e002402f8, the pre-merge code but for the first-call
ENV_LOCK entry, which is in `.lbss` outside the bin): bin 11,728 (headroom 560), `.data1` 11,760 (headroom 528), in
both fast and release; the fork child 5 faults at every data phase in both profiles (at its ratchet).
`static-data-bin-room-3-counts3` re-measures them on the merged head (getopt's state is `so-only`: outside libc.a's bin).

## Open / not covered

* No behavioural test catches a missing mark for thread caches, stacks, mqueue, syslog or spawn locks (a lock held
  by another thread exactly at fork); the guard catches a removed setter, s18_fork_reset covers timer/aio/gai.
* FORK_BOUND is exact (`=5`): if the counts read lower, lower it in hot_text_bounds.tsv.

## Do not redo

Raising the bin's page count; declaring strcmp_rescans into `.data1`; the `.bss`-head placement (#10690, withdrawn);
editing plan/07-decisions/x-implementation-decisions.md (train-generated; records only).

## Exact next step

None in this story once gate3, plants3 and counts3 are green. If gate3 is red, read
~/logs/static-data-bin-room-3-gate3.log on keke (`grep -n FAIL`) and fix the named test; if counts3 differs from
the numbers above, record it here and in the report.
