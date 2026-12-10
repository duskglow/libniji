# SELECT-LD-EXEC-STACK: loader source changes select niji-ld's exec_stack test (backlog #77)

Branch `task/select-ld-exec-stack`, from `origin/next` ff1a0bf92. Result: **premise gone**; no code change.

## Evidence (keke:~/w/n4, synced from ff1a0bf92 plus this branch's handoff files)

- `cargo xtask affected --list --files crates/boundary/src/ld/exec_stack.rs` (DIRECT tier) selects
  `test: niji-ld::exec_stack [crates/boundary/src/ld/exec_stack.rs: compiled only into ld.so, which the test runs
  from the products]`, the other 26 niji-ld targets that run the built ld.so, and the `niji-boundary+ld` unit-test set.
- The same for every one of the 18 files `crates/boundary/src/ld/*.rs`, `crates/boundary/src/ld/dlopen/*.rs` and
  `crates/boundary/src/ld.rs`: each selects the same 27 niji-ld targets.
- The fix that closed it is on next: 8bbc0a1bb (2026-12-08, AFFECTED-SELECTION-FOLLOWUPS), "Select support-file and
  ld.so changes by what targets compile and run". It is the reader rule the brief asks for, not a hand list: a module
  in `repo.image.ldso` (boundary modules compiled only into ld.so, read from the `ld` feature gates) selects every
  niji-ld target whose text names the products (`t.products`, `names_products`) (`xtask/src/affected.rs`, the
  `LDSO_TEST_CRATE` loop in the source-file arm). Its test is `a_loader_change_does_not_select_the_math_suites`, which
  asserts that `ld/exec_stack.rs`, `ld/entry.rs` and `arch/mod.rs` select every niji-ld products target in both tiers.

## Plants (handoff/SELECT-LD-EXEC-STACK-plants.txt, job select-ld-exec-stack-plants)

- `listed-bypass`: accept an executable-stack object that neither the tunable nor the allowlist accepts.
- `tunable-ignored`: the COMPAT-19 tunable no longer accepts.
- `ldso-selection-revert`: turn off the ld.so selection rule above; the affected unit test must fail.

Result: 3 CAUGHT, 0 SURVIVED (rc 0, 32 min). The gate `select-ld-exec-stack-gate` (`cargo xtask affected --run`)
passed with rc 0. The two exec_stack plants failed inside `niji-ld::exec_stack` (for example `exec_stack_program`
and `exec_stack_dependency` panicked). The tool still printed "caught by no test the log names" for them, because it
does not attribute the failure from `cargo xtask affected --run --only` output (`FAILED: niji-ld::exec_stack <test>`
lines). That is a cosmetic gap in the tool, INFORMATIONAL.

## Step 3: niji-ld targets an ld/ change does not select (8 of 35), with the reason

`cache_write`, `dlopen_rules`, `elf_readelf_parity`, `elf_reader`, `elf_tables`, `ldconfig`, `symbols`,
`unique_table`. Each tests niji-ld library code (`niji_ld::{cache, dlopen, elf, ldconfig, symbols, reloc}`) in
process, or compares that code with the system's tools (`readelf`, `cc`, the reference `/sbin/ldconfig` and loader).
None runs a product built from boundary's `ld` module, and niji-ld is a dependency of boundary, not a dependent. So
a change under `crates/boundary/src/ld/` cannot change their result. Not selecting them is correct.

INFORMATIONAL: the `ldconfig` and `localedef` products also compile boundary's `ld` (features `ldconfig = ["ld"]`,
`localedef = ["ldconfig", ...]`; `ldconfig.rs` uses `crate::ld::{c_string, exit, stack_word, write_all}`). I found no
test target that runs either built binary. `crates/locale/tests/prog.rs` and `crates/ld/tests/ldconfig.rs` drive the
library engines in process, and `locale_data.rs`, `reload.rs` and `cache_write.rs` use the system's tools. So an ld/
change misses no such test, but nothing tests those two binaries' use of the shared ld helpers end to end. That is a
coverage gap, not a selection gap.

## Next step

None for this story. Do not redo the selection fix.
