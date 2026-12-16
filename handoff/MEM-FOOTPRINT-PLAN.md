# MEM-FOOTPRINT-PLAN handoff (planning; libniji#42)

Branch `task/mem-footprint-plan`, base origin/next 284aa4aa6. Deliverable: `docs/plans/MEM-FOOTPRINT.md` (no product
code). Probes and job scripts: `handoff/MEM-FOOTPRINT-PLAN/` (run on mei through `jobrun --script`; products from the
role's `cargo xtask so`; the THP emulation is a scratch copy built in RAM by `thpbuild.sh` with `thp_patch.py`, which
adds `MADV_HUGEPAGE` to the heap's `map`/`map_room`/`grow`, never committed).

## Decisions in force

* Coordinator ruling #13028 (accepted the premise challenge): the start 2 MiB is a THP policy problem. The growth comes
  from the large-block cache (D-3.13) plus what khugepaged refills. Rank by measured MiB against measured cost. The
  plan follows that, and adds K2 (exited threads' parked caches), which measured as large as K3.

## Findings (numbers in the plan)

* `sleep` start: 40 kB dirty in the 4.3 MiB first segment on a THP `madvise` host. With the heap THP-backed: 2056 kB
  (10 non-zero + 504 zero pages), the issue's exact figure.
* Burst/free-all: libniji keeps less than glibc (9.7 vs 47 MiB). Kept: khugepaged refill (+73 MiB idle in 90 s,
  THP-backed, 8 threads), parked caches after thread exit (26 MiB vs glibc 1.3), and the large keep (4 MiB and 32 MiB
  blocks kept 100%).
* Huge pages are worth −36% user cycles on a 512 MiB churn: no blanket NOHUGEPAGE beyond the first segment.
* Returning a hot 1 MiB block on every free costs 62x the cycles (glibc with its mmap threshold pinned): P3 needs bound
  plus aging.

## Open questions

* Owner rulings named in the plan: P3's process-wide bound (recommend `max(16 MiB, 4 MiB x live threads)` plus aging
  after 64 large-block operations); P4's density threshold (recommend 8 of 8 slabs owned, frontier >= 50%).
* Yohane: per-process `AnonHugePages` and the libniji process count on the desktop, to split the 461 MiB gap.
* A THP `always` lab host or VM would replace the emulation.

## Do not redo

The start attribution (§1), the glibc black-box rows (§2.2) and the cost rows (§2.4) are in the job logs below.

## Exact next step

Cut P1 as a code story (heap area, after the parked HEAP-START-FOOTPRINT-2 or with it parked for good): `Pages::no_huge`
plus a call on the first reservation and on `grow`, the VmFlags `nh` test, ratchet rows R1/R2. Then P2, P3, P4.

## Jobs (mei)

mem-footprint-plan-so (products), -start, -burst, -thpbuild (scratch THP build), -thp, -gui, -owners, -cost.
