# STRCPY-MEMCMP-SHORT-CLASSES: handoff (leg 2)

Branch `task/strcpy-memcmp-short-classes`, stacked on `task/string-kernels-zen1-mid-5` (d74881f7a, still not on
next; sync with `--base origin/task/string-kernels-zen1-mid-5`). Role mei:~/w/s1 (Skylake-SP). Head b6879517c
(code) + this handoff commit.

## STOPPED AT (exact next step)

Jobs running on mei for head b6879517c (started 23:5xZ; the code is final for strcpy/stpcpy):
`strcpy-memcmp-short-classes-gate-3`, then (same chain, ~/work/STRCPY-MEMCMP-SHORT-CLASSES/chain.sh, one after
another so no products build replaces another's mid-test) `-startup-2` (§9: NIJI_FULL_PROFILE xtask so +
hot_text_products) and `-sky-after-4` (percall.sh counts); in parallel `-plants-3` (10 plants, all checked to match
exactly one site). Next: `~/bin/jobwait` them on mei; fix anything red. If you change code after that, rerun all four
(the chain script, plants with a new `--dir .../plants-<n>`).

SUPERSEDED (do not name in JOBS): quick, quick-2 (passed, older heads), sky-after / sky-after-2 / sky-after-3, gate,
gate-2, startup (rc 101: ran beside gate-2, whose products build replaced its products mid-test: 6 start-up tests
failed together; rerun alone as startup-2), plants-2 (refused: two plant anchors matched twice, sc-null-s none).

## Done in leg 2 (strcpy / stpcpy 64-127)

1. e0bf6da88: the 64-127 classes moved to their own sections `.text.niji_machine_strcpy_mid` /
   `.text.niji_machine_stpcpy_mid` (hidden global function labels so the tracer keys them); the existing `jz` from
   .Lsc_a32/.Lsp_a32 is now rel32, no extra instruction. Fixes WINDOW-BIN-BYTES (tool mode 3 windows > 2): with it
   the release build in sky-after-2 had no BROKEN contract.
2. 4fb733e46: the entries compare (s - 1) & 4095 below `niji_machine_strcmp_vlim` (3968 on AVX2, 0 on SSE2: the
   [s, s + 128) page test) instead of rshort_mask (0xfc0); the mid classes lost their own `cmpl $3967; ja` (-2 per
   64-127 call). Offsets 3969-4032 take the SSE2 head (still correct; [s, s + 64) in page there).
3. b6879517c: plant anchors fixed (a comment held "niji_machine_strcpy:"), new plants sc-page128 / sp-page128.

Counts (Skylake-SP, instr/call, glibc / base d74881f7a / after): sky-after-2 (before step 2): strcpy_80 and stpcpy_80
41 / 87 / 46 (1.12); strcpy_16 30/35/33, strcpy_40 35/40/38, strcpy_8 32/33/31, stpcpy_8/12 32/33/31, _chk rows
unchanged (strcpy_chk_80 84/90/90). Expected after step 2: strcpy_80, stpcpy_80 44 (1.07); confirm in sky-after-4.

## Not done (next leg): memcmp head-differs (analysis done, nothing built)

Skylake-SP before (glibc / now): memcmp_hd_96..2048 24/32, hd_8..32 27/25, hd_48/64 24/24, memcmp_eq_8/16 23/30,
eq_24/32 23/37, eq_48/64 27/30, eq_96/128 40/39, eq_256 56/56, eq_1024 165/161, eq_2048 293/273; bcmp_hd_96..2048
24/27, bcmp_hd_8..64 19-21 (ahead); meq rows above parity are not in this brief.
Current dispatch (fold.S niji_machine_compare): `lea -65(n); add cmp_wide; jc (33-64) ; add cmp_low; jnc` then
8-32 bswap probe; 65+ go .Lcmp_other `jns` .Lcmp_big `cmp cmp_long; ja` = 8 instructions before the head; hd 65+ = 21.
Constraint found: with `lea -65` no carry class can include 65+; with `lea -2049` every class ends at 2048.
Design A (recommended, AVX2): `lea -2049; add W (2016: 33..2048, rax = n - 33); jc .Lcmp_wide; add LOW (25); jnc`;
.Lcmp_wide = 8-byte probe (movq, movq, cmp, jne .Lcmp_order: keep both words in regs, D-4.21) then `cmp $64; ja`
to the 65+ head; make the 33-64 body ONE ANDed test of the two blocks (vzeroupper after the jne, first-block mask
recomputed on the diff path) to pay the split. Per path: 8-32 unchanged, 33-64 eq 0 and hd 0, 65+ hd 21 -> 13
(~24 = parity), 65-128 eq -1 if the 65-128 class ANDs all four blocks, 129+ non-hd +1 (eq_256 56 -> 57 vs glibc 56:
a slower row; CLAUDE.md "no measured row slower" -> needs a fix or a ruling). Design B (vector head first for
33..2048, no probe) gives hd 65+ 27 (1.125, misses 1.10) and hd_48/64 +3: rejected.
Open problems for A: without AVX2 (Ivy Bridge) W = 1984 sends 65..2048 to .Lcmp_wide, which must then reach the SSE2
classes without a level test (none found free; LOW = 57 keeps 8-64 as today); folding off (both words 0) sends
65..2048 to the small classes' `n >= 8` exit (the Rust checked entry) where they now take asm classes; dispatch.rs
store_cmp_gates' store-order proof must be redone for the new values. If no free route for SSE2 exists, gate the new
layout to AVX2 by giving SSE2 W = 0, LOW = 2041 is NOT free either (its 33-64 SSE2 class would need `cmp $64`).
Consider RULING NEEDED (memcmp_eq_256 +1) rather than a third design. bcmp/__memcmpeq (fold.S niji_machine_equal)
need the same treatment (bcmp_hd_96+ 27 vs 24: need -1).

## Not done: strncpy / stpncpy 5-48 (not profiled; scan.S .Lsn_*, .Lspn_*), Zen 1 and Ivy Bridge counts

Zen 1 counts ran on keke for the previous chain under a coordinator ruling: ask before running there. Ivy Bridge
(nico/kotori) are timing hosts: counts there need a booking (§5).

## Do not redo

Stpcpy body duplication (considered in leg 1, not done). Option (b) "drop 96-127" was not needed.
