# LAYOUT-TRACE-MEASURED handoff (docs/plans/LAYOUT-JITTER.md design B)

Branch `task/layout-trace-measured` from next 73f10066a. Role keke n4 (Zen 1 build host), fast products unless named.
Decision D-X.1005. The plan document itself is on `task/layout-jitter-plan` (not on next yet), so it is not edited here.

## What changed

* `tools/hottext/dyn_link.sh`: the one link of a dynamic probe program (crtbeginS.o/crtendS.o included).
  hot_text_products.rs (`dyn_link_with`, `dyn_startup_program`) and `ldso_trace.sh` both use it, so the traced
  program cannot drift from the measured one (the shared cause: two hand-kept copies of the link).
* `ldso_trace.sh`: the interpreter and libc.so.6 `true` traces (and their slow / 1-node checks) run `page_faults
  true` linked by that script, with the test's environment (LANG=en_US.UTF-8, LD_LIBRARY_PATH). The tracer
  already ran to process exit; the old probe was a bare main without crtbeginS, so `__cxa_finalize` never ran.
* Coverage check (in every `cargo xtask so`): fails by name when the dynamic start-up row's program is missing
  from either trace set, or the libc.so.6 trace never ran `__cxa_finalize`. LT-1's static check is unchanged.
* `tools/hottext/probes/p_shell.c` (from LOCALE-LAZY-CTYPE-2's, extended with getopt_long, heap growth past
  the first region, fopen/fileno/getc/fclose, statfs): tier `tool`, traced right after p_loc (ahead of p_cold, the
  extra tier). Guarded by regen.sh's existing check_calls (each named function must run).
* `DYN_TRUE_BOUND` =46/44 -> =45/41 (fast from the head-counts job, release from the gate's full-profile
  hot_text_products: "41 of 44, lower the bound to 41"). `layout/traced-keys.d/LAYOUT-TRACE-MEASURED.tsv`: the 60
  keys new to dyn-true (no other mode's set changed).
* `xtask/src/affected/repo.rs` (outside the brief's Touches, needed for a green gate): the csys reference scan read
  every `layout/**/*.tsv`, so this story's reason fragment (it names `niji_machine_*` keys) made two affected tests
  red (`csys_falls_back_to_full_when_unsure`, `layout_manifest_names_select_the_layout_check`: escalation). The
  fragments are read only by the traced-set check: now skipped in that scan. Any later fragment naming a csys key
  would have hit the same.
* Plants (handoff/LAYOUT-TRACE-MEASURED-plants.txt): 2 of 2 caught (exit-path, marked `layout:traced` since the
  plants tool builds ungrouped otherwise; reasons-scan).
* No `LAYOUT-JITTER` allowance line was recorded in hot_text_bounds.tsv since 12-16: nothing to pay back.

## Measured (base 73f10066a vs head, same role and host, back to back)

| | base | head |
|---|---|---|
| hot_text_products DYN_TRUE (fast) | 46 | 45 |
| hot_text_products TRUE (fast) | 10 | 10 |
| hot_text_products, fast | 47 passed | 47 passed |
| libc.so.6 plan windows/bound: dyn-true, dyn-tool, true, tool, locale | 2/1, 4/2, 1/1, 4/2, 3/2 | 2/2, 3/2, 1/1, 3/2, 3/2 |
| static plan windows/bound: true, tool, locale | 1/1, 3/2, 3/2 | 1/1, 3/2, 3/2 |
| perf map, dynamic true, libc.so.6 windows (3 runs, identical) | 19 | 16 |
| cold-tail windows of the exit path | 0x270000 exit_handlers::finalize, 0x2a0000 __cxa_finalize, 0x3b0000 fork::forget_dso | none |
| exit functions in libc-so/layout-bins.tsv | absent | bin 0, signature dyn-true |

The perf map (scratch fmap.py, file offset -> window) also shows 13 windows at 0x80000-0x180000 in BOTH builds,
which the plan's map did not list; their nearest symbols are not start-up code (they differ between builds), so
they are probably not instruction fetches. Not chased (same count base and head): INFORMATIONAL.

## Pad sweep (job ltm-pad-sweep, scratch patch, never committed)

Injection point: a safe-Rust function in `crates/legacy` (libc only; no `unsafe`, so no unsafe_code lint), a run of
`black_box` statements, reached from `getttyent` (niji-boundary) under a never-true `black_box(0) == 1` branch. The
pad is absent from ld.so (nm). Three builds on the head, fast:

| pad bytes | DYN_TRUE | TRUE | short programs | libc.so.6 windows (perf map, 3 runs) | hot_text_products |
|---|---|---|---|---|---|
| 0x13fb8 | 44 | 10 | 358 / 358 | 16, identical | 47 passed |
| 0x153b9 (+5,121) | 44 | 10 | 358 / 358 | 16, identical | 47 passed |
| 0x1dfac (+40,948) | 44 | 10 | 358 / 358 | 16, identical | 47 passed |

Every start-up row is unchanged across the sweep. The hook itself (a branch added to getttyent in niji-boundary)
reads 44 against the head's 45 at every pad size: its own codegen effect, constant across d. The pads came out at
about 25 bytes per statement, not the 20 aimed for, so the sizes are 0x13fb8 + d' rather than 0x10000 + d.

## Open / next

* Release DYN_TRUE: the gate's full-profile hot_text_products reads it (row 44 kept unless it reads lower).
* The 0x80000-0x180000 windows: attribute them (perf `-F ip,addr` per fault) in a follow-up.
