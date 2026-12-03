# RELEASE-SNAPSHOT-1202B-CDIFF: the NEW cdiff row of published snapshot 2026-12-02.2

Branch `task/release-snapshot-1202b-cdiff`. The change is commit 87f2eeb2b (tools/snapshot/allowed.toml A-33, A-34);
this note and the report sit on top of it.

## Result

The row (`diffutils ac:.:am_cv_filesystem_timestamp_resolution` niji 0.1, stockA/stockB/s239 0.2, libniji-vs-both)
is timing spread of automake's file-system timestamp-resolution check. The libc is not the cause. Verdict on a copy of
`RELEASE-SNAPSHOT-1202B/st022`, made in this story's scratch so the 1202B run's files are untouched:

    SNAPSHOT-READY 12bd93dcea43ab2034ff3d0ab5fc464108691a91
    steps: 114 pass, 0 fail, 0 not run; differences: 0 new, 9 recorded

Before the change (the coordinator's run at 01:35Z): `NOT-READY: cdiff`, 1 new, 8 recorded.

## Evidence

1. Snapshot run's config.logs: **gone**. The snapshot's RAM dir on mei (`/mnt/zram/claude/snap-20261202.2-role`)
   had been swept before this story started. Only the fetched `evidence/cdiff/diff.tsv` and log survive. diffutils'
   config.log records nothing for this check but `result: 0.1|0.2`: the conftest output is not logged.
2. Per-package counts: in the second cdiff run on 2026-12-02.2 debs (mei `/mnt/zram/claude/ydv-12022/cdiff-1`,
   Yohane's sbuild debs, libc6 sha256 f867837c…, against the snapshot's 4a91889c…; read only, not touched), 375 of
   438 packages had configured when I counted. diffutils was the only one that runs the check, and it answered 0.2
   on all four sides. No other kept cdiff diff.tsv (13 earlier runs in ~/w/.scratch) has the row.
3. mei job `rs1202b-cdiff-rep1` (rc 0, script `~/work/RELEASE-SNAPSHOT-1202B-CDIFF/tsrep.sh`) ran with the snapshot's
   cdiff tool unchanged. It used diffutils alone, `-j 1`, all four sides, and 6 runs one after another, with the
   staged 2026-12-02.2 system debs (sha256-checked against debs.sha) and stock239 (SHA256SUMS checked). mei is the
   only Skylake-SP host. Its load average was 25 to 29 on 48 CPUs from the ydv run, so the runs were not fully
   unloaded:

       r1 niji=0.1 stockA=0.1 stockB=0.1 s239=0.2
       r2 niji=0.1 stockA=0.1 stockB=0.1 s239=0.1
       r3 niji=0.2 stockA=0.2 stockB=0.2 s239=0.2
       r4 niji=0.2 stockA=0.2 stockB=0.1 s239=0.2
       r5 niji=0.2 stockA=0.1 stockB=0.2 s239=0.2
       r6 niji=0.2 stockA=0.1 stockB=0.1 s239=0.2

   stockA and stockB use the same libc, yet they differ in r4 and r5, so libc is not what decides the value. Because
   libniji did not differ consistently, no direct stat/utimensat/clock probe was needed (brief step 1's condition).

## Decisions in force

- The brief said "as A-31", but A-31 and A-32 were already taken (1202A-CDIFF), and `ops reserve` has no A series.
  I used the next free ids, A-33 (row-added, serial `^2026-12-02\.2$`) and A-34 (row-removed, no serial, as
  A-29/A-32), and flagged it as #9127.

## Open

- RULING (recommendation): this check is noisy on every side (4 of 6 reruns had a disagreeing side), so the row can
  reappear at any snapshot. A standing entry like A-2 (rwlock wait-queue probe), with no serial, would stop it costing
  a CDIFF story each time. Alternatively, cdiff could treat the probe as noisy. Not done here, because the brief
  asked for a serial-scoped entry.

## Not to redo

- Do not rerun the repeats. The next step is the coordinator's: record 2026-12-02.2 as READY with the verdict above.
  Nothing was restaged, and the published debs were not touched.
- Scratch: `~/w/.scratch/RELEASE-SNAPSHOT-1202B-CDIFF/` (state copy st022, verdict-after.txt), mei
  `/mnt/zram/claude/RELEASE-SNAPSHOT-1202B-CDIFF/rep-1`.
