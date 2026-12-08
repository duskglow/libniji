# LOCALE-ADDRESS-SPACE-2: handoff (run 1)

State: branch `task/locale-address-space-2` = `task/locale-address-space` (d4e9f22dd) + merge of origin/next
(913761575) + fix 1. Code head `1b5c94aa1` (later commits: this note and the report). Build role shiki `~/w/sh2`
(Haswell-EP). Rulings: #8433 (fix the heap's segment placement, never raise FIND_PLACEMENT_SLACK), #8434 (fix the
non-C LC_CTYPE loader state), #9300 (mid-run: land fix 1 alone; fix 2 waits on its own branch, briefed separately).

## On this branch (lands)

* Merged origin/next (clean). The red reproduced on the merged head: find over 200000 entries 776 KiB over its
  at-exit mapping at phases 4096/6144 (allowance 548), job `locale-address-space-2-t1`.
* Fix 1 (`ff9a179f2`, `crates/rt/src/heap.rs` `grow_segment`): a refused growth step maps one slab fewer at a time,
  down to one, before the segment ends. Over at-exit mapping 0 to 8 KiB at all 8 phases (job `-t2`). The rt test
  `a_segment_after_the_first_maps_one_growth_step_first` gains a mapping inside the next step. No bound changed.
* Record `records/pending/LOCALE-ADDRESS-SPACE-2-1.toml` (D-3), release note, plants file (2 plants).

## Fix 2: branch `task/locale-address-space-2-dlsym` (head af0866fd1; NOT on this branch)

`dlsym(RTLD_DEFAULT)` before the loader's state exists answers from the start's global scope (`start_object`,
`start_scope` in `ld/dlopen.rs`; `find_at_start` in `ld/dlopen/dlsym.rs`), so setlocale's lookup of the six
compatibility ctype objects no longer maps the 528 KiB `Loader`. Measured: C.UTF-8 +592 -> +76 KiB over C, en_US.UTF-8
+3584 -> +3068 (reference +2988); clippy and s27_dynlink_clauses green (job `-t3`). It turns find_over_200000's
issue #21 check red: find over 3 entries now needs ulimit -v 8640 (was 12344), the walk 44064-44328, so walk minus
3-entry = 35424-35688 > 35000 (superseded gate `locale-address-space-2-gate`, steps "products targets" and
"native"). Ruling #9300: next story first explains the 3.7 MiB by a maps diff; if it is deferred loading the walk
now pays for, the check bounds the walk's absolute need at its measured max (no slack) and still reports walk minus
base; otherwise 35000 stays. Its 2 start-scope plants (in that branch's plants file) have not run yet.

## Measurements (shiki, find 4.9.0, tmpfs, fixed layout; VmSize at exit, KiB)

| build | C | en_US.UTF-8 | over C | C.UTF-8 | over C |
|---|---|---|---|---|---|
| origin/next 913761575 | 12832 | 18448 | +5616 | 13408 | +576 |
| this branch, fix 1 (= merged, no fix) | 12832 | 16416 | +3584 | 13424 | +592 |
| fix 2 branch (both fixes) | 12836 | 15904 | +3068 | 12912 | +76 |
| reference (system glibc) | 3680 | 6668 | +2988 | - | - |

find over 200000 entries, least ulimit -v (KiB) / over its at-exit mapping: next 45336-45592 / 0-8; merged, no fix
45352-45608 / 8-776; fix 1 44576-44840 / 0-8. Fix 1 does not change the 3-file runs (no segment grows there).

## Next

* The fix-2 story (coordinator briefs it). FIND_PLACEMENT_SLACK (548) could tighten (max over now 8 on Haswell-EP)
  once Zen 1 and Skylake-SP are measured. The predecessor's record `LOCALE-ADDRESS-SPACE-1.toml` still describes the
  +596 KiB loader state as left over: true until fix 2 lands.
