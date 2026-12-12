# LIBC-SO-STATICS-DIRECT-2: the release GOT-data check types targets from libc.so.6's own symbol table

Branch `task/libc-so-statics-direct-2` (stacked on `task/libc-so-statics-direct`, not landed; the first leg's record:
`handoff/LIBC-SO-STATICS-DIRECT.md`). Host mei, role s1. Scope: the two blocking findings of review
CR-LIBC-SO-STATICS-DIRECT-R1, nothing else. Code head a22dc3cba; jobs on it: `libc-so-statics-direct-2-gate2` (direct
gate), `-plants2` (8 of 8 caught), `-relcheck2` (`NIJI_FULL_PROFILE=1 cargo xtask so`, the check on a release build).
Superseded: `-gate`, `-plants` (head 3f5a99a59, green), `-relcheck` (3f5a99a59, failed: the finding below).

## Done

- `xtask/src/gotdata.rs` (D-X.244) reads `readelf -sW` of the linked `libc.so.6` once: `.dynsym` gives the exported
  names, `.symtab` the type of every link input's symbols (archive, unwinder, compat-alias, owner, tag and anchor
  objects, libgcc) and the linker's. A name is a function only when every definition of it is FUNC or IFUNC; a
  library without `.symtab` fails (the release `libc.so.6` checked by `cargo xtask so` keeps it). Before, types
  came from `libc-so-input.a` alone, so a side object's function was reported as data.
- The `.symtab` does not hold definitions the link dropped as unused (`--gc-sections`): the first release build of
  this leg (`-relcheck`, head 3f5a99a59) failed on 99 GOT loads of 22 `compiler_builtins` functions so dropped
  (flag #11326, info). Such a name takes the type of its archive definition; a name defined in neither (weak
  `_init`) stays data. Not chosen: skipping absent names, which a link that drops local symbols would pass unseen.
- Release check on the final head (`-relcheck2`): 0 Rust statics; 345 exported-data and 138 named loads kept (34
  names, exactly `ALLOWED`); 7123 GOT calls and 99 dropped-function loads skipped (probe of the same rule).
- `niji_machine_unwind_force` and `niji_machine_unwind_get_cfa` removed from `ALLOWED` (they are FUNC in the
  release library's `.symtab`). The commit message corrects be1baf72b's "renamed" claim (history not rewritten).
- `ALLOWED`'s doc comment and group reasons say why each entry is kept: the image bounds (`__ehdr_start`, `_end`)
  and the weak references to what a static link defines (array bounds, `_init`, `_fini`, IRELATIVE bounds,
  `niji_eh_frame_start`) are separate groups.
- The review's notes taken too (cheap): `&str` fields and the type field tested before anything is kept; a test
  that no `ALLOWED` name is Rust-mangled; the first leg's handoff opening line corrected.
- Tests (in `gotdata.rs`, extended): a function defined outside the archive passes unlisted; one the link dropped
  is typed from the archive; a dropped Rust static is still data; a name with a data and a function definition is
  data; a stripped library fails; no `ALLOWED` name starts with `_R`.
- Plants: `handoff/LIBC-SO-STATICS-DIRECT-2-plants.txt` (the first leg's 3 plus 5 for the new behaviour).

## Decisions in force

D-X.244 (updated rule text and test list). Release-only check (fast products cannot pass it; see the first leg).

## Open questions

None. Review note kept as accepted: the check runs on release builds only, so a story's direct gate never runs it.

## Next step

None.
