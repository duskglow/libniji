# RESTRICTED-ENV: server seccomp profiles as a standing test setting

Branch `task/restricted-env` (from `next` at ad645802e). Role keke:~/w/r5 (EPYC 7551, Linux 6.8, host glibc 2.39).
Report: `handoff/reports/RESTRICTED-ENV.json`. Decision: D-X.240 (records/decisions/D-X/D-X.240.toml).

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
- Standing tier `crates/core/tests/sandbox_products.rs` (no section: every libc change selects it): 18 static + 5
  dynamic conformance programs under both profiles in kill mode; on failure reruns in log mode and names the calls.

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

1. RULING NEEDED `get_mempolicy` in containers: keep (1 call per start, EPERM = one node, NUMA placement lost in a
   default Docker container on a multi-node host) or avoid it (e.g. Mems_allowed from /proc/self/status: 3 calls,
   all in both profiles; start-up cost unmeasured). Recommend keep; it is already proven clean every gate.
2. Narrow profiles: OpenSSH preauth sandbox and chrony `-F 1` as profiles (premise's uname/prlimit64 cases).
3. Kits nightly: run the inventory over the kits (the job script is keke:~/work/RESTRICTED-ENV/inventory.sh +
   analyze.py, lab paths, not in the tree).
4. `crates/core/tests/oracle/enosys_trap.c` could become a profile for seccomp_run (one launcher).
5. Stock comparison used the host glibc 2.39 (no 2.41 root found on keke).

## Jobs (keke; code head 987817573, later commits only handoff/)

- restricted-env-gate-2 (direct gate, `affected --run`), restricted-env-plants-2 (handoff/RESTRICTED-ENV/plants.txt, 3
  plants), restricted-env-precheck-final (`precheck --jobs --head`); restricted-env-inventory (the inventory above,
  with the final profiles and the launcher before `expect` support; its log mode is otherwise unchanged).
- SUPERSEDED: restricted-env-gate (green, before the failure-message fix), restricted-env-plants (2 CAUGHT,
  expect-ignored WARN-NO-MSG: the message named no expected call, fixed in 987817573), restricted-env-tier (wrong
  package name), restricted-env-tier2 (s25_mqueue's unshare wrapper; dropped from the tier), restricted-env-precheck
  (red: test notes, fixed), restricted-env-precheck2 (partial), restricted-env-profiles/-profiles2 (Docker JSON fetch),
  restricted-env-so (products build).

## Exact next step (COORDINATOR NOTE alert #4419, 16:10Z, arrived after gate-2/plants-2)

Move `crates/core/tests/sandbox_products.rs` into a products area binary as a module, not a binary of its own
(PRODUCTS-AREA-BINARIES, D-X.218; the branch already has the areas image, math, system, text; no runtime area).
1. Pick the area: `system` is nextest's privileged group (namespaces, one at a time); the tier needs no privilege,
   so `image` (start-up products) is the likelier fit: read its main.rs doc and `xtask/src/products_area.rs`.
2. `git mv` it to `crates/products/tests/<area>/sandbox_products.rs`, add `mod sandbox_products;` to the area's
   main.rs (and its doc list), and change its support paths to `#[path = "../../../core/tests/support/..."]`;
   `root()` becomes `CARGO_MANIFEST_DIR/../..` still (crates/products). Register the module in products_area.rs if
   it maps modules.
3. CHECK the point of the tier survives: `cargo xtask affected --list --files crates/rt/src/heap.rs` (and a
   crates/core/src file) must still select it. If an area module is not selected for every libc change, keep the
   own binary and say why on a TESTS: line (the note allows that).
4. Update paths in: D-X.240 `tests`, tools/sandbox/README.md, docker-default.expected comment, plants file cmds
   (`cargo test -p niji-products --test <area> sandbox_products::`... per the area's naming).
5. Jobs: precheck, gate-3, plants-3 (same plants file), precheck-final-2 with --jobs/--head; handback-check.

## Not to redo

The Docker JSON fetch (keke:/dev/shm/claude/RESTRICTED-ENV/profiles2/src/), the inventory
(keke:/dev/shm/claude/RESTRICTED-ENV/inv1/summary.txt).
