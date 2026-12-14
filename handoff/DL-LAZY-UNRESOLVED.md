# DL-LAZY-UNRESOLVED handoff (libniji#36, D-27.121)

Branch `task/dl-lazy-unresolved`, head: see `git log -1` (pushed; the plants and gate jobs below ran on
`ec32eafb7`, the handoff commit only adds this file). Role: the Haswell build host, role `sh3`.

## Done

- `dlopen(RTLD_LAZY)` (also `RTLD_LAZY|RTLD_NOW`, the reference binds it lazily; probed): a `JUMP_SLOT` that
  does not resolve at load is left at its PLT entry; GOT[1] = node address, GOT[2] = `niji_machine_ld_lazy_bind`.
  Not with `RTLD_DEEPBIND`, non-empty `LD_BIND_NOW`, `DT_BIND_NOW`/`DF_BIND_NOW`/`DF_1_NOW`; slot must be
  8-aligned, writable, outside `PT_GNU_RELRO` (GOT[1..2] are inside RELRO by design and written before it).
  Resolvable slots: bound at load exactly as before. Code: `crates/ld/src/reloc.rs` (`unresolved_slot`,
  `lazy_or`, `one_or_lazy`, `binds_lazily`, `lazy_slot`, `Image::lazy_words`), `crates/ld/src/dlopen.rs`
  (`Mode::lazy`, constants), `crates/boundary/src/ld/dlopen/lazy.rs` (flag, `lazy_words`, resolver, `add_bind`),
  `ld/entry.rs` (the exported `niji_ld_lazy_resolve` shim: `export` unsafe category lives there),
  `dlsym.rs` (`caller_scope` shared with `RTLD_DEFAULT`), `csys/src/machine/lazy.S` (endbr64, XSAVE of
  components 0-2,5-7 sized by CPUID 0xD; FXSAVE without OSXSAVE; ends in `jmp *%r11`).
- Reference probes (scratch only): texts and statuses match for unversioned/versioned missing calls
  (`<argv0>: symbol lookup error: <obj>: undefined symbol: <name>[, version V]`, 127), `-z ibtplt`, `RTLD_NOW`,
  `-z now`, `LD_BIND_NOW=1` and empty.
- Test `crates/ld/tests/dlopen.rs::s27_1_c_1_2_rtld_lazy_binds_missing_functions_when_first_called`: green on the
  role host (repro, later RTLD_GLOBAL definer, xmm/ymm args through IFUNC resolvers that vzeroall, 8 racing
  threads, dlclose keeps the definer, ibtplt object, RTLD_NOW / -z now / LD_BIND_NOW fail at load, 127 text).
- Plants: `handoff/DL-LAZY-UNRESOLVED-plants.txt` (8).

## Jobs started (wait for them: `ssh <role host> ~/bin/jobwait dl-lazy-unresolved-gate dl-lazy-unresolved-plants`)

- `dl-lazy-unresolved-gate` (direct tier), `dl-lazy-unresolved-plants` (dir /mnt/zram/claude/DL-LAZY-UNRESOLVED/plants-1).
- SUPERSEDED: `DL-LAZY-UNRESOLVED-gate`, `DL-LAZY-UNRESOLVED-plants` (refused by jobrun: upper-case labels; never ran).

## Exact next steps

1. jobwait both; fix any red (a surviving plant: strengthen the test, not the plant).
2. Brief item 6: start-up rows vs origin/next must be <= 0 (deterministic counts; docs/benchmarks.md names
   the start-up rows). The hot relocation loop changed only on its error path (`lazy_or`, `one_or_lazy`
   inline); expect 0. Run as a `counts` job, name it in JOBS.
3. `cargo xtask precheck --jobs <labels> --head <sha>` on the role; last run was RED only on clippy, now fixed
   (unverified). Remaining health notes (not in the RED list): `dlopen.rs` huge_files +2-3 code lines (`mod lazy`,
   `during_load`/`after_load` around `load_set`), check `cargo xtask health --base origin/next`.
4. Report json + `ops handback-check`.

## Hand-back content to carry

- Other targets: the loader's `Native` arch is x86_64 only (aarch64 is a toolchain target, the loader is not
  ported, A-12), so no other target changes; `lazy_words` returns None when the entry address is 0.
- Signal safety: as `dlsym` (CALL+STATE, not async-signal-safe). `.got.plt` slots stay writable (outside
  RELRO, checked at load and at the call); nothing else becomes writable.
- INFORMATIONAL: start-time objects still bind eagerly (a program's own unresolved function still fails at start);
  re-opening a lazily loaded object with `RTLD_NOW` does not bind its pending slots; `RTLD_DEEPBIND` loads keep
  today's failure; an IFUNC resolver in pass 2 that calls a lazy slot re-enters the loader as `dlsym` would.
- Not probed: whether the reference runs atexit handlers / flushes stdio on the 127 exit (libniji: exit_group).
