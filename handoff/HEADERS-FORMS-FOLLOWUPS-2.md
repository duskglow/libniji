# HEADERS-FORMS-FOLLOWUPS-2: SCHED_* and __USE_TIME_BITS64 ACCEPTED rows settled; header_check --only form

**State:** branch `task/headers-forms-followups-2` (from origin/next 392fd46d8); code head a2914a8f2 (later commits: handoff/ only); see
`handoff/reports/HEADERS-FORMS-FOLLOWUPS-2.json`. Role keke:~/w/n1. No new decision row: the kept names rest on
D-24.12 / owner ruling R3 (SCHED_*) and D-X.178 / ruling #8776 (`__USE_TIME_BITS64`).

## Challenge #9340 (answered by coordinator note)
Brief step 2 (undefine `__USE_TIME_BITS64` on x86-64) contradicted active D-X.178: 2.41 defines it on x86-64 and
util-linux's libuuid exports `uuid_time64@UUID_2.40` only when it is defined. Coordinator: keep it, re-own its
ACCEPTED row to D-X.178, no header change. Done.

## 2.41 probe table (black box, keke, stock Debian trixie root: libc6-dev 2.41-12+deb13u5, linux-libc-dev 6.12.117-1)
Exit status of one-line units only (`#ifndef`, `#if (N) != v`, `_Static_assert`/`static_assert`); no header text.
Script: keke `~/work/headers-forms-followups-2/sched_probe.py` (root: `mkroot.sh`, `trixie/`; output `probe.tsv`).

| name (value) | c (-std=c17) 2.39 / 2.41 / niji | c + _GNU_SOURCE 2.39 / 2.41 / niji | c++ (gnu++17) 2.39 / 2.41 / niji |
|---|---|---|---|
| SCHED_NORMAL (0), SCHED_EXT (7), SCHED_FLAG_RESET_ON_FORK (1), _RECLAIM (2), _DL_OVERRUN (4), _KEEP_POLICY (8), _KEEP_PARAMS (16), _UTIL_CLAMP_MIN (32), _UTIL_CLAMP_MAX (64), _KEEP_ALL (24), _UTIL_CLAMP (96) | undef / undef / undef | undef / def pp ice / def pp ice | undef / def pp ice / def pp ice |
| SCHED_FLAG_ALL | undef / undef / undef | undef / undef / undef | undef / undef / undef |
| __USE_TIME_BITS64 (1), after `<time.h>` | undef / def pp ice / def pp ice | undef / def pp ice / def pp ice | undef / def pp ice / def pp ice |

So every one of the 11 SCHED_* names is one a later reference defines, in the same configurations, value and form:
all kept, with the fragment `docs/differences.d/behaviour/sched-normal-sched-ext-sched-flag-sched-h.md`. None dropped.

## What changed
* `form.py` ACCEPTED: the `sched.h` row narrowed from every name (`None`) to the 11 names, owner "D-24.12 (ruling
  R3)"; the `__USE_TIME_BITS64` row re-owned to D-X.178. No row owned by this story remains. The list did not grow.
  (The brief's "remove the settled rows" cannot apply literally: the names stay, so the rows stay, as F1's does.)
* `header_check.py`: `join_problems` also returns how many module problems runs found nothing; each counts one passed
  unit. Before, `--only "form macro probe"` (the module's `problems_title`, which no other unit title matches) ran the form probe but a clean run counted 0 units and printed "no unit selected". (`--only form` also matches 569 other unit titles, so it never failed that way.)
  Full runs' `N failed of M` grows by the number of clean module runs (form, samedef).

## Not to redo
The trixie root and the probe above.
