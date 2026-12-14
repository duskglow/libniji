# DL-LAZY-UNRESOLVED handoff (libniji#36, D-27.121, D-X.281)

Branch `task/dl-lazy-unresolved`; code head `ed1d7ee30` (gate and plants ran on it); later commits add only the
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

## Jobs (shiki): `dl-lazy-unresolved-gate3`, `dl-lazy-unresolved-plants3`, `dl-lazy-unresolved-counts`

Superseded (do not cite): `-gate` (red, ec32eafb7), `-plants` (stopped), `-gate2` (stopped, foreground form).
Diagnosis: `-basefault2` (base 52 + map), `-verify`, `-verify2` (head 51, lazy test ok).

## Open / informational

- DYN_TRUE_BOUND could ratchet to 51 (fast), measured on Haswell-EP only; left at 52.
- Start-time objects still bind eagerly; re-opening with RTLD_NOW does not bind pending slots; RTLD_DEEPBIND keeps
  today's failure; not probed whether the reference runs atexit handlers on the 127 exit (libniji: exit_group).
- Other targets: the loader's Native arch is x86_64 only (aarch64 toolchain target, loader not ported, A-12).

## Exact next step

jobwait the three jobs; fix any red; `cargo xtask precheck --jobs <labels> --head <sha>` on the role; report json;
`ops handback-check`.
