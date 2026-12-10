# STRCPY-MEMCMP-SHORT-CLASSES: handoff (leg 3, final for this run)

Branch `task/strcpy-memcmp-short-classes`, stacked on `task/string-kernels-zen1-mid-5` (d74881f7a, not on next yet;
sync and gate with `--base origin/task/string-kernels-zen1-mid-5`). Role mei:~/w/s1 (Skylake-SP). Code head
b9eea78ea (scan.S unchanged since b6879517c; b9eea78ea adds tests, plant fixes and D-4.73 (a record, records/decisions/D-4/D-4.73.toml)) + handoff commits.

## Scope (coordinator answer to #9945, 2026-12-09T23:50Z)

Land strcpy/stpcpy_80 now. strncpy/stpncpy 5-48 and memcmp/bcmp/__memcmpeq head-differs are remaining gaps to
parity: they go on the post-series list (owner 12-09T05:51Z: residuals wait for the design series), with the designs
and numbers below. Not new stories tonight.

## Done

- Leg 2: the strcpy/stpcpy AVX2 64-127 classes in their own sections (`.text.niji_machine_strcpy_mid`,
  `.text.niji_machine_stpcpy_mid`), and one folded entry test `(s - 1) & 4095 < niji_machine_strcmp_vlim` (3968 AVX2,
  0 SSE2) for NULL, page offset 0 and the [s, s + 128) page (D-4.73).
- Leg 3: plants-3 on b6879517c had 3 survivors, all test gaps, now covered (b9eea78ea):
  `strcpy_never_reads_past_the_page_holding_the_terminator` ran only at the default level, so the AVX2 128-byte page
  limit was never checked against an unmapped page (sc-page128, sp-page128); it now runs strcpy and stpcpy on both
  levels. No test passed a NULL source (sc-null-s): new `strcpy_and_stpcpy_abort_on_a_null_source_on_each_level`
  (S6 abort, SIGABRT, in a child). sc-shll (WARN-NO-MSG) deleted an instruction and the assembler then refused
  `.size niji_machine_strcpy` ("does not evaluate to a constant"); the plant now swaps shll for shrl (same length).
  INFORMATIONAL: that gas error on a 3-byte-shorter strcpy section is unexplained (the jcc padding frags and the
  rel32 jump to the _mid section are the candidates); nothing in the shipped code trips it.

## Jobs (mei, head b9eea78ea content)

`strcpy-memcmp-short-classes-gate-4` -> `-startup-3` -> `-sky-after-5` (~/work/STRCPY-MEMCMP-SHORT-CLASSES/chain.sh,
one after another) and `-plants-5` (10/10 CAUGHT, handoff/STRCPY-MEMCMP-SHORT-CLASSES-plants.txt). Superseded, do not name: plants-4 (sc-shll pattern), gate, gate-2, gate-3 (stopped: tests changed),
startup, startup-2 and sky-after-4 (never started), plants, plants-2, plants-3 (3 survivors, fixed), sky-after..-3.

## Counts (Skylake-SP, instr/call, glibc / base d74881f7a / after)

sky-after-2 (classes only): strcpy_80, stpcpy_80 41 / 87 / 46; strcpy_16 30/35/33, strcpy_40 35/40/38, strcpy_8
32/33/31, stpcpy_8/12 32/33/31; _chk rows unchanged (strcpy_chk_80 84/90/90). After the entry test: see sky-after-5.
Zen 1 (keke, ask the coordinator first) and Ivy Bridge (timing host, needs a booking) NOT measured.

## Post-series designs (not built)

strncpy/stpncpy 5-48 (scan.S .Lsn_*/.Lspn_*), Skylake-SP glibc/now: strncpy_25_25 37/57, strncpy_5_48 40/59,
strncpy_40_32 36/56, stpncpy_5_48 41/63, stpncpy_25_25 39/61, _chk 5_48 47/64. The path is two NULL tests (4), n range
(3), page test (4), scan with a length test per block, then a second length dispatch for the stores and keep-mask ANDed
stores (9-17). Length class first with one scan per class (17-32: both blocks unconditionally, masks ORed) saves ~5
(57 -> 52, 1.41); 1.10 needs ~-16: a new short design.

memcmp head-differs 65+ (fold.S niji_machine_compare): memcmp_hd_96..2048 24/32, bcmp_hd_96..2048 24/27. Design A
(leg 2 handoff, in git history of this file at 5aec5e6fa): `lea -2049; add W; jc` to an 8-byte probe before the 65+
head: hd 65+ ~24, but memcmp_eq_256 56 -> 57 vs glibc 56 (needs a ruling) and no free route found for SSE2 (Ivy
Bridge) and fold-off; dispatch.rs store_cmp_gates' store-order proof must be redone. Design B (vector head first)
gives 27: rejected.

## Exact next step

`~/bin/jobwait` the four jobs on mei; a red: fix, push, rerun all four with new labels. Green: precheck
`--jobs strcpy-memcmp-short-classes-gate-4,...-startup-3,...-sky-after-5,...-plants-5 --head <head>`, then hand back.
