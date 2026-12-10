# PLANTS-COPIES-WIDE: a third plants copy on large slots

Branch `task/plants-copies-wide` (base origin/next 611a2680a). Code commits 55f5d4539, cb94760fb, a766be6a5 (proved by plants-copies-wide-gate4 and -plants4, 7/7 CAUGHT): `auto_copies` gains a third copy;
decision D-X.215; docs/plants.md ("Copies"); plants file `handoff/PLANTS-COPIES-WIDE-plants.txt` (7 plants).

## Rule in force

`--copies auto` keeps the old one/two-copy rule. Where it gives two, it runs min(RAM / 14 GiB, CPUs / 4, plants / 3, 3)
copies when that is above two **and no plant reads the products** (the products check is asked only then).

## Measurement (shiki build slot, 12 CPUs, warm plant copies, head 611a2680a, jobs.tsv numbers)

State measured: PLANTS-PRODUCTS-ONCE in force (only a copy with a product-reading plant runs `cargo xtask so`; the
others run only their commands' baselines); PLANTS-ONE-BASELINE not landed. Copies 3 and 4 were first made warm by the
run `c4warm` (not counted). Slots on this host overlap: every 12-CPU job is pinned to cpus 0-11, so neighbours add
noise; load average is given per round.

ICONV-ISO2022JP-UTF7-plants.txt (18 plants, one reads the products):

| label | copies | wall s | CPU s | mem_peak GB | anon peak GB | `so` s (copy 1) | load |
|---|---|---|---|---|---|---|---|
| c4warm (copies 3, 4 cold) | 4 | 752.2 | 3238 | 7.73 | 3.61 | 228 | ~40 |
| c2 | 2 | 855.6 | 2484 | 4.09 | 2.45 | 474 | ~38 |
| c3 | 3 | 1280.5 | 2101 | 5.13 | 2.98 | 736 | ~38 |
| c4 | 4 | 800.2 | 2593 | 6.11 | 3.35 | 355 | ~40 |
| c3r2 | 3 | 541.5 | 1925 | 5.24 | 2.91 | 276 | 3-18 |
| c2r2 | 2 | 509.2 | 1826 | 3.78 | 2.41 | 241 | 2-12 |

The copy that builds the products (so + baseline + its one plant's product rebuild, 247-513 s) is the critical path at
every count; the 17 lib-test plants took 246-567 s in one copy at two copies and 133-505 s per copy at three.

STRTOD-PARSE-CORE-plants.txt (13 plants, none reads the products, dealt evenly; no `so` in any copy):

| label | copies | wall s | CPU s | mem_peak GB | anon peak GB | load |
|---|---|---|---|---|---|---|
| s2 | 2 | 222.8 | 715 | 3.29 | 1.72 | ~38 |
| s3 | 3 | 127.6 | 544 | 4.82 | 2.08 | ~34 |
| s4 | 4 | 159.7 | 503 | 6.07 | 2.47 | ~37 |
| s4r2 | 4 | 115.6 | 476 | 6.27 | 2.49 | ~26 |
| s3r2 | 3 | 101.5 | 412 | 5.01 | 2.07 | ~18 |
| s2r2 | 2 | 125.9 | 386 | 3.37 | 1.43 | ~10 |

Rule (brief): largest n whose wall is at least 15% below n-1's, at 4 CPUs a copy. No products: 3 vs 2 -43% / -19%
(yes), 4 vs 3 +25% / +14% (no) -> 3. One product reader: 3 vs 2 +50% / +6% -> 2. Peak RAM per copy is about 1.5-2 GB
by memory.peak (plus 1.3-2.8 GB per warm copy on zram), far below COPY_PEAK_BYTES (14 GiB), which stays as the RAM bound.

## Open / not to redo

- Do not redo the measurement. Not measured: a file where several copies build the products; 4 copies on 16+ CPUs.
- The per-plant time rose with copies (lib-test plant about 15 s at two copies, 16-21 s at three-four): the copies
  share CPUs; the third copy wins only while the plant phase dominates.
- Next step: none needed to land; the gate and plants jobs named in the hand-back prove the head.

## PLANTS-COPIES-WIDE-2 (continuation, branch `task/plants-copies-wide-2`)

The CI red on 11c8b3a52 (`cbench_startup/startup_instr_c` 2249 > 2237, INSTR-REGRESS) is not this change. Evidence
(keke ci-instr and mei ci-gate logs, 12-10): all five failing trains from 06:08 to 08:12 (da643d3db, cf75bf1f5,
3e465d159, 6ec8deb9e, 656b582a7) contain HEAP-RELEASE-EMPTY (crates/boundary/src/heap.rs, runtime.rs). Three of
them (da643d3db, cf75bf1f5, 656b582a7) do not contain this branch. The last green train, c9643705c at 05:27, has
neither. Since then next changed only handoff/ files. The failing builds trace 101 start-up functions where the green
one traced 100. This branch changes only xtask/src/plants.rs, docs and records. Reported to the coordinator
(flag #10176). No code change in this run: clippy and static were clean on the inherited head, and the gate and
plants were rerun on the final head.

- Next step: none for this branch. The start-up count belongs to HEAP-RELEASE-EMPTY.

## PLANTS-COPIES-WIDE-3 (continuation, branch `task/plants-copies-wide-3`)

Same red again on 6a348cd24 (train 01ddafc0d, startup_instr_c 2249 > 2237, attribution "one"). Trains of 12-10
(keke ci-instr, mei ci-gate logs): all 8 red trains (da643d3db, cf75bf1f5, 3e465d159, 6ec8deb9e, 656b582a7,
ef8e9c2f6, 01ddafc0d, 4a3ae4758) change crates/boundary/src/heap.rs (HEAP-RELEASE-EMPTY); only 3 of them carry this
branch (xtask/src/plants.rs). Every train without heap.rs is green (c9643705c 05:27, 9d371601e 10:05 and all earlier).
Flagged as #10187. No code change: clippy and static clean on the inherited head; gate and plants rerun on the
final head.

- Next step: none for this branch. Do not start another continuation for this red; it lands once the train no longer
  carries HEAP-RELEASE-EMPTY's start-up cost (or that story's limit change).
