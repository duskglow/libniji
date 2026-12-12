# PERF-NUM-PARSE-CURSOR handoff (leg 5: PERF-NUM-PARSE-CURSOR-3)

Branch `task/perf-num-parse-cursor-3` (= cursor-2's head eaf08ce1d plus this leg). Role mei:~/w/s4 (Skylake-SP;
sync `--base origin/next`). Job scripts: mei ~/work/PERF-NUM-PARSE-CURSOR-3/ (fr.sh: fast so + counts, then release
so + counts; br.sh: the inherited head's two files swapped in, release so + counts, restored). mei and keke give the
same counts (fast inherited head: identical rows).

## Done (this leg)

- Release WINDOW-BIN-BYTES fixed (#11422): `num_compat::strto_word` (inline(never)) is the one strtol/strtoul body
  per source and end; `strtol`/`strtoul` are inline wrappers; core `parse_int`/`IntParse` give the grammar's answer
  before a range rule. Release so on mei: rc 0, tool mode in bins 0 and 2 (2/2). The #11332 bounds hold on release:
  t0 strtod/strtof/atof 350/347/350, tails 73/73/73. D-4.78.
- Rejected variant: `strto_int` out of line (answer returned in memory): fast +10 to +21 per call. Not kept.
- Plant strtoul-measure survived because tailcost's `strtoul` row called `__isoc23_strtoul` (`_GNU_SOURCE` plus the
  host's 2.39 headers redirect it), not the `strtoul` its exports name. The row now calls the C99 entry through an asm
  label (tailcost.c); `strtoul_hex` keeps counting the C23 one.
- D-4.77 corrected: STOPS_AT_ZERO is a constant ~6 instructions per call, and no row bounds it yet.
- Plants file handoff/PERF-NUM-PARSE-CURSOR-3-plants.txt (4 plants; not run yet).

## Open: ruling #11460 (coordinator note 02:51Z; it is the spec now)

(a) strtod_digits release run row 63.42 vs limit 51.1 (fast 51.43; inherited head release also 63.42). Run ONE release
    counts job of origin/next on mei (same row). Equal within spread: set `run strtod_digits` to the release value,
    no headroom, say so in the commit. Lower on next: this branch made it worse; fix it here.
(b) Keep plant digits-zero-test. Give the integer rows (strtol, strtoul, strtoul_hex, strtoull, strtoimax, atoi,
    atol) T = 0 bounds at their release values, in the #11332 shape (mark them from1 in tailcost.c, `t0` lines in
    bench/waste/limits.tsv). The plant must then run on release products
    (`NIJI_FULL_PROFILE=1 cargo xtask so && cargo xtask waste-counts`, msg `t0 row .(strtol|atoi).*over its bound`).

## Open: +9 instructions per call on every integer row (FIX BEFORE SETTING (b)'s bounds)

Same host and harness, release: inherited 221/220/256/222/221/221 (strtol/strtoul/strtoul_hex/atoi/atol/strtoimax)
-> this head 230/230/266/231/230/230. Fast: 223 -> 232 strtol, 224 -> 233 atoi. atoi does not call strto_word, so
probably a ZText helper (peek/bump/taken/window) is no longer inlined now that there is one more call site. Next
step: objdump `atoi` and `strto_word` in both release libc.a files and count `call`s; force-inline the helper (or
route atoi/atol through strto_word), so that it matches the inherited head (strtol 221) with layout 2/2. Then set (b)
at the fixed values. Do not set bounds at 230.

## Then

Commit, sync, the direct gate (`cargo xtask affected --run`), plants (the file above plus digits-zero-test on release),
release counts, hand back.

## What not to redo

The merge, row deletions, digit-run skip, strtol step, #11332 tooling and limits, the layout cause hunt (done: the two
inlined copies), the strtoul-row diagnosis.
