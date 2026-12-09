# SHADOW-PROBE-FROM-HASH

Branch `task/shadow-probe-from-hash`, code head a6c07594f (this note and the report come in the commit after it).

## Done

- `crates/boundary/src/thread.rs`: claim and lookup share one probe, `shadow_probe(head, tp, claim)`: they start at
  `shadow_hash(tp)`, wrap within the chunk and move to the next chunk only when one is full. In lookup mode it stops at the
  first empty slot (keys are never cleared and a claim takes the first empty slot of its sequence), and it never maps
  or writes. `shadow_entry` = `shadow_probe(&SHADOW_HEAD, tp, true)` plus the selftest `NO_ROOM` check, as before.
  `carry_initial_words` = `carry_words(&SHADOW_HEAD, tb::tp(), tb::current())`. Nothing else in the registry changed.
- Test `crates/boundary/tests/tb_shadow_carry_probe.rs` through the selftest hook `carry_faults(index)`. It forks a
  child and builds a fresh chunk (MADV_NOHUGEPAGE) holding an entry at hashed slot 11, 63 and 0. With the entry's pages
  present, it counts the minor faults (RUSAGE_THREAD) of the carry plus a carry for an absent pointer with the same
  hash. 0-1 faults are expected; the check allows up to 3. A scan from slot 0 takes about 11 faults at slot 11 and
  about 75 at slot 63.
- Plants file `handoff/SHADOW-PROBE-FROM-HASH-plants.txt` (4 plants; carry-scan-from-slot0 is the brief's plant).

## Not done (budget: 80 calls; the mei slot queue held every job 20+ minutes)

- The test was never run before the gate: its first job waited in the queue and was cancelled so the branch could
  be synced. The gate and plants jobs are its first runs.
- The brief's fault table is queued but not read: job `mei:shadow-probe-from-hash-faults2` runs
  `handoff/SHADOW-PROBE-FROM-HASH-faults.sh <base e0eb6cee9> <head a6c07594f>`. It waits for the counts job's kits,
  then runs `ls --version` under perf stat page-faults. ASLR off (setarch -R), it sweeps `ulimit -s` = 256 MiB + 4k
  KiB for k = 0..63, which moves mmap_base, and so tp, one page per step and walks the hashed slot through every
  index. It also takes 12 runs with ASLR on. Each set gives min/median/max for base and head. Expected: the base
  sweep spreads by about 64 faults and the head sweep is flat at about the base minimum.
- Start-up rows: job `mei:shadow-probe-from-hash-counts2` (queued) runs `wl_count.sh . seq ls-lR` and
  `cargo xtask startup-pair --base <base tree>`. §9's two start-up checks (`cargo xtask test`, hot_text_products)
  were not run.

## Exact next step

`ssh mei '~/bin/jobwait shadow-probe-from-hash-gate2 shadow-probe-from-hash-plants2 shadow-probe-from-hash-counts2
shadow-probe-from-hash-faults2'`. If a gate or plants job is red, fix it. Otherwise read the faults log (sweep and ASLR
lines) and the counts log (faults and instructions rows, the startup-pair verdict), put the table in the hand-back,
run §9's two start-up checks, and hand back COMPLETE if head faults <= base on every row.
