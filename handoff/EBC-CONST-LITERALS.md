# EBC-CONST-LITERALS handoff (leg 1 of the run)

Branch `task/ebc-const-literals`, stacked on `task/precheck-waste-checks` (coordinator note on #10478: base on it, put
the literal pattern in its waste.rs lint; Stacks-on: PRECHECK-WASTE-CHECKS). Role keke:~/w/r1; sync with
`--base origin/task/precheck-waste-checks`.

## Done (head 8ccdf736c plus this note)
- `KStr::lit` (const fn, `assert!` only: clippy refuses `panic!`, indexing and arithmetic in the kernel crate) and
  `niji_kernel::kpath!("..")` (appends `\0`, `const { }` block) in crates/kernel/src/path.rs; a `compile_fail`
  doctest on the macro (interior NUL).
- All 21 library sites converted, plus 16 test sites and bench_kernel.rs (`KPathBuf::new(b"/dev/zero")`). The
  `and_then` chains (users.rs, nscache.rs x2), let-else arms (fmtmsg.rs, dispatch.rs) and selftest.rs `if let`
  lost their dead error arm. Unused `KStr` imports removed in 10 files.
- Lint: `literal_sites` in xtask/src/waste.rs, run by `static_check` (step `measure-sites`): refuses a byte-string
  literal handed to `from_nul_terminated`, `from_nul_free_terminated`, `KPathBuf::new`, `KStrBuf::[<N>::]new` under
  crates/; exempt crates/kernel/tests/kernel_types.rs (the constructors' own tests). Unit tests
  `waste::literal_tests`.
- Plants: handoff/EBC-CONST-LITERALS-plants.txt (5).

## Not yet run (exact next steps)
1. `~/bin/jobwait ebc-const-literals-check3` on keke (clippy, measure-sites, literal unit tests, kpath doctest).
   Fix anything red; jobs ebc-const-literals-check and -check2 are SUPERSEDED (clippy: indexing/arithmetic, then
   `panic!`).
2. Gate: `cargo xtask affected --run` (label ebc-const-literals-gate), plants (label ebc-const-literals-plants,
   new dir /dev/shm or /mnt/zram per host CPU).
3. Counts (label ebc-const-literals-counts): `cargo xtask bench --compare --counters` for getloadavg and
   sysconf(_SC_NPROCESSORS_CONF) rows (section 9.1), and the static setlocale start pair if it moves (part L).
4. precheck on the final head, report json, `ops handback-check`.

## Step 2 of the brief: same shape elsewhere (listed, not converted)
- strftime composites re-parse fixed formats at run time: crates/core/src/time/format.rs `%D %F %R %T`
  (`composite(cx, b"%m/%d/%y", ..)`), and strptime's expansions crates/core/src/time/parse.rs:371-374. A
  precompiled plan would need a const format-plan primitive; a separate story if counts show it matters.
- No other run-time KStr/KPathBuf/KStrBuf constructor on a literal in library code; locale-name compares
  (`catalog/mod.rs:18`, `matches!` on byte literals) are already compile-time constants.
