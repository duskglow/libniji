# STRING-KERNELS-ZEN1-MID-2: handoff

Branch `task/string-kernels-zen1-mid-2` (stacked on `task/string-kernels-zen1-mid`). Code under test: 5853c26a7 (the
later commits change only this note and the report). Read handoff/STRING-KERNELS-ZEN1-MID.md first for strlen and
rawmemchr (done in the first leg) and the premise check (libniji runs one AVX2 path on Zen 1 and Skylake-SP).

## Done in this leg

**memchr (AVX2, n > 64 after a head miss).** Profile (hand count, matches the measured 93 at 128 B): at the bench's
alignment (s = 192 mod 256) the path merged g1's two masks, rounded (g1 + 64) down to 128, which re-checked g1 inside a
256-byte loop group, and located the match through 64-bit mask merges. Now:
- g1 = [a + 64, a + 128) (a = s & -64) as two single blocks, one branch each, no end test before loading (one aligned
  64-byte group, starts below s + n);
- r8 = s + n with one lea (no saturation: the kernel's n <= isize::MAX and a user address < 2^63);
- from g1 + 64 to 256-alignment with no byte checked twice: one 64-byte group if not 128-aligned, one 128-byte group if
  not 256-aligned, then the unchanged 256-byte loop;
- the 128-byte group and the loop locate block by block (ladders), not by 64-bit mask merges.
The machine_scanners memchr sweep now runs from a 256-aligned base with offsets in each quarter of 256, so all four
step choices are taken whatever the allocator returns (before, the base was the allocator's).

**memset (AVX2 fill, above 256 B where rep stosb is not chosen: Zen 1).** The handoff's "nopl inside the loop" was the
JCC padding (D-4.67): r11-based stores (3-byte VEX) and an imm32 add put the fused add/jnz across a 32-byte boundary.
rdx as the base and `subq $-128` make the loop 29 bytes: no NOP inside (checked by disassembly with the padding flags).
One instruction less per 128 bytes.

Counts (instructions per call, libniji dynamic vs glibc dynamic, Zen 1, `validation/wl_percall.sh`, base = the
inherited head 22bb5fd62; job keke `string-kernels-zen1-mid-2-percall-3`):

| row | glibc | before | after |
|---|---|---|---|
| memchr_128/129 | 62 | 93 | **62** (1.00) |
| memchr_256 | 82 | 95 | **83** (1.01) |
| memchr_64/65 | 51 | 49 | 44 |
| memchr_1024 | 162 | 155 | 150 |
| memchr_4096 / 16384 / 65536 | 474 / 1722 / 6714 | 395 / 1355 / 5195 | 390 / 1350 / 5190 |
| memchr_10k (strstr_getline) | 1080 | 858 | 852 |
| memset_1024 | 82 | 103 | 96 (1.17: still open) |
| memset_16384 | 922 | 943 | **816** (was behind, now ahead) |

avx2_families + strstr_getline: 0 rows slower than base, 14 faster. Kept gains: every row ahead stays ahead and improved.
SSE2 level (`GLIBC_TUNABLES=glibc.cpu.hwcaps=-AVX2`, job `-sse2-level-2`): every memchr/memset row identical (no
level-0 code changed). Two refill rows read above base: gl_long 4957.7 vs 4872.1 (sd 25.36; the run before read
4996.5 with sd 0 on the same scan.S level-0 code) and ss_pairmiss_4k 2201.4 vs 2193.0 (sd 8.43). Both vary run to run
on unchanged code, and the base column is one cached measurement; OPEN: re-measure the base several times before
deciding they are noise (not done for lack of time). Skylake-SP not re-measured (below).
Plants: 8 of 8 CAUGHT (`-plants-2`); the first run (`-plants-1`) found the masked-head entry untested (fixed: the sweep
now also starts at page offsets 4033, 4064, 4095).

## Not done (next, in order)

- **Skylake-SP counts not re-measured in this leg** (no role on that host was assigned; the first leg showed libniji's
  columns identical on both hosts). Next leg with a Skylake-SP role: run handoff `percall.sh` there.
- **memset 129..256** (inline in fold.S, not the fill) and the rest of memset's +7..+21: needs a full trace
  (`WL_LINK=static`, larger `--max`).
- **memcpy/memmove_1024 (+35)**: the move loops hold no padding NOP (checked); needs a trace of the Rust
  `niji_hot_move_rest` path.
- **strcmp_eq_16..65 (+9..+11)** and **memcmp_eq_17..32 (+7)**: see the first leg's handoff for the hand counts.
- cbench_memref rows strlen_128/rawmemchr_128/memchr_128 and their Zen 1 instr_limits rows (first leg's follow-up).
- INFORMATIONAL: a heuristic scan of scan.S/fold.S for padding NOPs inside backward-jump ranges lists casecmp,
  memcmp/__memcmpeq and env_find/env_slot (ranges may span cold paths; not checked per iteration).

## Rules that bit

- A queued jobrun's wrapper can be killed but its inner job may already have started: use `kill-mine <role> --kill`.
- gas turns an undefined `.L` label into an undefined symbol without an error: check `nm | grep ' U \.L'`.
