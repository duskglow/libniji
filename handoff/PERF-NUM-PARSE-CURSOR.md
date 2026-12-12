# PERF-NUM-PARSE-CURSOR handoff (leg 4: PERF-NUM-PARSE-CURSOR-2, refresh leg 2)

Branch `task/perf-num-parse-cursor-2`, code head 42cb962a3 (merged with origin/next df3115782) plus this record.
Role keke:~/w/n3 (sync with `--base origin/next`). Job scripts: keke ~/work/PERF-NUM-PARSE-CURSOR-2/ (m.sh, cnt.sh,
rel.sh, relc.sh, fastc.sh).

## BLOCKER: the release build breaks WINDOW-BIN-BYTES (flag #11391)

`NIJI_FULL_PROFILE=1 cargo xtask so` on this branch: `mode tool: 3 windows of 65536 bytes > windows-release 2`
(job perf-num-parse-cursor-2-rel, 01:01Z; the same red at perf-num-parse-cursor-counts4 on the previous leg's head).
next's CI release builds (78e90c659 .. 8229f8135) are 2/2. Bins 0 and 1 are full (headroom 248 and 52 bytes) and
tool mode spills into bin 2; the members tool runs include `num_compat::strtol/strtoul<ZText>` (2110 bytes). The
branch must not land until this is fixed: the train builds release.
Cause (diff of target/product/release/layout-bins.tsv, next's CI release build 00:25Z vs this branch, sections
whose signature has `tool`; script bindiff.py in the scratch dir): tool mode +1275 bytes:
`num_compat::strtol<ZText, PtrCell<i8>>` +2138 and `num_compat::strtoul<ZText, ..>` +2110 (new), strtoimax +86;
gone: `s08_numeric::strtol_narrow` -1999, `parse_u64<Known>` -868, strtoul 284 -> 93.
Next step: make strtol and strtoul (and strtoimax) share ONE out-of-line integer machine instantiation over
`ZText` (signedness as a run-time argument or after the shared magnitude read), so tool mode carries one ~2.1 KB
body, not two; re-count the strtol-family rows (tail 1, T=0), release build (layout 2/2), gate, plants.

## Done (this leg)

- Ruling #11332 applied (42cb962a3): tailcost counts T = 1 for rows marked `from1` (strtod, strtof, atof);
  waste-counts judges those rows from T = 1 (T = 4000 minus T = 1) and prints the head read (T = 1 minus T = 0)
  unbounded; a new `t0` limit kind bounds T = 0 (+2 +1%) on release products only (fast: skipped with a note); a
  T = 1 row without a `t0` line is red. Unit test `a_row_with_a_t1_point_is_judged_from_it_and_its_t0_has_its_own_bound`.
- Limits from the release libc.a (written before the layout check; counted by relc.sh, no .profile marker so
  waste-counts itself would not judge it): tail strtod/strtof/atof 73 (439-366, 436-363, 439-366); t0 strtod 350,
  strtof 347, atof 350. strtol family stays at 1.
- D-4.77 (record) for `Stop::STOPS_AT_ZERO`, the digit table and the float digit-run skip.
- Plants file: +2 (waste-t1-slope, waste-t0-bound); a plant dropping `from1` was removed: it cannot be caught by
  design (the head read, 16, is inside the tail slack, and the ruling leaves it unbounded).

## Measured (keke, Zen 1, release libc.a of 42cb962a3's code; instructions per call, harness cnt.sh)

    row                  release   glibc   bar
    strtoul "12345"      219       198     <= 225  MET
    strtol "12345"       220       193     <= 139
    atoi "12345"         221       194
    strtoul16 "0x7fff"   255       201     <= 249
    strtod "1.5"         351       685     <= 238
    a64l "abc"            57        42     <= 93   MET
    inet_aton            437       656     <= 431
    ether_aton           377       247     <= 246

tailcost release: strtod T=0/1/4000 350/366/439 (head read 16); fast 352/370/454 (head read 18, tail 84, passes
73 + slack 89.7). All other tail rows flat (strto* integer 1.0).

## Jobs on 42cb962a3 (keke)

perf-num-parse-cursor-2-gate2 (direct tier) and perf-num-parse-cursor-2-plants2 (12 plants, one file): see the
hand-back for their results. fastc (fast waste-counts green, xtask waste tests 14 ok, xtask clippy clean).

## What not to redo

The merge, the row deletions, the digit-run skip, the strtol step, the #11332 tooling and limits.

## Later

strtod T > 0 (the parse and decision on an 8-unit head); the T = 0 bars above (shared head cost, #11140/#11212).
