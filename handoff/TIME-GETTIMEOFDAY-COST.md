# TIME-GETTIMEOFDAY-COST: time() and gettimeofday() per-call cost

Branch `task/time-gettimeofday-cost`; head: see the report json.

## Counts (instructions per call, `cargo xtask bench --compare --counters cbench_time`, shiki, Haswell-EP, kernel 6.8)
The rows call through a volatile function pointer, as the other cbench_time rows do. glibc's exported
symbol resolves to the vDSO function itself, so its count is the vDSO plus the loop.

| row | before | after | glibc |
|---|---:|---:|---:|
| time (NULL) | 47.1 | 31.0 | 16.0 |
| time_store (&t) | 48.1 | 32.0 | 17.0 |
| gettimeofday (&tv, NULL) | 149.3 | 120.3 | 93.3 |

The other cbench_time rows are unchanged (for example gmtime_r 204.0, strftime_iso 742.6). Jobs:
`tgc-cost-base-counts` (before) and `tgc-cost-counts-2` (after). The brief's 82/47 and 213/152
came from a different harness (#13141); this harness's rows are the ones now gated.

## Where the instructions went (before) and what was cut
- `vdso_fn` was out of line on every reading: a call, an acquire load of the state, a bounds check
  and a filter. Now a resolved slot is one inline relaxed load (`vdso_fn` inline; `vdso_resolve` is
  the cold, out-of-line first call). Every vDSO reading gains, including clock_gettime and getcpu.
- time(): the result went back through `KResult` (an errno-range check and branches), then
  `ret::time_result` stored it. Now `t` goes straight to the vDSO's `time`, which stores it itself
  and cannot fail; the call is a tail jump.
- gettimeofday(): the old path was a vDSO clock_gettime, then our own division and store, then
  `store_both`. Without a zone it now calls the vDSO's gettimeofday. With a zone it takes the old
  path, so the zone is still zero-filled (D-23.1).

## Remaining gap (named)
- time +15 (disassembled): saving rbx for the slow path, which LLVM does not shrink-wrap (4); slot
  load, test and branch (3); argument setup and the tail jump (3); the `niji_machine_vcall3`
  trampoline (5). Next step: a `niji_machine_vcall1` trampoline (-4), and the fallback moved into a
  separate cold function so the fast path needs no frame (-4). Expected about +7 over glibc. The
  floor is about +2 unless the export itself resolves to the vDSO (an IFUNC-style export, a
  start-up cost: RULING NEEDED before trying).
- gettimeofday +27: not yet disassembled. The weak versioned symbol defeated
  `objdump --disassemble=gettimeofday`; use the address from `nm -D`. The likely pieces are the same
  as time's, plus the zone test and the `unit` and `ret::zero` result check.

## Decisions in force
- A vDSO gettimeofday or time that has fallen back to the system call inside the vDSO returns
  the kernel's raw result. time cannot fail; for gettimeofday the result is checked (`unit`) and
  becomes -1 with errno.
- Limits are per CPU (Haswell-EP only, measured here) and include the kernel's vDSO code, so a
  kernel change can move them.

## Not done
No D-record row: the behaviour is unchanged.
