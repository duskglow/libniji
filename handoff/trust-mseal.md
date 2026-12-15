# TRUST-MSEAL handoff (after TRUST-MSEAL-4)

Two branches (coordinator note from REVIEW-TRUST-MSEAL):

* `task/trust-mseal-4-scan` (on origin/next cc2a9dfe3, one commit 5c0e8c4eb): the faster shared `Seccomp:` scan.
  `niji::system::StatusField::feed` compares the key once per line start and finds the line end with the vector
  memchr (`bytes::find_u8`); `seccomp_mode` reads into a 2 KiB stack buffer, which holds a usual
  `/proc/thread-self/status` (1533 bytes on keke, `Seccomp:` at byte 926) whole: one read. aio's engine choice uses
  it. Landable alone. Tests: `aio_engine seccomp_from_procfs` (chunks of every size with an empty line and a cut
  key; one read answers, a second read injected to fail).
* `task/trust-mseal-4` (sealing half; contains the same scan commit as 4cbfa6733): merged origin/next (LOCALE-FILES-TRUST
  landed; conflict in hot_text_products.rs resolved to next's `scratch::write_system_file`). Does NOT land until
  the sealed path runs in our own gate on a 6.10+ kernel (owner decides on the host).

## In force on the sealing branch

* vDSO version gate (D-X.286): below 6.10 nothing is asked or called. Only-off cache; filter/EPERM reported once;
  ENOSYS silent. Unchanged.
* New: the filter check runs once per locale call, not per newly mapped file. The loader's per-call `Files` holds
  `unfiltered: Cell<bool>`, passed through `Mapper::kept` to `trusted::seal_kept`: set once the call finds no filter
  (a filter belongs to a thread; the note lives on the calling thread's stack for one selection; the next call asks
  again). Not reachable on our 6.8 hosts (the version gate returns first), so no plant can be caught here: a plant
  for it needs a 6.10+ host.

## Kit for Aqours (validation/mseal-kit)

`run.sh` copies a libniji tree, adds a kit-only switch to the copy (`NIJI_SEAL_KIT=no` = sealing off; no switch in
the product), builds it, and counts `mseal_kit.c` for rows 1, 2, 3 categories, `LC_ALL` and `env`
(`setlocale(LC_ALL, "")`, 12 categories): instructions:u and :k (perf stat, mean of N; else wall time), system
calls (strace -c), callgrind lines. It prints `BAR:` first (MSEAL_BAR, default 300 user instructions per setlocale
call) and a `VERDICT` per row. Command for Aqours on the Yohane 6.12 image, unfiltered, with `$SRC` the libniji
source tree at the sealing branch head:

    sh "$SRC/validation/mseal-kit/run.sh" --runs 1000 "$SRC" /var/tmp/mseal-kit 2>&1 | tee /var/tmp/mseal-kit.log

(`LOCALE=<name>` for a locale installed as category files if C.UTF-8 is not one; output: `BAR`, `COUNT`,
`VERDICT`, `SYSCALLS`, `CALLGRIND` lines.)

## Measured (keke, Linux 6.8, job trust-mseal-4-counts2, logs ~/work/trust-mseal-4/)

* Jobs on eeba49b6c (sealing head; contains the scan): trust-mseal-4-gate2 rc 1, only red
  init_dynamic_empty_main_stays_within_its_instruction_bound 13517/10000 > 13467 (next's own: 13518 on next,
  EMPTY-MAIN-BOUND-DRIFT); 12211 passed. trust-mseal-4-plants2: 4 of 4 caught (scan-newline-kept by timeout: the
  loop stops advancing). The scan branch 5c0e8c4eb holds the same scan commit; its own gate is not run yet.
* trust-mseal-4-counts2 startup-pair (fixed layout, judged), head vs head with seal_kept a no-op: setloc, printf,
  wctype +270 each (WORSE; e.g. setloc 53789 -> 54059), c +0. The last run saw +0 on 92b6ba060. On 6.8 the only
  difference is seal_now's one vDSO version read per locale-loading process. Hypothesis (UNVERIFIED): since the
  LOCALE-FILES-TRUST merge the start-up rows' locale loads reach Mapper::kept, so that read now runs. Pair log:
  ~/work/trust-mseal-4/pair.log on keke.
* Kit on keke (--force-gate, new and old scan): INVALID, every row mapped 0 locale files (C.UTF-8 under libniji maps
  no file here), so on == no and nothing was sealed or checked. Fixed in 60d6be2bd (a row with 0 files stops the
  kit, exit 7; strace calls column). The check's own cost (new vs old scan) is still UNMEASURED.
* Release layout (NIJI_FULL_PROFILE=1 so of the head): the tail of trust-mseal-4-counts2 (still running at
  hand-off); read ~/logs/trust-mseal-4-counts2.log for 'release so rc' and 'windows per mode'.

## gate4 rc 143 (TRUST-MSEAL-3), cause not found in code

gate2, gate3 and gate4 all ended rc 143 in the pass2 phase (test binaries run under libniji's ld.so), with no
`gate: peak memory` line and memory at the 16G cap. jobrun records 143 when its shell gets TERM (124 for the slots
cap; no CAPPED line). The branch's code on 6.8 reads the vDSO only and sends no signal; no test in the diff signals
a group. The sender stays unknown: a group-wide TERM from a pass2 test, or host tooling. INFORMATIONAL.

## Next step

1. Read the release-layout lines of trust-mseal-4-counts2 (above).
2. Find the +270: callgrind one start-up row (setloc) on head vs base (copies in ~/work/trust-mseal-4/{head,base},
   products built); if it is kernel_version (vdso::image_len + linux_version parse), make the read cheap (one PT_NOTE
   walk, no second image_len) or move it where the vDSO is already parsed, and re-run startup-pair to +0.
3. Find a locale libniji maps from files on keke (the startup rows' probe archive, or LOCPATH to a compiled
   directory locale), re-run measure.sh (kit-new vs kit-old with LOCALE=...): the check's cost per call.
4. Gate the scan branch task/trust-mseal-4-scan on its own head (sync the role from a worktree of it).
5. Then hand back both branches with the kit command below. Owner: a 6.10+ gate host; Aqours: run the kit.
