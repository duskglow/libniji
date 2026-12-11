# RESTRICTED-ENV: server seccomp profiles as a standing test setting

Branch `task/restricted-env-2` (leg 3: `task/restricted-env` merged with origin/next 8504ae853; legs 1-2 on
`task/restricted-env` from ad645802e, role keke:~/w/r5). Leg 3 role mei:~/w/s2 (Xeon 8151).
Reports: `handoff/reports/RESTRICTED-ENV.json`, `RESTRICTED-ENV-2.json`. Decision: D-X.240
(records/decisions/D-X/D-X.240.toml).

## What is in the branch

- `tools/sandbox/seccomp_run.c`: unprivileged launcher (no_new_privs + seccomp). Modes `real` (the profile's
  action), `kill` (SIGSYS for any call outside, except `expect`ed calls, which get the profile's action), `log` /
  `log-errno` (seccomp user notification; one report line per call, program and calling object+file offset).
  Call numbers from the kernel UAPI (`cc -dM -E -include asm/unistd.h`). `--profile` is repeatable.
- Profiles (data, `tools/sandbox/profiles/`): `docker-default.txt` (written by `docker_profile.py` from moby
  `profiles/seccomp/default.json`, Debian trixie golang-github-docker-docker-dev 26.1.5, fetched from the local
  mirror with `pkgsrc_root.sh` + hook; default container capabilities, x86_64; argument tests dropped = more
  permissive), `systemd-system-service.txt` (`systemd_profile.py` over `systemd-analyze syscall-filter`, systemd
  255), `docker-default.expected` (known calls with cause and decision).
- `conformance/run.sh`: `CONF_SANDBOX` prefix for every run (static; dynamic on reference and libniji).
- Standing tier `crates/products/tests/image/sandbox_products.rs`, module `sandbox_products` of the products `image`
  area binary (PRODUCTS-AREA-BINARIES, coordinator note #4419; `image`, not `system`: no privilege needed): 18 static
  + 5 dynamic conformance programs under both profiles in kill mode; on failure reruns in log mode and names the calls.
- Selection (leg 2 finding, fixed): the leg-1 claim "no section, so every libc change selects it" was false. The
  direct tier (the default gate) drops the "carries no section" rule, so the tier ran only for its own files or a crate
  root. `affected --list --files crates/boundary/src/heap.rs` / `crates/rt/src/heap.rs` showed only the layout tests.
  Fix: `IMAGE_WIDE_TESTS` (the tier; `xtask/src/affected.rs`), selected by rule 9 (`layout_tests` in
  `affected/select.rs`) with `LAYOUT_TESTS` for every change that reaches `libc.a`. It is a list of its own, so plants and `run_selects_layout` keep meaning layout
  measurement only. A `TOOL_REACH` row (`affected/readers.rs`, last row, 6) covers `tools/sandbox/profiles/*`: a profile change selects the tier (before,
  those files counted as docs with no tests). Checked on keke: boundary/rt heap.rs, core lib.rs, ld map.rs, csys
  barrier.S and both profile files select it; boundary ld.rs (ld.so only) and docs do not.
- Cost: in gate-3 the two tests took 33.3 s and 25.8 s, with plants loading the host. In gate-2 the whole
  `test -p niji` step, tier included, took 18.9 s. This is now paid by every gate that reaches libc.a; it is the
  coverage the brief asked for.

## Inventory (job restricted-env-inventory, log mode; the whole conformance suite, 167 programs; every workload of
## validation/wl_workloads.sh on the static and dynamic kits of 1ff4cfa16 and the glibc kit)

| profile | call | made by | stock (reference dyn runs, glibc kit) | decision |
|---|---|---|---|---|
| Docker | `get_mempolicy(MPOL_F_MEMS_ALLOWED)` | libniji start-up, every process, static and dynamic (heap `read_at_start`, D-3.27) | not made | EPERM answered as one node (D-3.20): clean, results unchanged. Listed in `docker-default.expected`; the tier runs the EPERM path at every start. Keep vs avoid: RULING NEEDED |
| Docker | `unshare` | util-linux `unshare` (RUN-WRAP of s25_mqueue and the s17 tests) | same | the wrapper's call; not ours |
| systemd | `ptrace` | 4 programs' own instruction counters (s04_classed_memset, s06_mbrtowc_quick_ceiling, s18_exec, s22_cancel_fast) | n/a | the program's call |
| systemd | `mincore` | s03_keep_empty_tunable's own probe | n/a | the program's call |
| both | 7 FAILs (s01_secure, s03_mtrace_secure, s23_tz_secure, s17_setxid*, s17_initgroups) | set-ID exec / newuidmap under no_new_privs | same | harness limit; not in the tier |

Kits under systemd's set: nothing outside, all three kits. Under Docker's: only `get_mempolicy` (static, dyn).
Premise check: `prlimit64(RLIMIT_STACK)` left pthread_create in D-22.31 (now at start-up); `uname` and `prlimit64`
are in both profiles, so neither shows here (they matter under narrower lists: chrony `-F 1`, sshd preauth).

## Open (follow-up briefs)

1. `get_mempolicy` in containers: ruled (#11122): keep the call with its EPERM fallback in this story; a lazy query
   and the follow-ups are owed after landing.
2. Narrow profiles: OpenSSH preauth sandbox and chrony `-F 1` as profiles (premise's uname/prlimit64 cases).
3. Kits nightly: run the inventory over the kits (the job script is keke:~/work/RESTRICTED-ENV/inventory.sh +
   analyze.py, lab paths, not in the tree).
4. `crates/core/tests/oracle/enosys_trap.c` could become a profile for seccomp_run (one launcher).
5. Stock comparison used the host glibc 2.39 (no 2.41 root found on keke).
6. Loader-only code (boundary's `ld` feature, built into ld.so only) does not select the tier, by the same rule 9
   limit as the layout tests. The tier's 5 dynamic programs would see a new loader call, but only when something else
   selects the tier. A "reaches a product" rule (libc.so.6/ld.so) would close the gap: follow-up brief.

## Leg 3 (merge only; mei:~/w/s2; code head e3bd2f8bc, later commits only handoff/)

- XTASK-SPLIT-6 split `affected.rs` into `affected/`. The merge of origin/next 8504ae853 moves the edits to where the
  code now lives (const and rule-9 text in `affected.rs`, loop in `select.rs`, row in `readers.rs`, tests in
  `tests.rs`). The `TOOL_REACH` row goes last so the existing "row N" test comments stay right. The plants
  `image-wide-unselected` and `profile-unreached` now name `select.rs` / `readers.rs`. No new scope.
- clippy and `cargo xtask static`: clean (foreground, on mei). restricted-env-2-gate: rc 0 (direct; the
  products_area.rs change takes the bounded xtask set, FULL is the train's; sandbox_products and the 3 affected tests
  ran). restricted-env-2-plants: 5 of 5 CAUGHT (`handoff/RESTRICTED-ENV-2-plants.txt`). restricted-env-2-precheck
  runs on the final head.
- Gate WARN, report-only: `init_short_programs` [startup-only, fast] fault ratio 358/1000, bound 345 (10 faults
  against the reference's 28, on mei); this branch changes no library code.

## Jobs, legs 1-2 (keke; code head bb7c97593, later commits only handoff/)

- PENDING at hand-back (wall-time limit; all on bb7c97593): restricted-env-gate-4 (direct gate),
  restricted-env-plants-4 (rerun of plants-3 on the final code), restricted-env-precheck-4.
- restricted-env-plants-3 (handoff/RESTRICTED-ENV/plants.txt, 5
  plants, all 5 CAUGHT, on 2212baff6; bb7c97593 changes only a unit test's assertion, none of the planted lines),
  restricted-env-precheck-3 (green on 2212baff6): both superseded by the -4 reruns,
  restricted-env-inventory (leg 1, the inventory above).
- SUPERSEDED: restricted-env-gate-3 (one red: `affected::tests::csys_change_is_full` assumed rule 9 names only the
  layout tests; fixed in bb7c97593; everything else green, the tier included), restricted-env-gate-2 /
  restricted-env-plants-2 / restricted-env-precheck-final (leg 1, before the move); the leg-1 list: restricted-env-gate,
  -plants, -tier, -tier2, -precheck, -precheck2, -profiles, -profiles2, -so.

## Exact next step

Nothing in this story: land task/restricted-env-2. After landing, the follow-up briefs above (the lazy
get_mempolicy query owed by ruling #11122 first).

## Not to redo

The Docker JSON fetch (keke:/dev/shm/claude/RESTRICTED-ENV/profiles2/src/), the inventory
(keke:/dev/shm/claude/RESTRICTED-ENV/inv1/summary.txt), the move into the `image` area and the selection check
(keke:/dev/shm/claude/RESTRICTED-ENV/sel/).
