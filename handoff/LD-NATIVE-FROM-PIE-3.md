# LD-NATIVE-FROM-PIE-3: handoff (continues handoff/LD-NATIVE-FROM-PIE-2.md and handoff/LD-NATIVE-FROM-PIE.md)

Branch `task/ld-native-from-pie-3` (on `task/ld-native-from-pie-2`, origin/next merged in at 33679dc52). Role
shiki:~/w/sh3. Stopped early by the owner's quota pause (until 12-13 23:00Z; coordinator note on #12210): merge, entry
check removal, push, hand back. No new measurements were taken in this run.

## Done in this run

- Step 0: clippy and static green on the inherited head 866ff5cbc (job ld-native-from-pie-3-static0).
- Ruling #12179 (yes): merged origin/next once (33679dc52). `search.rs`: next's `ControlFlow` callback now on
  `Prefix::trusted_dirs` (returns `()`, like next's free function); next's free `trusted`/`trusted_dirs`, which read
  the compile-time `PREFIX`, dropped; `dirs` ends with `ctx.prefix.trusted_dirs`. next's new `--list-diagnostics`
  test (`ldso_program_options.rs`) reads the products' prefix through its record. `code-health-accepted.tsv`: both
  rows kept. This also settles -2's report.rs `system_dirs` INFORMATIONAL (report.rs uses `Prefix::trusted_dirs`).
- Ruling #12178 (yes): run-time entry check removed (f65452b2d): `ld::check_prefix`, its call in `entry::run` and the
  product test `ldso_refuses_a_malformed_prefix_record` are gone; `check_interp_prefix` (build time) stays;
  `Prefix::of_record` stays as the statement of a valid record (unit tests). D-27.121 updated.
- 3ad6fe567: `search_dirs_follow_the_search` now also breaks inside the default directories' walk (nothing did).
  Plants: handoff/LD-NATIVE-FROM-PIE-3-plants.txt (2). -2's `entry-check-skipped` is obsolete; its other ten plants
  target code this run did not change.

## Found (static, not measured)

- The `__niji_ld_prefix` GOT slot (one of the 5 new relocated words) existed only for the entry check: every other
  access is relaxed to `lea`, but the inlined check did `add __niji_ld_prefix@GOTPCREL(%rip), %r12`, which the linker
  cannot relax in a shared object (seen in the -2 final products, address 0x1222 in `niji_ld_start`). With the
  check gone the slot should go too: verify with `readelf -SW` (`.got` 0x1e8 on base) and the rel-*.txt diff.
- The other 4 new relocated words are the `SYSTEM_DIRS` pointer table (mislabelled `strcmp` in rel-final.txt):
  -2's one-site loop reads it; base's `PREFIX == "/"` branch got each string by `lea`.
- Expected /bin/true delta now about +214 - 89 - (GOT slot, ~6) = about +120 (to measure).

## Jobs on code head 3ad6fe567 (shiki)

- ld-native-from-pie-3-static2 (clippy + static): rc 0.
- ld-native-from-pie-3-plants: 2 plants, 2 CAUGHT (RAM dir /mnt/zram/claude/LD-NATIVE-FROM-PIE-3/plants-1).
- ld-native-from-pie-3-gate2 (direct tier, 31 targets): **RED**, 1 of 1411:
  `niji-products::image hot_text_products::init_cold_startup_functions_are_grouped`: libc.a's
  `nscache::Memory::map_shared` section is not in the hot group. This build's fast `hot-text.list` has no
  `map_shared` line (and no `7NsCache6attach`), while the fast lists in roles sh4 (-2's pre-merge head, 01:42) and
  sh5 (another story, 02:54) do have `map_shared`. The assertion is older than the branch base. Cause not found:
  `NsCache::region_path` builds the region path from a run-time directory (`dir_len`), so whether the trace reaches
  `map_shared` may depend on the trace environment, not on this branch; not yet proven either way.
- Page-fault WARNs (negative headroom, e.g. first localtime_r 1162 of 1125) as in -2's start-up job; not compared
  with base.
- Superseded: static0 (inherited head 866ff5cbc, rc 0); static1 and gate (head f65452b2d, killed to retest the
  final head).

## Open

- Bar (delta <= 0) still not met: do not land until the next leg measures it.
- The gate red above must be explained (no flakes) before any landing.

## Next (exact)

0. The grouping red: build origin/next 4debe9e83 in a clean role and compare its fast `hot-text.list` for
   `map_shared` with this head's; if next has it and this head does not, diff the trace logs (`ldso-trace` with
   the prefix, D-27.121) for the nscache lookups; if both lack it, it is next's (report INFORMATIONAL).
1. Re-measure on this head: ~/work/LD-NATIVE-FROM-PIE-2/iter.sh and profile2.sh on shiki (base = origin/next at
   the merge, 4debe9e83), plus the relocated-word diff (relstr.py).
2. Step 2 of the -2 handoff: no pointer table in `search`'s default-directory loop (e.g. the system directories as
   one NUL-separated byte string split at run time, or the root branch back to a per-string call site without
   bringing the closure vtables back; see the -2 handoff on one `in_dir` call site).
3. Step 3 of the -2 handoff: per-address diffs of `link::finish`, `c_string`, `run`, `expand`, `search`.
4. Then the direct gate, plants (this file's two plus -2's ten), and the §9 start-up checks (`cargo xtask test`,
   `NIJI_FULL_PROFILE=1` hot_text_products).
