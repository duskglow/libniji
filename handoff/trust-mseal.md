# TRUST-MSEAL handoff (after TRUST-MSEAL-3, leg 1)

Branch `task/trust-mseal-3` (continues `task/trust-mseal-2`; merged origin/next c43f65bf4). Sync with
`--base origin/next` (the locale-files-trust chain and mseal are all not on next).

## What is in force

* Scope (threat model G2): only the locale archive and category files the trust verdict accepted are sealed
  (`Mapper::kept` -> `crate::trusted::seal_kept` -> cold `seal_now`). List of what is not sealed: design doc.
* **vDSO version gate (coordinator #12793), done**: `niji_kernel::vdso::linux_version` reads the vDSO's `Linux` ELF
  note (type 0, 4-byte LINUX_VERSION_CODE), `boundary::sys::kernel_version` reads the vDSO recorded at entry. `SEAL`
  is a three-state `AtomicU8` (unasked, on, off). First seal: below 6.10 (or no vDSO/note) -> off, silent, nothing
  asked or called. From 6.10 unchanged: seccomp check before every seal, only off kept, filter/EPERM reported once,
  ENOSYS silent (#12778).
* Tests: `kernel_types::vdso_linux_note_gives_the_kernel_version` (synthetic notes + the running kernel's vDSO vs
  osrelease: passes on keke 6.8); `locale_products` seal tests now expect 0 mseal calls and 0 reports before 6.10,
  also under the kill filter, the late filter and @system-service (`kernel_seals()` from osrelease).
* D-X.286 is now a record (`records/decisions/D-X/D-X.286.toml`): next generates the decision table from records and
  the table is train-owned (`records-gen` leaves it); the table file is next's copy. Static had reported D-X.286 as
  "cited without a record".
* Merge conflict resolved: next's `report_binding`/`soname_of_view` in `ld/trusted.rs` use `crate::trusted::identity`
  (now `pub(crate)`).

## Jobs (keke, role n1)

* `trust-mseal-3-plants` rc 0: 5/5 caught (handoff/TRUST-MSEAL-3-plants.txt), on 8fea26507 (code identical to head).
* `trust-mseal-3-gate` rc 1 on 8fea26507: SUPERSEDED. Reds: xtask `plants::tests::every_build_of_a_run_gets_one_build_tag`
  ("copy 2 is free": my plants job ran at the same time on the role); `printf_corpus`/`regex_corpus` "products are
  missing" (likely the same overlap; not proven); `init_dynamic_empty_main` 129523 vs 95829 (pre-existing per the
  coordinator: base 129385).
* `trust-mseal-3-gate2` rc 143 on 6974f2fe2 (terminated after "xtask tests that run no products", 8 min): cause NOT
  known yet. First step: `grep -n -i -e terminat -e kill -e signal ~/logs/trust-mseal-3-gate2.log` and the jobrun
  record; then rerun the gate alone.
* `trust-mseal-3-counts` (started when gate2 ended; script `~/work/trust-mseal-3/counts.sh`): base = copy of the role
  with `seal_kept` a no-op (`~/work/trust-mseal-3/base`), `cargo xtask startup-pair --base` (rows setloc, printf,
  wctype, c; 6.8 kernel), then `NIJI_FULL_PROFILE=1 cargo xtask so` (release layout: was `locale 3 > 2`, `tool 3 > 2`,
  `fork 1 < 2`). Results: `~/work/trust-mseal-3/pair.log`, `layout-rel.log`, the job log.

## Not measured: the 6.10+ cost (coordinator note items 1 and 2)

chisato is unreachable from the agent machine: `bash tools/vm_ssh.sh`-style `"${VSSH[@]}" chisato ...` and plain
`ssh chisato` both answer "Host key verification failed". Not worked around (no host-key override). Report it as
REFUSED/INFORMATIONAL; the owner or coordinator must fix access. Expected from the 6.8 decomposition of the previous
run (+14956 per process = procfs Seccomp: scan + prctl + one failed mseal): on 6.10+ about that much PER NEWLY MAPPED
LOCALE FILE (the check runs before every seal), i.e. one archive -> ~15k, per-category en_US.UTF-8 (12 files) ->
~180k user instructions. Far over "a few hundred": RULING NEEDED. Options: (a) `prctl(PR_GET_SECCOMP)` alone per seal
(one call; a filter that kills or lies on prctl is the risk the procfs-first order avoids); (b) a faster `Seccomp:`
scan (one read, a word-at-a-time key search) shared with aio and trust_report; (c) seal the archive only. Recommend
(b) first (no new risk), measured on 6.10+, with (a) if still over budget.

## Next step

1. Read the counts job results (startup-pair WORSE/OK lines; release layout windows). Expect setloc/printf/wctype
   near the no-seal base on 6.8 (vDSO read only); fork's budget: tighten to 1 if it holds (coordinator item 3).
2. Find why gate2 was terminated; rerun the gate alone on the final head; empty-main bound red = pre-existing.
3. Hand back with RULING NEEDED for the 6.10+ cost (above) and chisato access.
