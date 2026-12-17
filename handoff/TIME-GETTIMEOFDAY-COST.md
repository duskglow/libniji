# TIME-GETTIMEOFDAY-COST: time() and gettimeofday() per-call cost

Branch `task/time-gettimeofday-cost`; head: see the report json. Run 2 (run 1 died on a login failure after
its counts; its ruling #13447 was answered: no IFUNC-style export, take the cheap step, record the gap).

## Counts (instructions per call, `cargo xtask bench --compare --counters cbench_time`, through a function pointer)
glibc's exported symbol resolves to the vDSO function itself, so its count is the vDSO plus the loop.

| row | start (run 1 base) | run 1 (shiki, Haswell-EP) | run 2 (mei, Skylake-SP) | glibc on run 2's host |
|---|---:|---:|---:|---:|
| time (NULL) | 47.1 | 31.0 (glibc 16.0) | 21.0 | 16.0 |
| time_store (&t) | 48.1 | 32.0 (glibc 17.0) | 22.0 | 17.0 |
| gettimeofday (&tv, NULL) | 149.3 | 120.3 (glibc 93.3) | 80.2 | 65.2 |

The vDSO code differs by CPU, so compare the gaps over glibc: time +31 -> +15 (run 1) -> +5, gettimeofday +56 -> +27 (run 1) -> +15.
Run 2's jobs: `tgc-cost3-counts` (first change), `tgc-cost3-counts-2` (final code, clippy too). The other
cbench_time rows are unchanged (gmtime_r 204.0). Not measured on Haswell-EP in run 2: its rows (33/34/123)
still hold as upper bounds; a shiki counts run would let them tighten to about 23/24/110.

## What run 2 cut
- time: the resolved slot is read inline and the call is a tail jump through `niji_machine_vtail1(a, fn)`,
  which takes the target last so the entry is `jmp *%rsi` alone. The slow paths (first call resolving the
  slots, no vDSO `time`, the system call fallback) moved to the cold `time_slow`, so the fast path has no
  frame: `time` is now load, test, branch, jump (disassembled).
- gettimeofday: the same with `niji_machine_vtail2`; a zone argument goes to the cold `timeofday_slow` (zone
  zero-filled, D-23.1). The errno path of a failed vDSO call went to the cold `timeofday_failed`: measured
  equal (80.2 both); kept since it measured no worse.
- vtail1/vtail2 are labels inside vcall3's section, so the start-up hot group (hot_text_products) is
  unchanged; tools/hottext/trace_gdb.py answers them from the virtual clock (target in rsi/rdx).

## Remaining gap (named; D-23.16)
- time +5: slot load, test, branch, the jump to vtail1, its jump. Floor without an IFUNC-style export.
- gettimeofday +15: zone test and branch (2), slot load/test/branch (3), frame (2), zone argument zeroing
  (1), call and vtail jump (2), result check (2), return value and ret (2). The check keeps -1/errno when
  the vDSO's own system call fallback fails (decision in force).
- Systemic option not taken (scope): `ret::zero` with an out-of-line error arm would apply to every caller;
  it moves layout everywhere, so it needs its own story with size and fault counts.

## Tests and plants
s23_time_symbols: sym_time and sym_gettimeofday now call twice, so the resolved fast path runs whatever
ran first in the process, and the zone calls run with the slot resolved. Plants (4): stores dropped on
the resolved time and gettimeofday paths, the fast path ignoring the zone, and the count plant putting
time's out-of-line path back (must fail the Skylake-SP row). The resolving path's store is not planted:
it runs only on the process's first vDSO call, which test order does not fix.

## Decisions in force
D-23.16 (new): no IFUNC-style export; the gap above. Limits are per CPU and include the kernel's vDSO.

## Next step
None required. Optional: Haswell-EP counts to tighten its rows.
