# STRING-KERNELS-ZEN1-MID-4: handoff

Branch `task/string-kernels-zen1-mid-4` (= the chain `-mid` / `-mid-2` / `-mid-3`, landing together). Code under test:
a5a092a8e (later commits change only handoff/). Read handoff/STRING-KERNELS-ZEN1-MID-3.md first.

## Scope (coordinator, ruling #9805)

Land a5a092a8e as it is plus the view fix; no memset 129-256 flag test (#9786) and no other kernel work: residual
rows wait for the full measurement. The view fix was already in a5a092a8e: plan/07-decisions/s04-byte-arrays-and-strings.md
equals the merge base with next, D-4.72 is records/decisions/D-4/D-4.72.toml. Precheck on the inherited head: GREEN
(train-owned ok, static, clippy, msrv).

## Jobs on this head (mei, Skylake-SP role s3, base = merge base 2256b9aa0)

- `string-kernels-zen1-mid-4-gate`: direct tier, `cargo xtask affected --run`.
- `string-kernels-zen1-mid-4-plants`: MID-3's plants file, 5 CAUGHT of 5 (results: STRING-KERNELS-ZEN1-MID-4-plants.txt).
  The D-4.72 tests catch every plant on Skylake-SP too, where the `rep movsb` window starts at 4096.
- `string-kernels-zen1-mid-4-sky-percall`: MID-3's percall.sh (avx2_families + strstr_getline), the first Skylake-SP
  measurement of the chain (MID-2 asked for it).

## Skylake-SP counts (instr/call, glibc / base 2256b9aa0 / this head)

| row | glibc | base | head |
|---|---|---|---|
| memcpy/memmove_1024 | 136 | 170 | 155 |
| memset_1024 | 81 | 103 | 96 |
| memchr_128/129 | 56 | 93 | 62 |
| memchr_256 | 79 | 95 | 83 |
| memchr_64/65 | 46 | 49 | 44 |
| memcpy/memmove_4096 | 424 | 78 | **81** |
| memcpy/memmove_16384, _65536 | 43 | 78 | **81** |
| memcpy_10k (strstr_getline, 760000 calls) | 45 | 80 | **83** |

16 rows faster, 7 slower (+3 each). Cause: D-4.72's span compare (`.Lmove_long`) runs before every size >= 257. On
Skylake-SP, sizes from 4096 are in the `rep movsb` window, so they fail the compare and go on to the Rust path as before,
3 instructions later. On Zen 1 every measured copy size up to 65536 takes the span (MID-3: 0 of 129 rows slower), so there only larger
sizes pay it (none measured). No bench/instr_limits row
covers these rows. Ruling #9815 (coordinator, 17:21Z): accepted, land as is (3 instructions in front of a >= 4 KiB
`rep movsb` is not measurable time; 16 rows faster). The follow-up, where the entry takes the window itself and skips
the Rust hop for those sizes, is on the post-series list, to be measured there, not briefed now.

## Open (not this story: wait for the full measurement, owner 12-09)

- Post-series list (#9815): the copy entry takes the `rep movsb` window itself (Skylake-SP rows >= 4096, +3 today).
- MID-3's list stands: memcpy_1024 155 vs 136, memset 129-256 (#9786: cause known, change barred by #9805),
  memset_1024, memcmp_eq_31/32, strcmp_eq rows.

## Do not redo

The view fix; MID-3's plants (they pass on both CPU classes); the Skylake-SP percall on this code.
