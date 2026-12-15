# TRUST-MSEAL handoff (after TRUST-MSEAL-2)

Branch `task/trust-mseal-2` (continues `task/trust-mseal`), stacked on `task/locale-files-trust-5` (1c2b85aa2, not on
next); sync with `--base origin/task/locale-files-trust-5` so the direct tier covers the whole story.

## What is in force

* Scope (threat model G2): only the locale archive and category files the trust verdict accepted are sealed
  (`global_locale::Mapper::kept` -> `boundary::locale::Glue::kept` -> `crate::trusted::seal_kept` -> cold `seal_now`).
  The ldconfig cache, preload file, dlopen's cache view, charmaps and alias table are not sealed (design doc).
* `UNSEALED: AtomicBool`: only the off answer is kept (coordinator #12768). Before every `mseal` the shared check
  `niji::system::seccomp_filtered` runs; a filter -> off + one report; `ENOSYS` -> off, silent; `EPERM` -> off + one
  report (coordinator #12778: report only when a policy withholds sealing). D-X.286 and the design text say so.
* hot_text_products: the probe locale archive is written 0644. Under umask 002 it was group-writable, the trust
  verdict ignored it (D-X.254), setlocale fell back to C and the rebind probe printed `faults -1`: that, not a text
  fault, was the trust-mseal-test red (both tests; the base fails the same way).
* Tests (locale_products): sealed where the kernel can (ENOSYS: one call, no report), kill filter before setlocale,
  systemd @system-service, and new `locale_files_loaded_after_a_late_kill_filter_are_not_sealed` (oracle mode
  `late`: LC_CTYPE, then the filter, then LC_ALL).

## Not provable on the lab's 6.8 kernels

* Caching ON (the #12768 defect) cannot be planted here: ENOSYS turns sealing off before any filter exists. The late
  filter test's sealed half (one report, process alive) runs only on 6.10+.
* `EPERM` from mseal without a filter is unreachable here: its report is untested.

## Cost (measured, mei, release ungrouped, base 1c2b85aa2 vs head; user instructions)

startup_instr_setloc 55549 -> 70505 (+14956, +27%), printf 60210 -> 75166, wctype 56023 -> 70979; startup_instr_c
2084 = 2084; newlocale_free 12311.1 -> 12311.6; setlocale_en_us_repeat 134.1 = 134.1. The +14956 is the procfs
`Seccomp:` scan (byte by byte, 512-byte chunks), `prctl` and one failed `mseal`, once per process that loads a locale.

## Open ruling (recommendation)

Take the cost off pre-6.10 kernels: read the kernel version from the vDSO's `Linux` ELF note (no system call, never
seen by a filter) once; below 6.10 seal nothing and ask nothing; 6.10+ as now. Backported mseal on an older version
then goes unsealed (the safe side). Alternative: a cheaper `Seccomp:` scanner (shared with aio and trust_report).

## Informational

`hot_text_products::init_dynamic_empty_main_stays_within_its_instruction_bound` red on keke (Zen 1): 129338 vs host
95828, ratio 13497 > 13467, identical on the inherited head and this head; this story does not touch start-up
(startup_instr_c equal base/head). Not investigated further.

## Release layout (keke trust-mseal-2-layout-rel, NIJI_FULL_PROFILE=1 cargo xtask so, head 787db7df8)

WINDOW-BIN-BYTES red (blocking in release): `mode locale: 3 windows > windows-release 2`, `mode tool: 3 > 2`, and
`mode fork: 1 < 2` (tighten). The previous run saw `tool 3 > 2` on the base; whether `locale 3` is the base's too is
NOT known: the seccomp scan now on every setlocale start-up path (6.8) is a likely cause. Not landable until settled.

## Next step

1. Release layout on the base (sync a clean worktree at 1c2b85aa2, `NIJI_FULL_PROFILE=1 cargo xtask so`): is
   `mode locale: 3` inherited? 2. If not, or if the ruling below says yes: the vDSO version gate takes the scan and the
   failed call off pre-6.10 start-up paths (likely back to 2 windows); then rerun the release layout, the gate and
   plants (update the ENOSYS call count test to 0 below 6.10).


(Older plan, superseded by the list above:) implement the vDSO version gate in `seal_now`'s caller, update the ENOSYS test (0 calls
below 6.10) and its plants, re-measure startup_instr_setloc against the base.
