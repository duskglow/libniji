# LAYOUT-STARTUP-FIRST-CLAIM: start-up groups claim the window bins first (D-X.274)

Branch `task/layout-startup-first-claim` (base next 7befdbf4f). Plants: handoff/LAYOUT-STARTUP-FIRST-CLAIM-plants.txt.

## Cause (premise confirmed)

The planner (`xtask/src/bins.rs`, `plan`) placed groups holding `true` first and every other group by width.
libc.so.6's dynamic start-up group `{dyn-tool, dyn-true}` (`__niji_libc_early_init`, `early_init`,
`start_under_niji_ld`, `carry_initial_words`, ...: 6 sections, about 6 KB) has width 2, so every wider later-use
group was placed before it. On next it fits bin 1 by chance. On TRUST-REPORT-7's head (e85f63ace) a tool-only
group took that room, the group went to bin 3, dyn-true planned 3 windows, and `DYN_TRUE_BOUND` read 53 > 52.

## Change

* `STARTUP_MODES = [true, dyn-true]` (the modes with exact start-up rows, `TRUE_BOUND` and `DYN_TRUE_BOUND`).
  `dyn_mode()` builds the `dyn-` mode names, and `so_lists` uses it too.
* Group order: every group a start-up mode counts comes first (widest first), then the rest.
* `put`: the bin that adds the fewest start-up modes wins first, then the fewest modes.
* `Plan::claim_breaches`: a group that is a start-up mode's only text in its bin while an earlier bin of that mode
  has room for it beside that bin's start-up members. `so` prints `start-up first claim: held` or the breaches.
  It is printed, not fatal: a breach is a missed window, and failing the build on it would block everyone.
* Tests (bins.rs): a fixture shaped like TRUST-REPORT-7's case, a fixture for the bin preference, and a seeded
  random test of 300 plans with no breach.

## Bin map (libc.so.6, fast; keke, AMD EPYC 7551; dyn-true sections per bin)

| head | plan | dyn-true windows | bins holding dyn-true text | dyn-true block (`__niji_libc_early_init`...) |
|---|---|---|---|---|
| next 7befdbf4f | old | 2/1 | 0 (34 sections, 14387 B), 1 (9, 7252 B) | bin 1 |
| next + this | new | 2/1 | 0, 1 (one section moved 1 -> 0) | bin 1 |
| TRUST-REPORT-7 e85f63ace | old | 3/1 | 0 (34, 14387 B), 1 (3, 1169 B), 3 (6, 6083 B) | bin 3 |
| TRUST-REPORT-7 + this | new | 2/1 | 0 (37, 15556 B), 1 (6, 6083 B) | bin 1 |

libc.a's plan is unchanged on both heads (it has no `dyn-` modes). The check printed `held` on all four.

## Rows (fast profile, one host: keke; jobs lsfc-rows-next, -rows-fix, -rows-tr7, -rows-tr7fix)

Next before/after: every start-up and window row identical. DYN_TRUE 52/52, TRUE 10/10, startup ratio
358/358, fork 5/5, 7/7, 4/4, dynamic true/locale/tool ratios 1084/1122/1197, calls rows unchanged.
TRUST-REPORT-7 before/after: DYN_TRUE **53 -> 52** (bound 52). The dynamic ratio rows were skipped by the
failure before; after: 1084/1122/1197, the same as next. Every other row equals that head's own. Its `first %.2f`
reads 4000/4000 with or without this change (3000 on next): not this story's.
Window bin headroom (static WINDOW-BIN-BYTES): bin 0 196 bytes (64316 of 64512) on all four; bin 1 822 (next) /
694 (TRUST-REPORT-7); bin 2 5759. libc.so.6 plan residual: bin 0 9 bytes (next + this).

## Open / next

* Bin 0 is near its edge (196 bytes of room in libc.a's head bin). The first claim protects start-up text
  from later-use growth. It cannot protect it from growth of start-up text itself.
* The check does not look at a later bin that gains a start-up mode after a group was placed (a greedy
  edge case). The random test has not hit it. Nothing to redo.
