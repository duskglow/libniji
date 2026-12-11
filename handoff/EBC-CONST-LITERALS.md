# EBC-CONST-LITERALS handoff (run 2, EBC-CONST-LITERALS-2: review round 1 fixed)

Branch `task/ebc-const-literals-2` (continues `task/ebc-const-literals`), stacked on `task/precheck-waste-checks`
(coordinator note on #10478: the literal pattern lives in its waste.rs lint; Stacks-on: PRECHECK-WASTE-CHECKS). Role n3
on keke; sync with `--base origin/task/precheck-waste-checks`.

## What the branch does
- `KStr::lit` (const fn, `assert!` only) and `niji_kernel::kpath!("..")` (appends `\0`, `const { }` block) in
  crates/kernel/src/path.rs; a `compile_fail` doctest (interior NUL) beside a passing doctest that differs only by
  the NUL, so a renamed or moved macro fails the passing one instead of satisfying the `compile_fail` one.
- Run 1: all 21 inline literal sites converted (plus 16 test sites and bench_kernel.rs), dead error arms removed.
- Run 2 (review CR-EBC-CONST-LITERALS-R1, blocking 1): the six named-constant sites are converted too. `PATH_LOG`,
  `PATH_CONSOLE` (core/src/log.rs), `PTMX` (core/src/term.rs) and `FSTAB` (boundary/src/mntent.rs) are now
  `KStr<'static>` from `kpath!`; `Channels::system` is an infallible `const fn`; mntent passes `FSTAB.with_nul()` to
  the `&[u8]` cursor API.
- Lint `literal_sites` (xtask/src/waste.rs, static step `measure-sites`) refuses a byte-string literal (`b".."`,
  `br".."`, `&b".."[..]`) or a constant (last path segment UPPER_CASE, length > 1, followed by `)`, `,` or `[`)
  handed to `from_nul_terminated`, `from_nul_free_terminated`, `KPathBuf::new`, `KStrBuf[::<N>]::new`, also when
  the call is wrapped after its `(` (`call_text` joins the next line); and a `KStr::lit(` call outside a
  `const { }` block anywhere but path.rs. The sentinel in `LITERAL_CTORS` and the project ids in comments are gone.

## Same shape, listed, not converted (correcting run 1's "no other site" claim)
- A path constant passed as `&[u8]` to an API that scans it inside: `Cursor::restart/next/open`
  (legacy/src/cursors.rs:122, `KStr::from_nul_terminated(file)` on first open; callers FSTAB, TTYS, nss paths), and
  the `&[u8]` path constants in legacy/src/accounting.rs (UTMP, WTMP, PWD_LOCK, SHELLS, TTYS, LOGINUID),
  nss_files.rs (PASSWD, GROUP, SHADOW, GSHADOW, ETHERS), sys_compat.rs HOSTID_FILE, resolv_compat.rs PATH_RESCONF,
  ld/src/exec_list.rs VENDOR_DIR/ADMIN_DIR, core/src/time.rs LOCALTIME, boundary spawn.rs SH. The lint cannot see
  these (the scan is behind a `&[u8]` parameter); the systemic fix is those APIs taking `KStr<'_>`, a wider change
  (test fixtures pass run-time paths through the same parameters). Cost per call not measured; the cursor scans
  only when it opens the file. A follow-up story if wanted.
- accounting.rs:214 `KPathBuf::new(UTMP.strip_suffix(b"\0")..)` copies a constant into an owned buffer (the
  lint's constant rule does not match: the argument is a method call).
- strftime composites and strptime expansions re-parse fixed formats at run time (time/format.rs,
  time/parse.rs:371-374): needs a const format-plan primitive.

## Review notes not acted on
- `KStr::lit` stays a public ordinary function (the exported macro must reach it); the lint now refuses a run-time
  call instead.

## Evidence (keke, run 2)
- Inherited head fd102685a: clippy and static green before any change.
- Head 3315d65a6: clippy rc 0, static rc 0 (measure-sites: no literal or constant reaches a run-time constructor),
  waste::literal_tests 4 passed. Gate ebc-const-literals-2-gate on it: rc 0 (affected: ok; two hot_text_products
  page-fault bounds at 0% headroom, WARN only, no start-up code changed).
- Plants: ebc-const-literals-2-plants (3 caught, 2 WARN-NO-MSG: mutants did not build) and -plants-2 (4 caught,
  doctest-cause SURVIVED: stable rustdoc does not check a `compile_fail` error code) are superseded. The E0080 tag and
  that plant were dropped for the passing twin doctest (b4e7ad665).
- Final head b4e7ad665 (code differs from 3315d65a6 only in the path.rs doctest): gate ebc-const-literals-2-gate-2 and
  plants ebc-const-literals-2-plants-3 (4 plants in handoff/EBC-CONST-LITERALS-2-plants.txt), started 07:27Z,
  pending at hand-back.
- Counts: not re-measured; the six sites are on openlog/syslog, posix_openpt/openpty and setfsent/getfsspec paths,
  none a counted row. Run 1's counts (nprocs_conf -42, static setlocale start -72) stand.

## Next step
None beyond the pending gate-2 and plants-3 (dispatcher verifies). Do not redo run-1 counts.
