# HOT-TEXT-COUNTS-ON-PASS-2: ratchet bounds print at their ratchet, only bins a mode runs are warned

Branch `task/hot-text-counts-on-pass-2` (continues `task/hot-text-counts-on-pass`, whose note
`handoff/hot-text-counts-on-pass.md` is the record of the first leg). Role shiki:~/w/sh5 (Haswell-EP).
Head: the commit that adds this note; code last changed in bfd6ed9c0.

## Decisions in force (coordinator note on #10004: rulings #9998 and #9999 accepted)
* #9998: `crates/core/tests/data/hot_text_bounds.tsv` marks an exact ratchet row with a leading `=` on its value
  (the measured count, may only go down): CLOCK_CALLS, EMPTY_CALLS, THREE_CALLS, FORK_BOUND. `parse_bounds` returns
  `(key, values, exact)`; `report_bound` prints an exact row through `skip_note::ratchet`:
  `(at its ratchet)` at the bound, `(<n> under its ratchet: lower the bound to <v>)` under it, the bounded line with
  negative headroom (warned) over it. The table test requires exactly those four rows to be exact. Ratios (TRUE,
  FORK, ...), the dynamic empty main instruction ratio and the bins stay tolerance bounds and keep the WARN.
* The openat bounds (`1 + 4 * (nlibs + 1)`) are NOT ratchets: the first gate read 4 of 5 and 7 of 17 (a search-path
  upper bound, not a measured count), so they print with their headroom (bfd6ed9c0). The first leg's note counted
  them among the 0-headroom lines; on this host they are not.
* #9999: `binbudget::verdict` warns a near-full bin only when some counted mode runs it.

## Proof
* Gate 1 (`hot-text-counts-on-pass-2-gate`, dbdbf4b13): rc 0, 18 suites, 2534 passed. The summary's WARN lines went
  from 11 (first leg's gate 2) to 3: fork child fast 715 of 715, startup-only fast 345 of 345 (tolerance ratios at
  their bound, warned by the ruling), window bin 0 (fast) 63916 of 64512, headroom 596. Bins 6 and 7 are gone.
* Plants (`handoff/HOT-TEXT-COUNTS-ON-PASS-2-plants.txt`): 3 of 3 CAUGHT (bin mode filter, ratchet line, parser's
  exact flag). Not planted: `report_bound`'s dispatch (its callers assert bounds, not lines; the gate summary shows it).
* Final jobs (shiki, head bfd6ed9c0 code): `hot-text-counts-on-pass-2-gate2` rc 0, 2534 passed, the same 3 WARN lines, openat 4 of 5 / 7 of 17 with headroom; `hot-text-counts-on-pass-2-plants2` 3 of 3 CAUGHT.

## Open
* TRUE_RATIO 345 and FORK_RATIO 715 (fast) WARN on every run at 0 headroom. If they were set to the measured ratio on
  purpose, they are ratchets too and could take `=`; not decided here (the ruling keeps ratios as tolerance bounds).
* Nothing else left from the brief.
