# EBC-CONST-LITERALS handoff (leg 2 of run 1: done)

Branch `task/ebc-const-literals`, stacked on `task/precheck-waste-checks` (coordinator note on #10478: base on it, put
the literal pattern in its waste.rs lint; Stacks-on: PRECHECK-WASTE-CHECKS). Role r1 on keke; sync with
`--base origin/task/precheck-waste-checks`.

## What the branch does (code head 8ccdf736c; later commits are handoff only)
- `KStr::lit` (const fn, `assert!` only: clippy refuses `panic!`, indexing and arithmetic in the kernel crate) and
  `niji_kernel::kpath!("..")` (appends `\0`, `const { }` block) in crates/kernel/src/path.rs; a `compile_fail`
  doctest on the macro (interior NUL).
- All 21 library sites converted, plus 16 test sites and bench_kernel.rs. The `and_then` chains (users.rs,
  nscache.rs x2), let-else arms (fmtmsg.rs, dispatch.rs) and selftest.rs `if let` lost their dead error arm.
- Lint: `literal_sites` in xtask/src/waste.rs (static step `measure-sites`): refuses a byte-string literal handed to
  `from_nul_terminated`, `from_nul_free_terminated`, `KPathBuf::new`, `KStrBuf::[<N>::]new` under crates/; exempt
  crates/kernel/tests/kernel_types.rs (the constructors' own tests).

## Evidence (keke, AMD EPYC 7551)
- check3 (clippy, measure-sites, literal unit tests, kpath doctest): rc 0.
- Gate ebc-const-literals-gate: 30 suites ok, 12561 passed, 0 failed; conformance 107/107.
- Plants ebc-const-literals-plants-2: 5 plants (handoff/EBC-CONST-LITERALS-plants.txt; results in the job log and its results.txt).
  plants-1 had revert-site WARN-NO-MSG only because `msg:` used `\d` (grep -E has none); fixed in 7f3c575b9.
- Counts ebc-const-literals-counts (job script counts.sh in the story job directory: base = role tree with the change reversed,
  head = role tree, both NIJI_FULL_PROFILE; count.c from handoff/efficient-by-construction/proto; 3 interleaved runs,
  spread 0.0):
  - getloadavg_p4 772 -> 772 (reference 72); nprocs_conf_p4 (`sysconf(_SC_NPROCESSORS_CONF)`) 9108 -> 9066 (-42;
    reference 476). 9.1 had 4946 -> 4904 on another host (not measured why the base differs); the delta is the same.
  - Static setlocale start rows (part L): startup_instr_setloc 55488 -> 55416, startup_instr_printf 60155 -> 60082,
    startup_instr_wctype 55968 -> 55896 (-72 each).
  - cbench_startup + cbench_locale counted, head run rc 0 (no limited row over). Rises: startup_kinstr_c +2395
    (includes kernel mode; head spread 9%, glibc side moved -4442 in the same run; no limit row), newlocale_free
    +23.5 of 12237 (within its 7% spread; no changed code on that path).

## Step 2 of the brief: same shape elsewhere (listed, not converted)
- strftime composites re-parse fixed formats at run time: crates/core/src/time/format.rs `%D %F %R %T`
  (`composite(cx, b"%m/%d/%y", ..)`), and strptime's expansions crates/core/src/time/parse.rs:371-374. A
  precompiled plan needs a const format-plan primitive; a separate story if counts show it matters.
- No other run-time KStr/KPathBuf/KStrBuf constructor on a literal in library code; locale-name compares
  (`catalog/mod.rs:18`, `matches!` on byte literals) are already compile-time constants.

## Open
- getloadavg stays 10.7x the reference: the literal was not its cost (open + read + parse of /proc/loadavg). A
  separate story if wanted.
- Lands after PRECHECK-WASTE-CHECKS (stacked).

## Next step
None for this story: hand-back done. Do not redo the gate, plants or counts.
