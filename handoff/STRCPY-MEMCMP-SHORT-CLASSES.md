# STRCPY-MEMCMP-SHORT-CLASSES: handoff (leg 1)

Branch `task/strcpy-memcmp-short-classes`, stacked on `task/string-kernels-zen1-mid-5` (d74881f7a, not yet on next;
sync with `--base origin/task/string-kernels-zen1-mid-5`). Role mei:~/w/s1 (Skylake-SP).

## STOPPED AT (exact next step)

4fa297dd8 passes strcpy_family_sweep_on_level and strcpy_never_reads_past (job `strcpy-memcmp-short-classes-quick`,
mei) but `xtask so` (products build) fails the start-up layout contract WINDOW-BIN-BYTES: "mode tool: 3 windows of
65536 bytes > windows-release 2" (log ~/logs/wlp-4fa297dd8-u88632333-224225-1341627.log on mei; window bin 0 headroom
1208 after the change). The new classes add about 380 bytes of hot text (strcpy and __stpcpy_chk). Next: read
developer-flow-reference §9 (start-up code / layout), then shrink or move: (a) put the 64-127 classes and the
.Lsc_a128/.Lsp_a128 paths in `.subsection 1` as niji_machine_strlen does (check how the window bins size a symbol
with a subsection), (b) drop the 96-127 class (strcpy_80 needs only 64-95), (c) both. Rebuild (`cargo xtask so`) on
the role until the contract holds, then rerun the quick test, gate, plants (handoff/STRCPY-MEMCMP-SHORT-CLASSES.plants)
and the percall script (copy in the report; base = d74881f7a). The gate and plants started on 4fa297dd8 were stopped
(superseded); the after-percall failed on the same contract.

## Done in this leg: strcpy / stpcpy 64-127 (code commit 4fa297dd8)

Profile of strcpy_80 before (hand count of the path, matches 87 measured with ~11 for the harness loop): entry 8
(two NULL tests, page test), heads at 0/16/32 14, then no NUL in 64 bytes: vzeroupper + jmp 2, the aligned 16-byte
scan from s + 64 ~16, a call into the memmove kernel for 81 bytes (frame 9 + kernel ~20), terminator + ret 2.
The surplus is the scan + memmove call (~45 of the 46 over the reference).

Change (scan.S, strcpy and __stpcpy_chk, which stpcpy/__stpcpy jump to): when [s, s + 128) lies in s's page
(offset 1..3968), one 32-byte test for 64-95 and one for 96-127, then 3 or 4 overlapping 32-byte stores and the
terminator stored on its own (D-4.21); no NUL in 128 bytes: the aligned scan starts at s + 128 (first mask's low
bits cleared with shr/shl). Entry: (s - 1) & 4095 against niji_machine_rshort_mask (existing word, 0xfc0 on AVX2)
folds the s NULL test into the page test (-2 per call for every length); NULL s and offset 0 reach .Lsc_page /
.Lsp_page (NULL -> Rust rest, S6; offset 0 -> SSE2 head). __strcpy_chk (.Lsk_*) is unchanged (strcpy_chk_80 1.07).

Tests: strcpy_family_sweep_on_level extended (len 0..=132, offsets 3960..4095 and 0..1, room-short abort also at
3968). Plants: handoff/STRCPY-MEMCMP-SHORT-CLASSES.plants (9).

## Counts (instr/call, Skylake-SP, wl_percall; glibc / before d74881f7a / after)

See the report json and the job logs `strcpy-memcmp-short-classes-sky-before` / `-sky-after` (base column = d74881f7a).
Before (Skylake-SP): strcpy_80 and stpcpy_80 41 / 87, strcpy_16 30 / 35, strcpy_40 35 / 40, strcpy_8 32 / 33,
memcmp_hd_96..2048 24 / 32, memcmp_hd_64 24 / 24, memcmp_eq_48/64 27 / 30.

## Not done (next leg)

1. memcmp / bcmp / __memcmpeq head-differs above 64 bytes (fold.S niji_machine_compare / niji_machine_equal).
   Profile (code path): 8 dispatch instructions before the first load (lea, add cmp_wide, jc, add cmp_low, jnc, jns,
   cmp cmp_long, ja), the 32-byte head block 5, vzeroupper + bsf 2, byte re-read + order 6 = 21 (meq: 16) against
   ~13 (meq ~10) for the reference after the harness. Need -5 (memcmp) and -4 (meq) for 1.10.
   Design analysed, not built: one carry class first. `leaq -2049(%rdx), %rax; addq cmp_wide, %rax; jc` with
   cmp_wide = 2016 (fold + AVX2: carries for 33..2048, rax = n - 33), then `addq cmp_low` (25: 8..32) as today: 8-32
   keep their 5 instructions; 33..2048 take the 8-byte probe (4; an unequal word orders at .Lcmp_order: hd = 13 vs 21)
   then `cmp $64; ja` to the 65+ head (+2 for 33-64 rows: memcmp_eq_33..64 are 30 vs 27 on Skylake-SP, check the
   owner's keep-the-gains rule per host first). Without AVX2 the words must give n - 8 after both adds (wide 1984 =
   65..2048 into the same probe then `cmp cmp_long` to the SSE2 classes; low 57); folding off: both 0, so the sign of
   n - 2049 sends 8..2048 to the small classes' `n >= 8` exit (the Rust checked entry) where 65..2048 now take the
   asm classes: keep that by testing it, or accept with a record. The words change at run time (dispatch.rs
   store_cmp_gates: the store order keeps every intermediate pair safe); re-derive that proof for the new values.
2. strncpy / stpncpy 5-48 (+7 to +24; strncpy_40_32 56 vs 32 on Zen 1): not profiled yet. Entry: two NULL tests,
   n-1 <= 63, page test, SSE2 only scan of up to 4 blocks, keep-mask stores (scan.S .Lsn_*, .Lspn_*).
3. Zen 1 and Ivy Bridge counts for all rows (Zen 1 counts ran on keke for the previous chain under a coordinator
   ruling; ask before running there).

## Do not redo

The stpcpy body duplication idea (a separate stpcpy body without the room check would save the `movq $-1, %rdx;
jmp` and the room compare, 4 per call) was considered and not done: it duplicates the class code; measure first.
