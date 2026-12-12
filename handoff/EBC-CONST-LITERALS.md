# EBC-CONST-LITERALS handoff (run 3, EBC-CONST-LITERALS-3: review round 2 fixed)

Branch `task/ebc-const-literals-3` (continues `task/ebc-const-literals-2` and `task/ebc-const-literals`). Its base
PRECHECK-WASTE-CHECKS has landed on next, so role n1 on keke syncs with `--base origin/next`.

## What the branch does
- `KStr::lit` (const fn, `assert!` only) and `niji_kernel::kpath!("..")` (appends `\0`, `const { }` block) in
  crates/kernel/src/path.rs; a `compile_fail` doctest (interior NUL) beside a passing doctest that differs only by
  the NUL.
- Run 1: all 21 inline literal sites converted (plus 16 test sites and bench_kernel.rs), dead error arms removed.
- Run 2: the named constants `PATH_LOG`, `PATH_CONSOLE` (core/src/log.rs), `PTMX` (core/src/term.rs), `FSTAB`
  (boundary/src/mntent.rs) are `KStr<'static>` from `kpath!`; `Channels::system` is an infallible `const fn`.
- Run 3 (review CR-EBC-CONST-LITERALS-2-R2, blocking 1, coordinator ruling #10788):
  - boundary/src/spawn.rs: the private `kstr(&'static [u8])` wrapper (with its process-fatal arm) is deleted;
    `SH` is a `kpath!` KStr (`SH.with_nul()` where argv needs the address); `kpath!("")` (fexecve),
    `kpath!("/dev/null")` (twice), `kpath!("/")`.
  - core/src/fs/cwd.rs: `kpath!(".")` (twice) and `kpath!("..")` (once per level in the walk up); its `kstr`
    stays only for run-time names (`kstr(&z)`, `kstr(d.name_z(&e))`).
  - Found by the extended lint: ld/src/ldconfig/sysfs.rs `stat_fd` built `kpath(b"")` (a `KPathBuf` copy plus
    error arm, per call) for `AT_EMPTY_PATH`, now `kpath!("")`; core/tests/exec_search_candidates.rs `run` takes a
    `KStr` and its callers pass `kpath!` names.
- Lint `literal_sites` (xtask/src/waste.rs, static step `measure-sites`) refuses: a byte-string literal or a
  constant (last path segment UPPER_CASE) handed to `from_nul_terminated`, `from_nul_free_terminated`,
  `KPathBuf::new`, `KStrBuf[::<N>]::new`, also wrapped after `(`; a `KStr::lit` call outside a `const { }` block
  or a `const`/`static` item (anywhere but path.rs); and now wrappers: any `fn` in the same file whose body hands
  one of its parameters, as the whole argument, to one of those constructors is a wrapper, and a call of it on a
  literal or constant is refused; a wrapper with a `&'static` parameter is refused at its definition (only data
  fixed when built reaches it). Limit: wrappers are found per file (private helpers); a wrapper in another file
  is not followed.

## Same shape, listed, not converted
- `&[u8]` constants handed to APIs that scan them inside, out of the lint's sight because the API is in another
  file: `Cursor::restart/next/open` (legacy/src/cursors.rs, `from_nul_terminated(file)` on first open; callers
  pass TTYS, `FSTAB.with_nul()` (mntent turns its KStr back into bytes for this), nss paths); the `&[u8]` path
  constants in legacy/src/accounting.rs (UTMP, WTMP, PWD_LOCK, SHELLS, TTYS, LOGINUID), nss_files.rs (PASSWD,
  GROUP, SHADOW, GSHADOW, ETHERS), sys_compat.rs HOSTID_FILE, resolv_compat.rs PATH_RESCONF, ld/src/exec_list.rs
  VENDOR_DIR/ADMIN_DIR, core/src/time.rs LOCALTIME. The fix is those APIs taking `KStr<'_>` (constants become
  `kpath!`); test fixtures pass run-time paths through the same parameters, so it is a wider change. Cost per
  call not measured; the cursor scans once per open. Follow-up story if wanted.
- accounting.rs:214 `KPathBuf::new(UTMP.strip_suffix(b"\0")..)` copies a constant into an owned buffer (the
  argument is a method call, which the constant rule does not match).
- strftime composites and strptime expansions re-parse fixed formats at run time (time/format.rs,
  time/parse.rs): needs a const format-plan primitive.

## Review notes not acted on
- `KStr::lit` stays a public ordinary function (the exported macro must reach it); the lint refuses a run-time call.
- `built_arg` treats any UPPER_CASE name (length > 1) as a constant; a const generic such as `LEN` would be
  refused. None in the tree; the escape is a `LITERAL_CTOR_EXEMPT` file entry.
- A `const { KStr::lit(..) }` split across lines is still reported (none in the tree; `kpath!` is the form).

## Evidence (keke, run 3)
- Inherited head d2cfbde60: clippy rc 0, static rc 0; run 2's gate-2 and plants-3 ended rc 0 (4/4 caught).
- Code head 9e885c704: clippy and static rc 0; gate ebc-const-literals-3-gate rc 0 (affected: ok; the same two
  hot_text_products page-fault bounds at 0% headroom, WARN only); plants ebc-const-literals-3-plants 4/4 CAUGHT,
  results in
  handoff/EBC-CONST-LITERALS-3-plants.txt. Later commits touch handoff/ only.
- Counts: not re-measured; the run-3 sites are on system/popen/posix_spawn shell paths, fexecve, daemon,
  getcwd's long-path walk and ldconfig, none a counted row. Run 1's counts (nprocs_conf -42, static setlocale
  start -72) stand.

## Next step
None beyond the pending jobs named in the hand-back. Do not redo run-1 counts.
