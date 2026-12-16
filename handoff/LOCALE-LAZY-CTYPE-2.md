# LOCALE-LAZY-CTYPE-2 handoff

* Branch `task/locale-lazy-ctype-2` (= `task/locale-lazy-ctype` + one probe commit `0b4fd6eab`), base `ab744a128`.
  Role mei s1. Counts on shiki (the host of the base fault maps; base products `~/work/LOCALE-LAZY-CTYPE/base-so`),
  scripts and maps in shiki `~/work/LOCALE-LAZY-CTYPE-2/` (`count.sh`, `rec.sh`, `textpages.py`, `six-*`, `rec-*`).
* Rulings in force: #12928 (laziness closed, #3348 checks stay at load) and #12940: add a traced probe for a shell
  start, then land only if bash en is at or under 20 windows and no row is worse. If the probe moves another
  bound, stop and hand back INCOMPLETE with the maps.

## What was done

`tools/hottext/probes/p_shell.c`: setlocale, an integer-only snprintf, gettimeofday, geteuid and ttyname(0), all
called through volatile pointers or with non-constant arguments. regen.sh traces every `probes/*.c` file, so this
probe is one list entry, with tier `extra` (the default) and placed last in the probe order.

## Results (fast products, explicit loader, `--version`)

Exact libc text windows per start (perf fault maps, `textpages.py`). Every run of a row gave the same count:

| | ls C | ls en | sed C | sed en | bash C | bash en |
|---|---|---|---|---|---|---|
| base `ab744a128` | 26 | 26 | 27 | 26 | 20 | 20 |
| head `0b4fd6eab` | 27 | 27 | 29 | 28 | 17 | 17 |

(bash en: 8 of 8 runs per side; the other rows: 3 of 3.)

User instructions, medians of 7, two passes (`-counts`, `-counts-2`). The head is above base on every row in both
passes: ls C +108/+162, ls en +216/+129, sed C +187/+209, sed en +173/+116, bash C +91/+82, bash en +86/+90.
Fault totals stay within the +-8 run-to-run band, so the decision uses the exact maps above.

* bash gains 3 windows. `render_simple<ToBuffer>`, geteuid and both ttyname pages move into the hot group.
* ls loses 1 window and sed loses 2 (C and en). The en maps show these are reshuffles past the hot group, not
  probe code: ls and sed run untraced heap, stdio, sys, getopt, statfs and fopen text. The new extra-tier keys
  lengthen the hot group, which moves that text, and it now spans more 64 KiB windows. For example a heap
  function straddles 0x26f000/0x270000, and stdio is split over 0x29f000, 0x30a000 and 0x313000.
* `init_short_programs`: 358 of 358 (fast and release) in the gate, so the probe does not move it.

Under #12940 this is "moves another bound": INCOMPLETE, and I made no further variants.

## Gate and plants on `0b4fd6eab`

`locale-lazy-ctype-2-gate` (mei) ran, in order: static, clippy, the direct tier, `NIJI_FULL_PROFILE=1 cargo xtask so`
(layout contracts), and `hot_text_products` (47 passed). All green. `locale-lazy-ctype-2-plants-2` (mei): 2 of 2
caught (the catalog plants of `handoff/LOCALE-LAZY-CTYPE-plants.txt`). The probe itself is guarded by regen.sh's
check_calls: every library function a probe names must run in its trace.

## Open question / next step (coordinator)

Neither head can land under #12940. The base+catalog head is bash +1. The base+catalog+probe head is bash -3,
ls +1 and sed +2. The common cause is that ls, sed and bash `--version` starts run text that no traced probe covers.
Any change to the hot group's size re-rolls where that text lands. Recommendation: treat this as systemic. Either
trace the real start set (ls/sed/bash-like `--version`: fopen, statfs, getopt_long, heap growth, stdio
fileno/fsetlocking, sysconf, integer snprintf, geteuid, ttyname), giving those probes tier `tool` so they sit
in the hot group ahead of `extra`, or measure these six rows as a layout row in CI. That would be a layout story,
not this one. Alternatively, drop `0b4fd6eab` (revert) and land the catalog follow-up with the bash +1 as an accepted cost.
That is the owner's or coordinator's call.
