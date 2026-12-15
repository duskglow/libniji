# TRUST-MSEAL handoff

Branch `task/trust-mseal`, stacked on `task/locale-files-trust-5` (1c2b85aa2). The story now stacks on
LOCALE-FILES-TRUST-6 (running, chartered to fix -5's CI red); rebase only when -6 has a branch head that lands.

## What is in force

* Scope (threat model G2, review RV19): only the locale archive and category files the trust verdict accepted are
  sealed; the ldconfig cache and the preload file are NOT sealed. Seal point `global_locale::Mapper::kept`
  (`Files::file_as`, `Files::revisit`); `boundary::locale::Glue::kept` seals `locale && len != 0` only.
* `crate::trusted::seal_kept` -> cold `seal_now`: today asks `niji::system::seccomp_filtered` (the shared check,
  moved from aio in 721c9117e: procfs `Seccomp:`, then `PR_GET_SECCOMP`) BEFORE EVERY `mseal`; a filter, `ENOSYS` or
  `EPERM` sets `SEAL_OFF` (now under `phase! first_use(setlocale), zeroed`). `raw::mseal` = number 462 via `raw::syscall`.
* D-X.286, design note (`docs/plans/TRUSTED-FILES-DESIGN.md`) and release note updated for the filter rule (f7e3b2f2a).
* Why the filter check: gate-2 saw `s07_setlocale_first_case` die with SIGSYS (status 159) under the sandbox
  profiles: a filter without `mseal` kills before a 6.8 kernel can answer ENOSYS. With the check (gate-3, 721c9117e)
  all 10193 tests pass, both sandbox profiles and STARTUP-DATA-KEYS included.

## Rulings received this leg (COORDINATOR NOTEs, 12-15; they win over the brief)

1. #12737: ask the seccomp check ONCE per process and cache it (cost: one check per process, not per mseal). A
   process under any filter never seals; the first failed mseal also turns sealing off.
2. OWNER 12-15 (state/PH14-OWNER-RULINGS.md): when sealing is skipped because of a filter (or a failed mseal), report
   it ONCE per process through the shared trust report path (`niji::trust_report`, as `report_ignored` in
   `crates/boundary/src/trusted.rs` does), e.g. "sealing off: a syscall filter does not allow mseal". Test: the
   report appears once under @system-service, and not without a filter. No RULING NEEDED for the filter case.
3. Tests: add the systemd @system-service case: the program runs and does not seal (strace or the report).
4. Hand-back states the measured cost per locale-loading process on 6.8 and (if any host has it) on a kernel with
   mseal, and names who loses sealing: any systemd unit with SystemCallFilter (Aqours handles the Yohane groups).

Open point for the hand-back: "once per process" means a filter installed AFTER a successful check on 6.10+ is not
seen, and a later mseal could hit a kill filter. The note says a kill filter must never be reached; raise this
(recommend: cache only the "filtered" answer; or keep the cached answer and state the residual).

## State (head f7e3b2f2a, pushed; role mei:~/w/s1 synced at 721c9117e)

* Release layout (trust-mseal-layout-rel, 1d95e7069): WINDOW-BIN-BYTES red, inherited from the base: the base's CI
  release log (mei ci-gate-ebf69422b-1797305938.log) has the same locale 3/2, tool 3/2, fork 1/2 and identical bins 0
  and 1; mine adds only `seal_now` to bin 2 (62091 -> 62219 B, +128, headroom 3317). Not this story's to fix.
* Gate trust-mseal-gate-3 (721c9117e): tests all green; `cargo xtask static` FAILED (also in gate-2), cause not read
  yet: `~/w/s1/target/affected-steps/` (the static step's log) or `cargo xtask static` on the role.
* Plants-3 REFUSED: `seal-off-never` pattern now matches 2 `SEAL_OFF.store` sites; anchor it. Plants-2 (1d95e7069):
  3 of 3 CAUGHT. A 4th plant `seal-under-filter` was added (sandbox test, msg `status 159`).
* Counts never measured: `xtask bench` stops at the inherited layout red. Way through: build
  (`cargo xtask bench --build-only ...`, ends red after writing products), then
  `cargo xtask bench --no-build --compare --counters --only cbench_locale,cbench_startup`; same on a clean base worktree
  (scratch `base` worktree exists at 1c2b85aa2) synced with `--base`; never beside the gate in the role.
* trust-mseal-test-3 (full `cargo xtask test`) was stopped by me (stale head, held the role); §9 needs it on the
  final head, plus the release `hot_text_products` run (will stay red on the inherited WINDOW-BIN-BYTES).

## Next step

1. Read the static failure; fix it. 2. Implement rulings 1-3 (cached check, one report, tests), anchor the plant,
add a plant for the report. 3. Sync, gate alone + plants; then counts (head and base); then `cargo xtask test` and the
release hot_text run. 4. Hand back: release layout red as INFORMATIONAL (inherited, numbers above).
