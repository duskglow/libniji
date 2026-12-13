# GATE-LONG-TESTS-3: the three slowest single checks made cheaper

Branch `task/gate-long-tests-3`. Decision D-X.270. Plants: `handoff/GATE-LONG-TESTS-3.plants` (6).

## What each cost, and the change

| item | cause (measured) | change |
|---|---|---|
| `sym_getpass_bound_without_memory` | perf: ~55% of cycles in `gettid` syscalls; one stream lock per byte, and in the test process the lock looks the thread id up with a syscall | `read_line_stream` locks the stream once per line (`stdio::with_lock`, new) and reads with `Locking::Unlocked` |
| form.py | signal.h: 42 compile rounds × 12 tasks (C reports an undeclared identifier at file scope once per unit, so each `si_*` test waited a round); thread pool: Python work serialized by the GIL | C `ice`/`arr`/`init` tests each in a function of their own (`arr` as a static array: constant size still required); probes in forked workers (`header_probe.fork_map`) |
| s13.d/d0 (macro_order.py) | Python parsing under the GIL: a per-line loop, a `realpath` per line marker (cached per output only), 5.8M `re.sub` calls for dependencies | `own_file` cached for the run; one `finditer` pass; mentioned names read only where `expected` uses them; probes and the per-sequence comparison in forked workers |

## Assertions before and after (no check dropped)

- getpass: the same 4 tests, the same assertions, the same 64 MiB line and RLIMIT_AS headroom. Added: the pipe test checks that
  another thread can lock stdin after getpass (`stdin-lock-free=true`).
- form: the same units, facts and FAIL rules. Whole fact table (96,928 (macro, header, config) rows, both sides) equal
  old vs new on the same tree (scratch `equiv.py`, JSON compared with cmp).
- macro order: every sequence, units map and mentioned-name set (9,676 sequences) equal old vs new; the sweep report
  (summary, count, lines) equal after the worker-side comparison.

## Measured alone (shiki, 6-CPU job, NIJI_TRAIN=1; wall s)

| item | before | after |
|---|---|---|
| sym_getpass_bound_without_memory | 52.6 | 3.9 / 4.1 |
| sym_getpass_bound (4 MiB) | 3.3 | 0.3 / 0.6 |
| `header_check.py --only "macro order"` | 105.6 | 56.9 / 58.7 / 48.0 |
| `header_check.py --only "form macro probe"` | 98.3 | 69.7 / 73.3 (103.8 on the first, cold-cache run in the gate wrapper) |

Form is not at half: it is now CPU-bound (≈340 CPU-s of compiler processes, ~40% of it sys: ~12,000 compiler runs, each
2-4 processes) on 6 CPUs. The old code was serial-bound (99 s on the earlier 12-CPU pin, 98 s on 6); the new one
scales with CPUs, so the 12-CPU figure should be lower. That is an estimate, not measured.

## Open / next

- Owed: pass 1's tail on the first CI gates after landing.
- form next lever: fewer compiler runs, e.g. one object unit for the tests and the types (needs the `-c` vs
  `-fsyntax-only` difference checked with the same whole-table comparison), or several units per compiler driver.
- Do not redo: the macro-order output parsing and the per-line loop (already single pass); splitting form across shards.
