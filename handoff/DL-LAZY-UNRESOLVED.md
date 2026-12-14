# DL-LAZY-UNRESOLVED handoff (libniji#36, D-27.121, D-X.281)

Branch `task/dl-lazy-unresolved`; final code head `0b53f0c8d` (test fix); gate3 ran on `ed1d7ee30`; later commits add only the
decision record D-X.281 and this handoff/report. Role: shiki `sh3` (Haswell-EP).

## Done (leg 1)

- `dlopen(RTLD_LAZY)`: a `JUMP_SLOT` that does not resolve at load is left at its PLT entry (GOT[1] = node,
  GOT[2] = `niji_machine_ld_lazy_bind`), bound at its first call; resolvable slots bound at load as before. Code:
  `crates/ld/src/reloc.rs`, `crates/ld/src/dlopen.rs`, `crates/boundary/src/ld/dlopen/lazy.rs`, `ld/entry.rs`,
  `dlsym.rs`, `csys/src/machine/lazy.S`. Details in D-27.121.

## Done (leg 2)

- Gate on ec32eafb7 was RED: `init_dynamic_startup_only_program_stays_within_its_page_fault_bound`, 53 > exact
  DYN_TRUE_BOUND 52. Merge base 835957df2 read 52 on the same host. A perf page-fault map put the extra fault in
  `niji_ld::symbols::resolve` (ld.so text 0x6f000 -> 0x71b00 after +11 KiB of text): it is never traced because the
  ld.so trace programs had no COPY relocation, while the probe (and most programs) do. Fix at the shared cause
  (D-X.281): `tools/hottext/ldso_trace.sh` trace programs read `stderr` (COPY). Probe now reads 51 (base 52).
  A crtbeginS/crtendS attempt (commit 9cb65d54a) traced nothing new and was reverted in ed1d7ee30.
- Plant `df1-now-ignored` SURVIVED (`-z now` sets DF_BIND_NOW and DF_1_NOW together). The test now edits copies of
  libnow.so keeping one marker each (DF_1_NOW / DF_BIND_NOW / DT_BIND_NOW); all must fail at load. Reference probe:
  each fails at load, the no-marker copy loads. New plants: `df-bind-now-ignored`, `dt-bind-now-ignored`,
  `trace-without-copy` (11 total).


- Still SURVIVED on ed1d7ee30: `-z now` also puts .got.plt in RELRO, so `lazy_writable` refused every copy whatever
  the flags. 0b53f0c8d links libnow.so `-z now -z norelro` and adds a `none` copy that must load lazily (reference
  probe with norelro: same answers). The strengthened test has NOT run yet (no gate on 0b53f0c8d).
- Start-up counts (`dl-lazy-unresolved-counts`, startup-pair vs merge base 835957df2, 5 rounds): startup_instr_c 2096,
  printf 58307, setloc 53758, wctype 54240: +0 each; startup_kinstr_c +222 median (kernel slack, ok; -144 randomised).

## Jobs (shiki)

- `dl-lazy-unresolved-gate3`: GREEN on ed1d7ee30 (17 suites, 1440 passed). Needs a rerun on the final head.
- `dl-lazy-unresolved-counts`: done (above).
- `dl-lazy-unresolved-plants3`: RUNNING in ~/w/sh3 on ed1d7ee30 (11 plants; dir plants-2). Its three marker plants
  (df1/df/dt) run against the old test and are expected to SURVIVE: they are superseded by
- `dl-lazy-unresolved-plants-markers`: RUNNING from /mnt/zram/claude/DL-LAZY-UNRESOLVED/tree2 (git archive of
  0b53f0c8d), the 3 marker plants against the strengthened test.
- Superseded (do not cite): `-gate` (red, ec32eafb7), `-plants` (stopped), `-gate2` (stopped). Diagnosis only:
  `-basefault2` (base 52 + fault map), `-verify`, `-verify2` (head 51, lazy test ok).

## Exact next step (deadline 10:16Z)

1. `ssh shiki ~/bin/jobwait dl-lazy-unresolved-plants-markers dl-lazy-unresolved-plants3`. Every plant of plants3
   except the three marker ones must be CAUGHT (trace-without-copy included); the three must be CAUGHT in -markers.
   A marker survivor: inspect its log under plants-markers/logs.
2. When plants3 has ended: `bash ~/src/liella-ops/tools/sync_role.sh --story DL-LAZY-UNRESOLVED --base origin/next . shiki sh3`,
   then the gate on the final head: `ssh shiki ~/bin/jobrun --script /mnt/zram/claude/DL-LAZY-UNRESOLVED/gate.sh dl-lazy-unresolved-gate4 gate`
   (the `--script` form; the `-- cmd` form ran in the foreground).
3. Update handoff/reports/DL-LAZY-UNRESOLVED.json (head, jobs: gate4, plants3, plants-markers, counts), push, then
   `ops handback-check DL-LAZY-UNRESOLVED --head <sha> --jobs "shiki:dl-lazy-unresolved-gate4, ..."` (it runs precheck).
   If gate4 cannot end by ~09:30Z, push and hand back `PENDING JOBS:`.
