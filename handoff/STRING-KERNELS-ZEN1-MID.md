# STRING-KERNELS-ZEN1-MID: handoff

Branch `task/string-kernels-zen1-mid`. Head: the commit that adds this note, on top of 575ba6533. The code under test
is identical from 50ab3a693 on (the later commits change only the test sweep, the plants file and this note).

## Premise check (read this first)

Instruction counts do not depend on the microarchitecture, only on the path taken. libniji has one AVX2 level
(`niji_machine_scan_level` 0/1), so it runs **the same AVX2 code on Zen 1 and Skylake-SP**: its counts are identical
on both hosts (checked: every libniji column of avx2_families matched). "Tuned on Intel hosts" therefore means
"compared against the reference's AVX-512 path on Skylake-SP and its SSE path on Ivy Bridge". The Zen 1 host is
the only one where the reference also runs its AVX2 path. The gaps are path-structure gaps of libniji's AVX2
kernels and should close on every AVX2 host at once. No Zen-specific variant is needed.

## Done (strlen, rawmemchr)

Profile (hand count of the AVX2 path, confirmed by the counts): a 128-byte string checked [s, a + 64) in four
32-byte blocks, then paid the full 128-byte group loop (entry, fold, vptest) and a locate step that merged two
64-bit masks. That is about 28 instructions for a NUL one block past the head (the reference: one more block).
The fix is a fifth and sixth aligned block (a + 64, a + 96), one branch each, with the loop entering at
(a + 128) & -128. The loop's locate step now goes block by block, one branch each. A five-block-only version
measured worse at 256 B (strlen 74→77, rawmemchr 76→78) because the loop re-checked up to 96 bytes; the sixth block
fixed it. strlen's loop moved to subsection 1, and its SSE2 path is pinned at 0x220 (`LAYOUT(STRLEN-SSE2-PIN)`).

Counts (instructions per call, libniji dynamic, glibc dynamic, `validation/wl_percall.sh`, avx2_families spec):

| row | Zen 1 glibc | before | after | Skylake-SP glibc | before | after |
|---|---|---|---|---|---|---|
| strlen_128/129 | 44 | 65 | **44** (1.00) | 42 | 65 | 44 (1.05) |
| strlen_256 | 71 | 74 | 72 | 67 | 74 | 72 |
| strlen_1024 | 131 | 128 | 126 | 121 | 128 | 126 |
| rawmemchr_128/129 | 45 | 61 | **45** (1.00) | 42 | 61 | 45 (1.07) |
| rawmemchr_256 | 73 | 76 | 67 | 69 | 76 | 67 |
| rawmemchr_1024 | 139 | 137 | 131 | 129 | 137 | 131 |

No row slower on either host: 0 of 117 avx2_families rows rose on Zen 1 or Skylake-SP. Kept gains: every row that
was ahead stayed ahead (strlen 4096/16384/65536 and rawmemchr 4096..65536 each improved by 2 to 6). The SSE2 level
(Ivy Bridge code path; `GLIBC_TUNABLES=glibc.cpu.hwcaps=-AVX2` on Zen 1, base 2256b9aa0 against new): 0 of 117 rows
rose and 11 fell by 1 or 2. No timing host was used. Jobs: keke `string-kernels-zen1-mid-percall-before`,
`-percall-after-2`, `-sse2-level`; mei `string-kernels-zen1-mid-sky-before`, `-sky-after-3`.

instr_limits: cbench_memref has no 128-byte strlen/rawmemchr row, so there is no Zen 1 limit at the fixed size to
tighten. Adding cbench rows `strlen_128`/`rawmemchr_128` plus their limits is a small follow-up.

## Not done (next, in order of reach), with the profile so far

- **memchr_128 93 vs 62 (also memchr_256 95 vs 82).** Same cause plus one more: after the 64-byte head it merges a
  64-byte group, then enters the **256-byte** unrolled loop even when 1 byte is left (n = 129). Design that fits the
  hand count (≈59 at 128): single blocks a, a + 32, a + 64 with length checks on `rcx = s + n - a` (mod 2^64 this is
  exact even when s + n wraps; n can be up to isize::MAX), then the loop. Watch memchr_256 and 1024 (155, ahead):
  the 256-byte loop over a short remainder needs a 128-byte step or the 256 row rises.
- **memset 129..1280 (+7 to +21) and memcpy/memmove_1024 (+35).** Above 256 B the asm entry jumps to Rust
  (`niji_hot_fill_rest`/`niji_hot_move_rest`) and `niji_machine_fill_avx2`. Its 128-byte loop executes a `nopl`
  alignment pad **inside** the loop every iteration (7 instructions per 128 B instead of 6: trace of memset_1024,
  `fill_avx2+91`). Moving the pad before the loop label is worth 1 per 128 B on every large fill. The fixed +21 needs
  a full trace: `wl_trace.sh --list` printed only the call's last 55 instructions. Run it with `WL_LINK=static`
  (dynamic binaries have no libc symbols) and a larger `--max`.
- **strcmp_eq_16..65 (+9 to +11).** Hand count: two separate page tests (a, then b; 8 instructions) and two 16-byte
  xmm blocks for 16..31 B, where the reference's ladder (+7 per 32 B from 16) points to one 32-byte block. The
  candidate is one ymm block at offset 0 when both pages allow. Rows at 128/129 are ahead (82 vs 89) and must stay so.
- **memcmp_eq_32 37 vs 28** while memcmp_eq_33 is 30: the 17..32 class costs 7 more than 33..64. That is a class
  boundary, not a vector-width question.

## Rules that bit (for the next leg)

- `jobrun` labels must start with the story id in lower case.
- wl_percall's job log keeps only the tail. The full table is `~/logs/wlp-<rev>-*.log`. Do not merge specs by row
  name (`memcmp_eq_*` is in three specs with different counts).
- A sync while a job runs in the role is refused BUSY, and a job started then runs the old tree (sky-after-2 did).

## Gate note

gate-3 (575ba6533): every test green (10866 passed), red only on `cargo xtask static` (layout: the new
`LAYOUT(STRLEN-SSE2-PIN)` tag needs a `layout/contracts.tsv` row). The row was added in e506b6204 (offset 0x220, insn mov).
plants-2: 12 of 12 CAUGHT. gate-4, plants-3 and static run on the final head and were still running at hand-back.
