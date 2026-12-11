# MEASURE-LOADER-PROOF: a dynamic measurement proves libniji's loader ran, or it fails

Branch `task/measure-loader-proof` (from origin/next dc4cb6ded). Code final at aed93147d; later commits handoff/ only.
Decisions in force: none new (lab tooling; no D-row).

## Cause (brief step 1): an interpreter rewrite that did not take, and no check

Neither premise candidate. Evidence (shiki, products of role sh4, 16:58Z build):
* libniji's loader never execs or hands off (`crates/ld`, `crates/ld-so`: no execve). A copy of /bin/true whose
  PT_INTERP is rewritten in place to a /tmp symlink of libniji's ld.so **does** run libniji's loader: 22,114
  instructions, then rc 127 `libc.so.6: cannot open shared object file` (no LD_LIBRARY_PATH). It never falls back.
* When the rewrite does not happen (patchelf missing: it is installed on none of shiki, keke and mei; or an in-place
  rewrite whose path is longer than the old one), the copy keeps the host interpreter and runs silently as glibc:
  135,997 instructions and 52 faults against /bin/true's 135,996 and 51.
* PERF-GAPS-1210's own log (shiki `~/logs/perf-gaps-1210-counts-3.log`) prints `pg: patched`, then 22 rows equal in
  all three columns, its own C rows too (`c-empty` 103,270 / 50 everywhere). So the patch step did nothing and nothing
  checked it. Its script and RAM scratch are gone, so the exact failing command cannot be named (NOT VERIFIED which
  of the two failure modes).
* The STARTUP-RELAY-EXEC-SHIKI relay (`page_faults.c`) is only in `hot_text_products`, not in that script.

No host change is needed or recommended: installing patchelf would remove only one way to fail; the proof catches all.

## The change (brief step 2)

`validation/loader_proof.c` (`loader_proof LDSO PROG [ARG...]`): one unmeasured start of PROG under PTRACE_TRACEME,
stopped by the kernel after execve and before its first user instruction. AT_BASE (from `/proc/<pid>/auxv`) is where
the kernel mapped the interpreter. The GNU build id of the object mapped there, read from the child's memory, must
equal LDSO's, and the instruction pointer must be that object's entry. Then the child is killed.
* Marker on merit: the build id libniji's linker wrote into its ld.so, read from what the kernel mapped. Neither
  loader nor program can alter it before the stop. Measured runs are separate processes: **cost 0** to them.
* Refusals (exit 1) name the mapped file and both build ids. Static program (AT_BASE 0) and a program that did not
  start (exit 127) are refused too. LDSO without a build id: exit 2.
* Callers: `validation/wl_kits.sh` proves every dynamic-kit program before step 2 (rc 1, nothing measured);
  `cargo xtask bench` proves the libniji dynamic column's program before its rounds (`bench.rs prove_loader`).
* Self-test `validation/loader_proof_test.sh`, wired in `affected.rs` VALIDATION_SELF_TESTS. The bench unit test
  `niji_dynamic_build_links_libniji_libc_so_under_its_loader` is extended for `prove_loader`.

Paths NOT covered (open):
* The start-up tables (snapshot kit `startup.sh`, off-tree; it copies `tools/snapshot/kit/execcount.c` alone). Next
  step: the kit runs `loader_proof <products>/ld-linux-x86-64.so.2 <prog>` before each libniji row's execcount, or
  execcount gains a `--loader` check. Snapshot owner's call; needs the kit change.
* startup-pair: static rows only (`startpair.rs`: no dynamic side, nothing to prove).
* plants helpers run tests, not measurements. hot_text_products' page-fault bounds run libniji products through their
  own relay: not changed here.
* The `wl_kits.sh` call site has no self-test (`VALIDATION_UNCOVERED`), so deleting the call would not be caught.

## Plants (brief step 3): 5 of 5 CAUGHT (`handoff/MEASURE-LOADER-PROOF-plants.txt`)
interpreter pointed at the host loader (`interp-host-loader`) and at a /tmp symlink to the host loader
(`interp-symlink-to-host`): refused; restored: proved (the same test, unplanted, green). Plus the build-id compare
skipped, a static program accepted, and bench's proof always Ok.

## Measurements that ran this way on shiki since STARTUP-RELAY-EXEC-SHIKI landed (76f0348ba, 11-24 00:01Z)
Searched: next's handoffs changed since 11-24 that mention shiki; 400 task branches' handoff/ (patchelf,
set-interpreter, PT_INTERP rewrites); shiki `~/logs/*.log` since 11-24.
* **PERF-GAPS-1210** `perf-gaps-1210-counts-2`, `perf-gaps-1210-counts-3` (shiki sh3): the only ones found. Its
  dynamic rows were already marked INVALID by that story. The static part L is unaffected.
* Same method, before the window, valid on its face: LD-START-MAPS, STARTUP-REPROFILE (`kit/meas.sh`) and
  LD-LOOKUP-RETHINK (`kit/meas2.sh`). They rewrite /bin/true in place to `/tmp/Z` or `/tmp/Y/ld-linux-x86-64.so.2`
  (same length, so it fits), which runs libniji's loader as shown above. Not proved per run; a shared /tmp/Z between
  concurrent runs would be a risk. No shiki job since 11-24 ran them.

## Jobs (mei, role s2)
* `measure-loader-proof-gate-3` (aed93147d): direct tier (`loader_proof_test.sh` + the tiers' targets), then
  `cargo test -p xtask` for the bench test, `benchstage::tests` and `every_validation`.
* `measure-loader-proof-plants-3` (aed93147d): `validation/loader_proof.plants`.
* Superseded: `-gate-1` (f82e27b56): red in `benchstage::tests::compare_in_a_staged_tree_finds_its_root_and_benches`.
  A staged bench tree has no `validation/` source, and timing hosts build nothing. Fixed in aed93147d: the tool is
  built with the libniji dynamic program and staged; non-ELF stand-ins are not proved. `-plants-1` (f82e27b56): 5 of 5
  CAUGHT. `-xtask-1`, `-gate-2`, `-plants-2`: killed, ran or queued on a stale tree (sync was BUSY).

## Exact next step
Land. Then the snapshot kit's start-up step adopts `loader_proof` (above).
