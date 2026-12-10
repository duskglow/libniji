# STRING-KERNELS-ZEN1-MID-5: handoff

Branch `task/string-kernels-zen1-mid-5` = the chain (`-mid` .. `-mid-4`, landing together) plus d1ab478ce, 945390915
and 9278cacef (code under test: 9278cacef; later commits change only handoff/). Read handoff/STRING-KERNELS-ZEN1-MID-4.md
first.

## Why this run

CI train 1159 failed `cbench_startup/startup_instr_c` (2284 vs the Zen 1 limit 2237; base 47b00a3c1 ok). Step 0 on
the inherited head a5a092a8e: clippy and static green.

## Cause (measured)

Skylake-SP role, `cargo xtask startup-pair` (5 runs each, exact): merge base 2256b9aa0 2273, a5a092a8e 2335 (+62).
An Intel PT trace of the start-up child (`perf record -e intel_pt//u`, instructions per symbol) puts all +62 in
`niji_boundary::cpu::init_with`: D-4.72's span word was computed twice per decision (`dispatch::select` from the
default window, then `set_avx2_erms_window`), each time reloading the AVX2 flag and both window words. And the static
start decided twice: `strz` on argv[0] (and `env_find` on 16+ variables) calls `cpu::ready()` before the tunables are
read, then the tunables step ran `init_with` again (the merge base does this too).

## Fix

- d1ab478ce: `set_avx2_erms_window(avx2, window)` stores the span from its arguments (a constant per CPU class);
  `select` only drops it to 0 before the flag goes off. Skylake-SP 2281 (+8). Tried and reverted: storing the span in
  `select`'s AVX2 branch with the window computed first (+40; LLVM stopped folding per class).
- 9278cacef (coordinator #9905: decide once here, no limit change): `cpu::decide(t)` keeps a decision already made
  when `t` sets none of the fields `init_with` reads (`sets_cpu_paths`: avx2, erms, fma, rep_movsb_threshold,
  rep_stosb_threshold); the earlier decision used the defaults, so it is the same one. Any CPU tunable re-decides.
  The static start calls `decide`; the start under libniji's ld.so (runtime.rs `init_with` at line ~452) is unchanged.
- Tests (extended `memcpy_on_every_path_stays_inside_both_regions_at_every_alignment_pair`, machine_scanners): the
  span word each `init_with` config writes (after scrambling it through the self-test build path), each CPU field of
  `sets_cpu_paths`, a non-CPU tunable keeping the decision (a forced ERMS bit survives), an AVX2 switch re-deciding.

## Counts (instr per start, user mode, exact over 5 runs)

Zen 1 (coordinator #9887/#9905, counts only; base origin/next 47b00a3c1; the job's environment makes absolute
values differ from CI's, compare deltas: CI 2284 = next 2236 + 48):

| row (delta vs the same run's next) | next | next + a5a092a8e | next + d1ab478ce | next + 9278cacef |
|---|---|---|---|---|
| startup_instr_c | 2261 | 2309 (+48) | 2273 (+12) | 2144 (-117) |
| startup_instr_printf | 59264 | - | 59222 (-32) | 59203 (-61) |
| startup_instr_setloc | 54442 | - | 54415 (-39) | 54286 (-156) |
| startup_instr_wctype | 54927 | - | 54889 (-33) | 54767 (-160) |

Expected CI row: about 2236 - 117 = 2119 against the limit 2237 (limit unchanged).

Skylake-SP (role s1, base = merge base 2256b9aa0, head 9278cacef; `string-kernels-zen1-mid-5-sky-pair-2`):
startup_instr_c 2273 -> 2145 (-128), printf 59810 -> 59649 (-161), setloc 55153 -> 54993 (-160), wctype 55632 ->
55473 (-159). Earlier on this host: a5a092a8e 2335 (+62), d1ab478ce 2281 (+8).

## Jobs on the final code (9278cacef)

- keke (Zen 1): `string-kernels-zen1-mid-5-zen1-once` (startup-pair above). Earlier: `-zen1-pair` (d1ab478ce),
  `-zen1-old` (a5a092a8e).
- mei (Skylake-SP, role s1): `string-kernels-zen1-mid-5-gate-3` (direct tier), `string-kernels-zen1-mid-5-plants-3`
  (6 of 6 CAUGHT: handoff/STRING-KERNELS-ZEN1-MID-5-plants.txt), `string-kernels-zen1-mid-5-sky-pair-2`.
  Superseded: gate, gate-2, plants (1 survived, fixed in 945390915), plants-2 (cancelled), pair1-3, sky-pair (the
  gate rebuilt the products under it).

## Open (not this story)

- The start under libniji's ld.so may decide twice as well (not measured; same `decide` would apply).
- MID-4's list stands (post-series: the copy entry takes the `rep movsb` window itself; memcpy_1024, memset 129-256,
  memcmp_eq_31/32, strcmp_eq rows).

## Do not redo

The cause analysis; the select-branch variant (+40).
