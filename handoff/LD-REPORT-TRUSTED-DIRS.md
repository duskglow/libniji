# LD-REPORT-TRUSTED-DIRS: `ld.so --list-diagnostics` lists every trusted directory

Branch `task/ld-report-trusted-dirs`; code head 0add13273 (handoff commit on top). Role mei:~/w/s4.

## What changed

- Premise confirmed. The `path.system_dirs` closure in `crates/boundary/src/ld/report.rs` returned `true`, and
  `search::trusted_dirs` reads `true` as "stop", so the report listed one directory.
- Reference probe: Ubuntu glibc 2.39, `ld-linux-x86-64.so.2 --list-diagnostics`. It prints
  `path.system_dirs[0x0..0x3]` = `/lib/x86_64-linux-gnu/`, `/usr/lib/x86_64-linux-gnu/`, `/lib/`, `/usr/lib/`.
  That is the order of `Arch::SYSTEM_DIRS`, each with a trailing `/`. libniji's line form already matched; only
  the early stop differed.
- Shared cause, fixed systemically. `search.rs` had two directory visitors with opposite `bool` conventions:
  - `dirs` stopped on `false`;
  - `trusted_dirs` stopped on `true`.

  Both now take `FnMut(&[u8]) -> ControlFlow<()>` and return `()`. Neither caller used the old result. Callers
  converted, behaviour unchanged except the report:
  - `link.rs`, `trusted_search`: breaks when the open succeeds;
  - `dladdr.rs`, `RTLD_DI_SERINFO`: counts, then fills, breaking when out of room;
  - `search_cache.rs` tests.

  `search`/`in_dir` keep their `try_open -> bool` ("found") predicates, which read naturally.
- Test: `ldso_program_inhibit_rpath_hwcaps_and_lists` (`crates/ld/tests/ldso_program_options.rs`) now checks the
  exact `path.system_dirs` lines. The expected list is `Native::SYSTEM_DIRS` with the prefix `/` (asserted to be
  more than one directory), or the own library directory under another prefix. It is built independently of the
  visitor under test.
- Plant `report-early-stop` (Continue -> Break in the report): CAUGHT, failing with 1 line against 4
  (`handoff/LD-REPORT-TRUSTED-DIRS-plants.txt`).
- Release note fragment `docs/release-notes.d/LD-REPORT-TRUSTED-DIRS.md`.

## Decisions in force

- No differences row: the output now matches the reference's directories and form. The existing
  `--list-diagnostics` row (key list) is still accurate.

## Open questions

None.

## Not to redo

- The probe (above).
- The convention survey: the `dladdr.rs` `find`/`chain_find` predicates are "found" predicates, not visitors;
  leave them.

## Next step

None: land after the gate.
