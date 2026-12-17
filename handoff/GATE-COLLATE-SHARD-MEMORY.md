# GATE-COLLATE-SHARD-MEMORY (owe #799)

Branch `task/gate-collate-shard-memory`, code head 6e1ba550e (handoff commit on top). Role mei:~/w/s1.

## What was wrong
Each `collate_root::generated_root_collation_is_the_references_en_us_shard_*` test kept one sort key per code
point (1112063) in its own `vec![0u8; 4096]`; `truncate` keeps the capacity, so 4.5 GB of keys per shard. The
gate starts the three shards together: `niji-locale::reference` alone ran into the 16G cap.

## What changed (test only: crates/locale/tests/reference/collate_root.rs)
- Keys packed at their length in one buffer with a `u32` end per code point; the order is sorted as code point
  indexes (equal keys in code point order, the same order as the old `(key, index)` sort). Every adjacent pair
  is still compared (0 differ on all three shards), the corpus still on shard 0.
- Code points held as `char`, encoded on the stack per pair (no String per code point).
- The two LC_COLLATE images are leaked once (they were copied and leaked per parse).
- `ORDER_KEY_BYTES` = 16 MiB bounds the packed keys while they are built (measured 12047892 bytes): the growth
  fails the test at once, not at the cgroup. No memory grouping in nextest was needed: the memory itself shrank.

## Numbers (mei, debug test profile, `/usr/bin/time -v` max RSS of one shard alone)
| | base 5817c19f5 | head |
|---|---|---|
| shard 0 | 4585756 kB | 145792 kB |
| shard 1 | 4585364 kB | 146140 kB |
| shard 2 | 4586120 kB | 145936 kB |
| `gate 16G` + `affected --run --only niji-locale::reference` | killed at the cap (rc 143, job peak 17.18e9 B) | rc 0, gate peak 5.2G |
| direct gate (`affected --run`, selects niji-locale::reference) | | rc 0, gate peak 4.2G |

Jobs: gate-collate-shard-memory-base (baseline: shards alone), gate-collate-shard-memory-base-gate (baseline:
the cap), gate-collate-shard-memory-head (head: shards alone and the reference target under gate 16G),
gate-collate-shard-memory-gate (direct gate), gate-collate-shard-memory-plants (1 CAUGHT).

## Plant
`handoff/plants-gate-collate-shard-memory.md`: `key-whole-buffer` appends the whole 4096-byte scratch per key
(the old growth); caught by shard 1 with "the sort keys pass" in 9 s.

## Not to redo / next
Nothing open. If the reference localedef changes and the keys grow past 16 MiB, the assertion names the code
point; raise the bound only with the new measurement.
