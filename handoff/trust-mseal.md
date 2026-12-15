# TRUST-MSEAL handoff

Branch `task/trust-mseal`, stacked on `task/locale-files-trust-5` (1c2b85aa2); sync with
`--base origin/task/locale-files-trust-5`. The story will stack on LOCALE-FILES-TRUST-6 (running, chartered to fix -5's
CI red); rebase only when -6 has a branch head that lands.

## What is in force

* Scope (threat model G2, review RV19): only the locale archive and category files the trust verdict accepted are
  sealed; the ldconfig cache and the preload file are NOT sealed. Seal point `global_locale::Mapper::kept(path, addr,
  len, locale)` (`Files::file_as`, `Files::revisit`); `boundary::locale::Glue::kept` seals `locale && len != 0` only.
* `crate::trusted::seal_kept(path, addr, len)` -> cold `seal_now`. State `SEAL: AtomicU8` (UNASKED, ON, OFF) under
  `phase! first_use(setlocale), zeroed`. The seccomp check (`niji::system::seccomp_filtered`) is asked ONCE, at the
  first seal (ruling #12737). Filter -> OFF + report; `ENOSYS` -> OFF silently; `EPERM` -> OFF + report.
* Report (owner 12-15): `niji::trust_report::report_not_sealed(sys, path, reason, secure)`, the shared `report_in`
  path. `Report` gained `what` (`ignored` / `not sealed`), so the line reads `niji-trust[PID]: not sealed FILE (REASON)
  for `. One fixed key (`NOT_SEALED_KEY`, kind `seal`): once per process (the OFF swap); the datagram plus user marker
  only without a filter (the shared rule: no `socket` under a filter), so under a filter only the `LD_DEBUG=trust`
  line shows. Reasons: `a seccomp filter is active`, `mseal refused`.
* Tests (`locale_products`): `accepted_locale_files_are_sealed_where_the_kernel_can` (now also: 0 not-sealed lines),
  `locale_files_are_not_sealed_under_a_kill_filter` (locale_seal.c `filter`: installs SECCOMP_RET_KILL_PROCESS on
  462 before setlocale; coordinator 12-15, the Yohane/Devuan case), `locale_files_are_not_sealed_under_system_service`
  (seccomp_run `--mode kill` with systemd-system-service profile). Each: lives, rows all `ok ok`, exactly 1 line.
* D-X.286, design note, release note (front matter fixed: was the static red) updated.
* Plants file `handoff/TRUST-MSEAL-plants.txt`: 7 plants (anchors fixed: the old `SEAL_OFF.store` refusal is gone).

## State (head 13a2c1cd2, pushed; mei:~/w/s1 synced at it; precheck GREEN)

* Jobs started on 13a2c1cd2: `trust-mseal-gate-4` (gate), `trust-mseal-plants-4` (plants). Check with
  `ssh mei '~/bin/jobwait trust-mseal-gate-4 trust-mseal-plants-4'`; read `~/logs/<label>.log` (tail only).
* Release layout WINDOW-BIN-BYTES red is inherited from the base (base CI log mei ci-gate-ebf69422b-1797305938.log;
  this story adds only `seal_now` to bin 2: 62091 -> 62219 B, +128 at 721c9117e; re-measure, `seal_off` adds a little).
* Counts never measured. Way: `cargo xtask bench --build-only ...` (ends red on the inherited layout after writing
  products), then `cargo xtask bench --no-build --compare --counters --only cbench_locale,cbench_startup`; same on
  the clean base worktree (`/home/claude/w/.scratch/TRUST-MSEAL/base` at 1c2b85aa2) synced with `--base`, as a
  `jobrun <label> baseline`; never beside the gate in the role.
* `cargo xtask test` on the final head not run yet (§9), plus the release `hot_text_products` run (stays red on the
  inherited WINDOW-BIN-BYTES).

## Open ruling for the hand-back

"Once per process" (#12737) means a filter installed AFTER the first seal on 6.10+ is not seen; a later `setlocale`
loading a new file then calls `mseal` and a kill filter kills the process (coordinator 12-15: "never crash").
Recommend: cache only the "filtered"/OFF answer (do not store ON; one line in `seal_now`): on 6.8 identical cost
(ENOSYS turns sealing off at the first call), on 6.10+ one procfs read per sealed locale file. Not testable on 6.8.

## Next step

1. `jobwait` gate-4 and plants-4; fix what they find (plant results: 7 expected CAUGHT; `seal-system-service` and
   `seal-under-filter` need seccomp; on 6.8 a filter-free kill only via the filter tests).
2. Counts: head and base as above (cbench_locale, cbench_startup rows; state the cost per locale-loading process on
   6.8: one procfs `Seccomp:` read + one failed mseal). 3. `cargo xtask test` (jobrun kind `test`) on the final head.
4. Hand back: JOBS gate-4, plants-4, the counts labels; release layout red INFORMATIONAL; the ruling above; who loses
   sealing: any process under a seccomp filter (systemd units with SystemCallFilter=, self-sandboxing programs).

## Results this leg (head 13a2c1cd2)

* trust-mseal-gate-4 GREEN: 10199 passed, 0 failed; conformance 51 passed.
* trust-mseal-plants-4: 5 CAUGHT, 2 WARN-NO-MSG (`seal-under-filter`, `seal-system-service`): both mutants died with
  SIGSYS as intended (`failed: status Some(159)`), the plant msg said `status 159`. Fixed in the plants file (msg
  `status Some(159)`); rerun the plants on the new head (all 7) as `trust-mseal-plants-5`. Skip step 1 below.
