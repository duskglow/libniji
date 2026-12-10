# STRING-KERNELS-ZEN1-MID-3: handoff

Branch `task/string-kernels-zen1-mid-3` (stacked on `-mid-2`, itself on `-mid`; the chain lands together). Code
under test: 202be2235 (later commits change only this note and the report). Read handoff/STRING-KERNELS-ZEN1-MID.md
and -MID-2.md first. The inherited head was clean (clippy, static; MID-2's gate-3 rc 0 on 5853c26a7).

## Done in this leg

**memcpy/memmove 257 B to 64 KiB (D-4.72).** Static trace of memcpy_1024 on Zen 1 (`WL_LINK=static wl_trace.sh
--list --max 4000`): 158 instructions = asm entry 11 + Rust hop 24 (`hot_move_rest`: fold resolve, size class,
`bulk_move`, NULL tests, the `rep movsb` window test) + AVX2 kernel 123. The entry now takes the AVX2 kernel itself
(`.Lmove_long` in fold.S, as the memset entry already does for its fill): `n - 257 < niji_machine_move_span`, then
explicit NULL tests (NULL -> Rust -> S6 abort), then a tail jump to the hidden `niji_machine_move_avx2_entry`. The
word = min(window start, AVX2_COPY_END) - 257 with the AVX2 flag, else 0 (`cpu::move_span`; written by
`cpu::publish_move_span` and `dispatch::select`). It lives in the memset words' line (.data1), no new line.

Counts (instr/call, libniji dynamic vs glibc dynamic, Zen 1, `validation/wl_percall.sh`, base = 86d21fa22;
keke `string-kernels-zen1-mid-3-percall`, code identical to the final head):

| row | glibc | before | after |
|---|---|---|---|
| memcpy/memmove_1024 | 135 | 170 | **155** (1.15: still open) |
| memcpy/memmove_4096 | 423 | 434 | **419** (now ahead) |
| memcpy/memmove_16384 | 1575 | 1490 | 1475 |
| memcpy/memmove_65536 | 6183 | 5714 | 5699 |
| memcpy_10k (strstr_getline) | 977 | 935 | 920 |

avx2_families + strstr_getline, all 129 rows: 0 slower, 9 faster. SSE2 level (`glibc.cpu.hwcaps=-AVX2`, keke
`-sse2-level`): all 129 rows identical (the SSE2 side of the gate is unchanged). Skylake-SP not measured (no role
there); its window (4096..) keeps sizes from 4096 on the Rust path, so there only 257..4095 move.

Tests: small_copy's `each_build` now runs the checked (folding off) entries with the AVX2 build too (folding off sends
1-64 and 129-256 through the span compare); its NULL children cover AVX2 with folding off and 4096/65536/65537 with
folding on; machine_scanners checks `cpu::move_span` per window class and the live word per build.

## Not done (next, in order)

- **memcpy/memmove_1024 155 vs 135 (+20).** What is left is the kernel (123) and the entry (19). The bench's
  placement takes the backward path (d - s mod 4 KiB in (0, 2048)): 7 x 128-byte steps, then two 32-byte steps of a
  top-tested loop (6 instructions each + a 3-instruction exit) and the held ends. A bottom-tested 32-byte loop saves
  about 3. A held 128-byte head block was rejected by timing (TIMING-N100-MEMMOVE-4K-REGRESS): do not redo.
- **memset_129..256 44 vs 37 (+7): cause found, not changed.** The classed-page swap is off by default (ruling
  #3434, COMPAT-20), so every class runs page 0's SSE2 129-256 body (31 instructions: 16 movups + 4-instruction
  broadcast) instead of the AVX2 one (22). Options: a flag test before the SSE2 body (AVX2 -> 37 = parity; the SSE2
  level +2 per call, 44 -> 46 vs glibc 48/55 there, still ahead, within the owner's 5%), or a span word as above
  (AVX2 -2 more, SSE2 +2). Either needs the owner's keep-the-gains rule checked on the SSE2 rows; the brief's "not
  slower on Ivy Bridge" says no SSE2 row may rise: RULING NEEDED before changing it.
- **memset_1024 96 vs 82 (+14)**: entry 19 (the erms test, `n > 256`, NULL, flag, jmp: 9 after the class tests) +
  fill 64 (7 x 6 loop + head + 4 tail stores). A word like `move_span` saves 2-4 in the entry.
- **memcmp_eq_31/32 38 vs 29-31**: static trace 26: the 8-byte bswap head test (6) runs before the 17-32 class
  (two 16-byte compares); see the first leg's note on the class boundary.
- strcmp_eq_16..65, cbench_memref rows and Zen 1 instr_limits rows: as in the first leg's handoff.
- OPEN from MID-2: SSE2-level gl_long / ss_pairmiss_4k variance (not re-measured).

## Rules that bit

- A plant on a .S file must anchor on its `niji_machine_<fn>:` label (`plants` REFUSED all three asm plants).
- A plant that makes a test die by a signal prints no "panicked": match the `... FAILED` line or SIGSEGV (`plants-2` WARN-NO-MSG).
- Editing a comment in a tested file after the count jobs started makes them stale: reverted, the D-row carries it.
