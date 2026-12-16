# TRUST-UIDMAP-REFUSAL-ONCE handoff

Branch `task/trust-uidmap-refusal-once`, stacked on `task/trust-overflowuid-lazy` (not landed yet; synced with
`--base origin/task/trust-overflowuid-lazy`). Head: see the report json.

## What changed
- `crates/core/src/time.rs`: `OverflowUid`'s per-image word has a third flag, `UID_MAP_REFUSED`. `unmapped_owner_in`
  sets it when the open of `/proc/self/uid_map` fails with EACCES or EPERM. Once it is set, later queries return
  `None` without opening anything (the same answer the refused query gave: not admitted on that ground, no report).
  ENOENT and every other open error, and successful reads, still happen per query (a process may enter another
  user namespace).
- Review note 2: the `unmapped_owner` comment now says the owner clause asks after root (and, outside a secure
  process, the real user) were refused, and that the loader clause asks for any non-root loader owner, which may be
  the real user. The code is unchanged there. For a loader owner that is not the overflow ID, the query only reads the
  cached overflow ID and returns `None` before uid_map is touched. For a loader the namespace shows as owned by the
  overflow ID (e.g. root's ld.so under `unshare -r`), a refused or failed read also gives `None`. `loader_owner_of`
  reads that as "mapped" and so takes the overflow ID as the loader's owner. The loader-owner clause is not gated on
  secure, so a secure process then admits overflow-owned files on that ground, where a successful read showing the
  ID unmapped would not. This predates this story, and the refusal memory does not change it. It is open; see the
  CR-TRUST-UIDMAP-REFUSAL-ONCE-R1 review.
- D-X.1007 records the refusal memory and lists the two new tests.

## Decisions in force
- Only EACCES/EPERM are kept, and only for the open (read errors after a successful open are not kept). This
  follows the brief.
- The flag shares the existing per-image word instead of adding a new primitive. Review note 3 asks for a shared
  once-cell for a third /proc *value*; this is one more bit about the same clause, not a third value. A first
  `get` racing in another thread can store over the flag, which costs at most one more refused open.

## Tests and plants
- `crates/core/tests/overflow_uid.rs`: `refused_uid_map_is_opened_once` counts opens with `Faulty`. It checks that
  the first overflow-owned query makes one refused uid_map open, that two more queries open nothing, and that the
  verdict is Ignored(Owner). `absent_uid_map_is_tried_per_query` is the ENOENT control: two opens. Neither needs a
  user namespace.
- Plant `uidmap-refusal-forgotten` (handoff/TRUST-UIDMAP-REFUSAL-ONCE-plants.txt).

## Open questions
- The loader-owner clause under a refused or failed /proc read (What changed, review note 2). `unmapped_owner`'s
  `None` means both "mapped" and "could not tell". For a loader owned by the overflow ID, that admits the overflow ID
  in a secure process. Pre-existing; a trust-boundary choice for the coordinator (CR-TRUST-UIDMAP-REFUSAL-ONCE-R1).
- Whether Firefox's content-process broker refuses uid_map is still unprobed (review note 1). This change
  bounds the cost either way.

## Next step
If the gate and plants are green, land after TRUST-OVERFLOWUID-LAZY.

## Jobs (keke:~/w/n1)
Final head: trust-uidmap-refusal-once-gate-4 (gate 20G, direct tier) and trust-uidmap-refusal-once-plants-3;
same code green as gate-3 (rc 0) and plants-2 (1/1 CAUGHT). Superseded: -gate (16G cap SIGTERM, no failure), -gate-2 (static: release-note front matter),
-plants (earlier sync).
