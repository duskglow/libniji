# TRUST-OVERFLOW-OWNER-RANGE (threat-model review K1)

Branch: task/trust-overflow-owner-range. It is stacked on the EXECSTACK-AND-ZONE-REPORT commits (not yet on next).
Head: the commit that adds this note. Code commits: 83ed59110 (rule) and 61b7823f1 (the coordinator note
from tripwire review #12505: uid_map read only after the real-user verdict fails; plants on the secure TZDIR
branch), and a static fix (kpath! for the uid_map literal). Jobs on the final head: shiki trust-overflow-owner-range-gate-3
and -plants-3 (5/5 caught); gate-4 (PENDING). Superseded: gate-3 (red only on 2 niji-products corpus tests: products missing, probably because plants-3 ran at the same time on the role), gate-2 (red only on static measure-sites, now fixed), plants-2 (5/5 caught). The first
gate on 83ed59110 was stopped when it was superseded; the first plants run there caught 2 of 2.

## Decisions in force
- There is one overflow-uid rule, in niji-trust. `Who::unmapped_owner: Option<Unmapped>`. Only
  `UidMapScan::finish` makes an `Unmapped`, and only when no range of `/proc/self/uid_map` covers the
  overflow uid. The scan fails closed: a malformed line, a line over 48 bytes, or a failed read all count
  as mapped. `owner_ok` admits it only when the process is not secure. The type keeps any other way of
  admitting the overflow uid from compiling.
- `core::time::unmapped_owner` reads overflowuid and then the whole uid_map in 256-byte chunks, so a
  map of up to 340 lines is fully scanned. read_open runs three verdicts in turn: root only; then
  getuid (the real user); then, only when that fails too and the process is not secure, the /proc reads.
  A root-owned file takes the same code path as before, and the real user's file reads no /proc file
  (time_load checks this through Faulty). The tzset and start-up rows were not measured: their path
  has not changed.
- The threat model (M2, G1, X3, the summary and the TF-5 residuals) is updated. M2's loader owner is
  None when it equals the overflow uid, and a static program has no loader owner. G1's own-file-owner
  rule is replaced by the one overflow rule. D-X.281 and the zone differences fragment are updated.
- M2 (`Who::for_process`) is not built in code yet, so its part of this change is the doc only. Whoever
  builds M2 (TF-3/TF-5) must make loader_owner None when it equals overflowuid.

## Open questions
- None blocking. Side effect: a co-installed static program no longer trusts the owner of its own file
  (G1 recommended that only for the namespace case, which the overflow rule now covers).

## Not to redo
- The unit tests in niji-trust (`unmapped_owner_clause`, `uid_map_scan`) and the time_load
  integration test pass locally on the role and under `unshare -r -m`. Clippy is clean.

## Next step
- If the gate or plants are red, fix them. Otherwise nothing is left.
