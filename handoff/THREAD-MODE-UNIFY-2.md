# THREAD-MODE-UNIFY-2: no library lock a gone thread held survives in a fork child

Branch `task/thread-mode-unify-2`, code head b4da61723 (on `task/thread-mode-unify` e17d2e419). Applies review CR-THREAD-MODE-UNIFY-R1
blocking 1-3 under the coordinator's ruling (the child of a threaded parent stays `Shared`; the child frees the locks).
Earlier run's record: handoff/THREAD-MODE-UNIFY.md (the migration itself; not redone).

## What changed

- `fork::free_gone_holders` (fork.rs): the registry. Called first in `child_reset` (so for `fork` and `_Fork`) when
  the mode is `Shared`; an `Alone` parent has no other holder, and the walk then reads no lock page (fork-child
  page faults unchanged). It resets 20 `RawMutex` and 4 `SpinLock` statics, 19 struct statics holding a lock
  (new `reset_lock` on `Cursor`, `Registry`, `UtmpDb`, `Switch`, `HostConf`, `NetgroupCursor`, `Global`), then
  `dirtree::after_fork_child`.
- `dirtree::after_fork_child`: frees `POOL`; walks every `DIR` slot ever made (new `all` link, `DIR_ALL`, pushed at
  slot creation only) and retires one whose lock is held (magic 0: refused like a bad handle, its half-updated
  state never read; the lock is not reset, so a self-holder's unlock stays sound).
- `SpinLock::reset`/`is_locked` (legacy lock.rs). Lock statics made `pub(crate)`/`pub` for the registry.
- `fork-locks` static check (xtask/src/forkalloc.rs, in `cargo xtask static` and as `cargo xtask fork-locks`): every
  `static` of a lock type (`RawMutex`, `SpinLock`, or a struct with such a field) under crates/*/src is named
  `module::NAME` in fork.rs (registry, child reset, or `fork`'s sweep) or reset (`NAME.reset...`) in its own
  file, and `child_reset` calls the registry. Unit test `a_lock_without_a_fork_child_reset_is_red`.
- Test `fork::tests::a_child_never_waits_for_a_lock_a_gone_thread_held` (boundary lib): a thread holds `POOL`, a
  `DIR`'s lock and `thread::LIST`; a `_Fork` child, then (list released, since `fork` takes it) a `fork` child,
  check each lock free before taking it (the hang guard: a held lock is an exit code, never a wait), retire the
  held `DIR`, run `serialized` and `closedir`.
- D-22.38 rewritten where it claimed "same results": it states what is freed, how, what is not, and the limits.

## Every process-wide lock found (fork-locks: 57)

Registry (`free_gone_holders`): fork ATFORK_LOCK, thread LIST, thread RECYCLE, setxid SERIAL, process ENV_LOCK, heap
RESERVE_LOCK, stdio SLOTS, locale PERM_LOCK, pthread SCHED, sync NAMED_LOCK, users PASS_LOCK, terminal TTY_LOCK,
netdb NETGR_LOCK, report LAST_LOCK, fmtmsg LOCK; legacy global_locale LOCK, time_compat LOCK, intl LOCK, accounting
PWD_LOCK_GUARD and SHELL_LOCK; SpinLocks options LOCK, legacy prng_global LOCK, regex_compat LOCK;
struct statics: legacy cursors PW/GR/SP/SG/HOST/NET/SERV/PROTO/RPC/ALIAS/TTY/FS_CURSOR, netdb HT_CURSOR, process
EXIT_HANDLERS and QUICK_HANDLERS, accounting UTMP_DB, nss SWITCH/HOST_CONF/NETGROUP_CURSOR, log_compat GLOBAL.
Own subsystem reset (unchanged, unconditional): spawn SHELL_LOCK and POPEN_LOCK, timer LOCK, gai_async LOCK, context
LOCK, stacks LOCK, mqueue LOCK, aio LOCK, legacy stdio_compat LIST, nscache NSCACHE (child_reset); dirtree POOL (new
`dirtree::after_fork_child`); legacy printf_registry LOCK (own `after_fork_child`, from the registry through
`stdio::free_gone_holders` -> `printf::free_gone_holders`, so fork.rs does not name the registry). `fork`'s sweep only: heap HEAP and DEBUG (held after `_Fork` if a gone thread held them).
Outside the check (not `static` lock types): stream locks (stdio reset, owner-checked), dlopen CALL/STATE (own
`reset_in_child`), `DIR` slot locks (retired as above), `FTS` slot locks (kept: `with_fts` holds one across the
program's comparison function, which may fork).

## What holds (also in D-22.38)

A freed lock's data are as the gone thread left them (whole for `fork`'s sweep, possibly half-updated otherwise; a
child using them is outside POSIX's async-signal-safe rule). The resets assume the forking thread holds none of
them; a `_Fork` from a signal handler that interrupted a holder breaks that (as for the existing subsystem resets).

## Not done / open

- Review notes (non-blocking, "nothing else"): the 17 re-spelled `matches!(now(), Alone)` sites, the name-based
  `__libc_single_threaded` scan, `leave_lock_alone`'s comment, `start()`'s doc, the s18_fork comment wording.
- The heap's locks after `_Fork` (a hang only if a gone thread held one; freeing them could expose a half-updated heap).

## Jobs (mei, role s4), on b4da61723 (code head; later commits touch handoff/ only)

- `thread-mode-unify-2-gate-2` (direct tier): GREEN: 233 of 326 targets, 136 of 167 conformance programs; 25 suites,
  11334 passed, 0 failed; conformance 136 passed; 5 WARN lines at the edge (under 1% headroom), not failures.
- `thread-mode-unify-2-plants-2`: 6 of 6 CAUGHT (handoff/THREAD-MODE-UNIFY-2-plants.txt, results appended).
- Precheck on b4da61723: GREEN (37 checks). `affected::tests::printf_change...` passes; `cargo xtask fork-locks`
  ok (57 files); clippy clean.
- Superseded: `thread-mode-unify-2-gate` (red: the printf selection test, fixed in b4da61723),
  `thread-mode-unify-2-plants` (6/6 on 3df77f082, older head); first upper-case labels (refused by jobrun).

## The printf selection fix (b4da61723)

The cause: fork.rs naming `niji_legacy::printf_registry::LOCK` made fork a first-hop user of the registry, and the wide
walk then followed fork's helper users into s18. The fix: `printf_registry::after_fork_child` (own-file `LOCK.reset()`),
called by `boundary::printf::free_gone_holders`, called by `stdio::free_gone_holders`, which `fork::free_gone_holders`
calls (Shared child only, as before). The walk stops at stdio (second helper hop), so fork is not reached. The
narrowing test is unchanged. INFORMATIONAL: fork.rs now names about 40 modules for their locks, so a change in one of
them selects fork's users too (wider direct/wide selections); not measured.

## Exact next step

None for this story: hand back COMPLETE. Open (not in scope, "nothing else"): the review's non-blocking notes and
the heap's locks after `_Fork` listed above.
