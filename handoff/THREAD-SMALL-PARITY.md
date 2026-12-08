# THREAD-SMALL-PARITY: stale `wclass` on a reused thread block; PP mutex ceiling

Branch `task/thread-small-parity` (from `origin/next` c0f69df49). Build role keke:~/w/n3.

## 1. `wclass` on a reused block (spin-up #69)

* **Owned process** (the runtime started it): not reachable. A reused mapping gets its block zeroed
  (`take_mapping`), then `link_locked` → `refresh_words` → `store_view` stores `wclass` with `view`.
  Either reset alone is enough. `a_thread_in_a_reused_mapping_starts_in_the_global_locale` (`crates/boundary/tests/dl_tls_threads.rs`) creates a thread that
  selects `C.UTF-8`, joins it, creates a second thread in the same mapping (reuse is asserted on
  libniji), and checks `uselocale(0)`, `iswalpha(é)`, `iswctype(α, lower)` and `towupper(é)`. It runs
  the same way on the reference and on libniji. Plant `tsp-reuse-stale-words` removes both resets and
  the test catches it; a plant on either reset alone is masked by the other (by design).
* **Foreign process** (registry entries, D-X.58): `clear_words` cleared everything at 0x80-0x187 except
  `heap_cache` (by design) and `wclass`. Today the gap can't be observed: `store_view` writes nothing
  when `!owned()`, and `class_word` masks with `owned_mask`, so a registry `wclass` is always 0. Fixed
  anyway (D-X.203): `carry_initial_words` moves non-zero registry words into the initial thread's
  block, where `wclass` is read unchecked. Test `thread::tests::a_new_thread_on_a_reused_block_gets_empty_registry_words`
  (plant `tsp-wclass-clear`).

## 2. PP mutex (spin-up #187): probe table (keke, glibc 2.39 vs libniji, unprivileged, SCHED_OTHER)

| Case | Reference | libniji before | libniji now |
|---|---|---|---|
| fresh attr `getprioceiling` | 1 | 0 | 1 |
| after `setprotocol(PROTECT)` | 1 | 0 | 1 |
| fresh attr bytes | `00000000` | same | same |
| PP mutex from fresh attr: `mutex_getprioceiling` | 1 (`__lock` 0x00080000) | 0 | 1 |
| attr `setprioceiling` -1 / 0 / 100 | EINVAL | EINVAL | EINVAL |
| NONE mutex `getprioceiling`, static init | EINVAL | EINVAL | EINVAL |
| first PP lock / trylock / timedlock in each thread | **EINVAL**, mutex left unlocked | 0 | 0 (D-22.34, difference row) |
| later PP locks in that thread | 0 | 0 | 0 |
| caller's policy/prio while holding (ceiling 1 or 10) | 0/0 | 0/0 | 0/0 |

Probe sources: ~/w/.scratch/THREAD-SMALL-PARITY/ (the agent host) (`pp_probe.c`, `pp_probe2.c`, `pp_probe3.c`, `pp_bytes.c`), copied to
keke:~/w/.scratch-tsp/, built there: `pp_probe` = reference, `pp_probe.niji` = libniji via `scripts/niji-cc`).

**Raise to the ceiling: open, needs CAP_SYS_NICE** (RLIMIT_RTPRIO is 0 soft and hard on keke). Exact commands for the coordinator:

    ssh keke 'sudo -n ~/w/.scratch-tsp/pp_probe priv'        # reference
    ssh keke 'sudo -n ~/w/.scratch-tsp/pp_probe.niji priv'   # libniji

`priv` adds: a SCHED_FIFO 5 caller with a fresh ceiling (1), ceiling 5, ceiling 10 and ceiling 3, then a SCHED_OTHER
caller with ceiling 10. It prints policy/prio while held, after unlock, and after `setprioceiling`. libniji
raises only a FIFO/RR caller below the ceiling, returns EINVAL when the caller is above it, and restores on unlock
(`protect_raise`, `protect_restore`). Compare the two outputs; a difference is a follow-up story.

## Decisions in force
D-22.33 (a never-set ceiling reads as the FIFO minimum, matched), D-22.34 (first lock succeeds, a difference
with no compat option: RULING NEEDED), D-X.203 (clear `wclass`).

## Not to redo
The probes above; the owned-path analysis (two independent resets).

## Next step
The privileged probe; a ruling on D-22.34's compat option.
