# WL-KITS-ONE-INPUT handoff

Branch `task/wl-kits-one-input`; story WL-KITS-ONE-INPUT (WL-KITS-RED-CAUSES proposal 6, cause G3). Decision
D-X.207 (amends D-X.141 (4)). Tooling only: no file under `crates/` or `csys/` changed.

## What was done

The nightly / release-candidate sweep `validation/wl_kits.sh` now **names its host and input** (the brief's
"or have the rule name the host" branch), instead of shipping one tree.tar:

- `wl_kits.sh` writes `host cpu MODEL` and `input tree.tar SHA256 CHECK ORDER` rows into raw.tsv.
- `wl_kits.py` pins RELEASE_CPU (AMD EPYC 7551, keke), TREE_TAR_SHA256 (keke's tree.tar, 80f81c96...) and
  TREE_ORDER (keke's extracted tree's scandir order, f310bff191f7bd31). All four agree -> `release scope ...:
  RELEASE VERDICT`; otherwise `ADVISORY (<reasons>)` and both INVIOLABLE lines end `[ADVISORY: not the release host
  or input]` (the nightly alert in liella-ops `tools/nightly_wl_kits.sh` quotes those lines, so no ops change needed).
- `wl_kits.py --tree-check TAR TREE`: content-digest comparison of tree vs tar (1.5 s on keke) + order fingerprint.
- sed-s's launch-context dependence: `ROW_NOTES`, printed under the sed-s row; comment beside its definition.
- `wl_workloads.sh` header corrected (it claimed every host sees the same bytes; tree.tar is per host).

## Why not one shipped tree.tar (evidence)

- tree.tar differs per host: keke 82964480 bytes sha256 80f81c96..., mei 46264320 bytes sha256 1729d481...
- The same tar extracted elsewhere is still another input: keke's tar on shiki lists in a different order
  (`ls -f tree/include`: keke `complex.h asm-generic unicode ...`, shiki `termios.h features-time64.h ...`).
  Order fingerprints: keke f310bff1..., shiki ext4 52b9edc9... (same for two separate extractions), shiki tmpfs
  fd388e0d..., mei (own tree) 58330a6e....
- Order moves counts: host `du -s tree` (glibc, setarch -R, 3 runs each, shiki): ext4 334 / 334 faults, tmpfs 308.
  WL-KITS-RED-CAUSES: du static 357 / 381 with keke's tar on mei vs 380 / 331 on keke.
- Instruction rows follow the CPU anyway (printf-loop dynamic 1.395 mei vs 1.837 keke).

## Proof

- Rule names its host: the new wl_kits.py on real tables (scratch, not committed): keke's 20ab6d4fb raw.tsv + keke's
  facts -> RELEASE VERDICT, static FAIL 4 rows, dynamic FAIL 24 rows; mei's 1a87f7fb5 raw.tsv + mei's facts ->
  same lines marked ADVISORY (host CPU, tree.tar sha256, order all named).
- Self-test `validation/wl_kits_test.sh` cases 6-8; plants `handoff/WL-KITS-ONE-INPUT.plants` (14).
- Not proved by a real sweep run: shiki has no ~/validation build trees, so wl_kits.sh cannot run on the role; its
  new lines (8) have no self-test (as before, affected.rs: "no self-test"). The first nightly after landing shows
  the `wl_kits: input ...` log line and the `release scope` line.

## Decisions in force / not changed

- No threshold, row rule, hold or per-gate count changed. `wl_count.sh` keeps each host's own tree (its base and head
  share it; mei's `wl_holds.tsv` levels were recorded on mei's tree). Moving mei to keke's tree would need mei's
  holds re-recorded: not done, not recommended without a reason.
- Re-pinning (keke's tree.tar rebuilt, or ~/wl moved to another file system) = edit the three constants in
  wl_kits.py with the reason; until then the nightly says ADVISORY, which is the intended signal.
- Start-up rows: not applicable (no product code; products byte-identical to the base).

## Open questions

- None blocking. If the owner wants the sweep host-independent instead, the cheapest route found: extract the pinned
  tar fresh into tmpfs for each sweep (tmpfs order is creation order, the same on the hosts' 6.8 kernels), and
  re-baseline the nightly; instruction rows would still follow the CPU, so the host stays named.

## Exact next step

Land. After the first nightly on the new next: check keke's table has `release scope ... RELEASE VERDICT`.
