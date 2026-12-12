# STATIC-ARCHIVE-SPLIT handoff (leg 7, STATIC-ARCHIVE-SPLIT-4; leg 6 record below)

Leg 7 (`task/static-archive-split-4`, same code as leg 6, handoff/report commits only): the leg-6 hand-back's red was
the shared handback-check tree's corrupted incremental cache, not this branch. On mei s2 (synced `--base
origin/task/static-archive-split-3`) at 2e768dc8d: `cargo xtask clippy` rc 0, `cargo xtask static` rc 0. Leg 6's
named jobs all ended rc 0 (shiki gate, plants1 2/2 caught, sec9d; mei dyncounts, kitcounts), so none was rerun. The
result line, table and next steps below stand unchanged.

Branch `task/static-archive-split-3` (stacked on `task/static-archive-split-2`, which merged origin/next at 8504ae853).
Code head 2a3ea1a45; later commits are docs and handoff only. Role shiki sh3 (synced `--base
origin/task/static-archive-split-2`); kit counts on mei in `~/w/sas3-cnt` (synced `--base origin/next`, merge base
8504ae853). Job scripts: shiki `~/work/STATIC-ARCHIVE-SPLIT-3/` (`sec9.sh`, `sizes.sh`); mei
`~/work/STATIC-ARCHIVE-SPLIT-3/` (`dyncounts.sh`, `kitcounts.sh`, `pfmap.py`, `pfmapso.py`).

## Done this leg

1. Ruling #11346: `bins::plan` takes `bins::Take`. libc.a's layout (`finish_archive`) asks for `Reached` (run-first
   in each window bin, as leg 4 made it); libc.so.6's own layout (`relayout_libc_so`) asks for `All` (list order, as
   at base). D-X.242 says so. Test: `placements_name_sections_in_link_order_and_align_each_bin_after_a_gap` checks
   both orders on the same items; plants `handoff/STATIC-ARCHIVE-SPLIT-3.plants`, 2 of 2 caught.
   A build that leaves out the `ld` group publishes the first libc.so.6 link, laid out from libc.a's archive (run-first). At
   base that link was laid out from libc's list too, not libc.so.6's own. The shipped (full) build always relinks.
2. sec9's 2 % bar against `--gc-sections` is now a report line (`sizes: report:`); fatal: the test suite, the
   release build, hot_text_products, and in `sizes.sh` a start-up fault count above BASE default or a different stdout.
   kitcounts likewise (`kitcounts: report:`; a missing row or a non-static program stays fatal).
3. Dynamic release kit rerun (mei dyncounts, code 2a3ea1a45, against 8504ae853; full tables in mei
   `~/logs/wlc-2a3ea1a45-002724-2857654.log`): 22 equal, 2 down, 6 up (gawk x4 +1, pipe-mix +1, printf-loop +37 of
   1.62 M). wc, md5sum, bash-loop, tar-tv, make-n are back to equal. libc.so.6: same allocated sections as base,
   hot group at base's addresses, cold order differs from 0x1387c0. gawk-sum faults by mapping (`pfmapso.py`): every
   libc.so.6/ld.so/libm/gawk section equal; the extra one is in an anonymous mapping (85 -> 86). Ruling #11386:
   accepted, **cause not isolated**: if the next STATIC-LINK-PULL step or a later dynamic row shows the anonymous page
   again, look there. Per workload (page faults new / base; syscalls-gating where they differ):

   | workload | faults | syscalls | workload | faults | syscalls |
   |---|---|---|---|---|---|
   | gawk-sum | 283 / 282 | = | pipe-mix | 1215 / 1214 | 862 / 861 |
   | gawk-regex | 286 / 285 | = | printf-loop | 1620166 / 1620129 | = |
   | gawk-utf8 | 333 / 332 | = | cut-tr-uniq | 528 / 531 | = |
   | gawk-printf | 277 / 276 | = | sort-enUS | 37585 / 37587 | 225 / 224 |
   | grep-F, grep-E | = | 654 / 653 | sort-C, sort-n, sort-utf8 | = | 222 / 221 |
   | make-n | = | 21275 / 21276 | | | |

   Equal in both: bash-loop, diff, du, grep-i-utf8, gzip-c, gzip-d, ls-l-enUS, ls-lR, md5sum, sed-s, sed-utf8, seq,
   tar-c, tar-gz, tar-tv, wc (and the faults of grep-F, grep-E, make-n, sort-C, sort-n, sort-utf8).
4. Static kit (mei kitcounts): text unchanged from leg 5 (sort 5 471 561 -> 3 318 626; new/base-gc 1.16..2.11);
   `--version` faults: 15 of 18 equal or lower, printf +2, du +1, gzip +1 (ls now -1). Cause (`pfmap.py`, perf
   fault addresses -> sections): `.text` faults -1..-2, but the start-up `.lbss` objects spread from 2-3 pages to 4-6
   (+3..+5 faults). Recorded in STATIC-LINK-PULL-DESIGN L1 with the two pull chains.

## Decisions in force

D-X.242 (splitter, aliases, clusters, window bins with `bins::Take`, `keys.py stable()`), D-22.16 (weak-names edge).
Ruling #11308: the 2 % bar is the next design step (split the C members, keep cluster order without one merged member,
a start-up `.lbss` cluster); briefed after this lands, not started here.

## Open / next step

1. #11386 accepted (cause not isolated). Where to look if the anonymous page shows again: build base + the D-22.16 edge only
   and rerun the dynamic kit (does the cold-order change alone give gawk's +1?), or attribute pipe-mix's fault
   with `pfmapso.py <dir> "<command>"` on mei.
2. sec9 on shiki (`static-archive-split-3-sec9d`, under `gate 32G`: `-sec9` and `-sec9c` under 16G were OOM-stopped at 17.19 GB, rc 143; the whole suite with its RAM target needs more; `-sec9b` ended by me): `sec9:` lines in its log name a failing step.
