# STATIC-DATA-BIN-ROOM-2: the fork child reads only the state of what the parent used

**Branch** `task/static-data-bin-room-2` (STATIC-DATA-BIN-ROOM's code eb1fe5832 + record b8f6b27b2 + its notes, unchanged
here). Build role keke:~/w/n4, synced with `--base origin/next` (the parent story has not landed: the gate must cover
its change too; a sync with `--base origin/task/static-data-bin-room` gives an empty affected set, job
`static-data-bin-room-2-gate` ran 0 tests: superseded).

## Proven so far

* Inherited head ddc39b6bb (the parent's code), keke: `cargo xtask static` and `cargo xtask clippy` clean; gate
  `static-data-bin-room-2-gate2` (`affected --run`, base origin/next) **green**: 23 suites, 11,650 passed, 0 failed
  (s17_users_symbols / s17_setxid included: the parent's red was kanon's user-namespace fault, #10685). It took 91 min.

## Rulings in force

* #10690 (fork tier to the head of the Rust member's `.bss`) is **withdrawn** (#10721, challenge accepted). Why it
  fails, measured on ddc39b6bb fast (keke, job `static-data-bin-room-2-so0`): the fast libc.a holds the Rust code as
  many codegen-unit members (`*.rcgu.o`), so "head of the member's `.bss`" spreads the tier over all of `.bss`; and
  `FORK_BOUND` (hot_text_bounds.tsv, exactly 5 child faults at every data pad) keeps the tier on the last start-up
  page, so the threshold only moves (`.data1` 0xa08000-0xa0afb0, 12,208 of 12,288; bin 12,168, headroom 120).
* #10721 (coordinator, size M accepted): extend the existing pillar `fork::USED` (D-18.8; `crates/boundary/src/fork.rs`,
  `mark_used`, bits USED_AIO/GAI/CONTEXT). Every subsystem whose `after_fork_child` reads state sets its bit on its
  first-use path (one mark per path, in its own module, through `fork::mark_used`), and `child_reset` skips unmarked
  subsystems. Make the wrong choice hard: a new `after_fork_child` reading state without a USED bit fails a test or
  `cargo xtask static` (if that needs more than a small check, say so in the handoff instead). The ~456-byte fork
  tier then leaves `startup-state.list` for ordinary `.bss`. Show child faults and FORK_BOUND before/after, fast AND
  release, and the start-up bin bytes freed. Plants per gate. Hosts: keke/mei only (kanon is gone).

## Inventory (what the child path reads, ddc39b6bb)

`fork::child_reset` (fork.rs ~213) calls, unconditionally: `thread::after_fork_child` (CACHE, CACHE_BYTES, DEAD,
current desc), `stacks::after_fork_child` (LOCK, OCCUPANTS, COUNT, QUEUE_HEAD/TAIL, SERVICE, WORK), `timer::` (LOCK,
HEAD, records, EPOLL...), `mqueue::` (LOCK, SOCKET, records), `syslog::` (log_compat GLOBAL), `gai_async::(used)`
(LOCK.reset even when unused), `aio::(used)` (check what it reads when unused), `stdio::after_fork_in_child`,
`spawn::after_fork_child`, `NSCACHE.after_fork_child` (start tier anyway), `__libc_single_threaded`; also
`ld/readers.rs:164 after_fork_child` (find its caller). `lock_all`/`unlock_all` (ATFORK_LOCK, spawn locks,
setxid, time_compat, ENV_LOCK, thread list/recycle locks) run only when `!thread::alone()`: the parent's `lock_all`
touches those pages before the clone, so they cost the child no fault whatever their place; confirm for
ENV_LOCK / setxid::SERIAL / time_compat::LOCK / fork::FIRST / ATFORK_LOCK (prepare_handlers runs in the parent)
before dropping them from the list. Fork tier entries: startup-state.list lines after "The fork child's state".

## Next step (exact)

1. Measure before: release + fast `fork` child faults (FORK_BOUND rows via `init_data_clusters_hold_at_every_text_phase`)
   and the bin (WINDOW-BIN-BYTES line of `cargo xtask so`: fast 12,168 / .data1 12,208 on ddc39b6bb).
2. Per subsystem: USED_<X> bit, `mark_used` on first use, gate in `child_reset`; keep `set_if_differs` (D-18.8).
3. The guard: a test (or static check) that every `after_fork_child` called from `child_reset` sits behind a USED
   bit (e.g. parse `child_reset`'s body: each call but a listed always-reset set is inside `used & USED_` ).
4. Drop the fork-tier block from startup-state.list (and its D-X.231 reason lines); D-X row (reserve with
   `ops reserve --story STATIC-DATA-BIN-ROOM-2 D-X`); plants: one per gated subsystem's mark + one for the guard.
5. Gate (`affected --run`, base origin/next), plants, counts fast+release; hand back.

## Do not redo

Raising the bin's page count; declaring strcmp_rescans into `.data1`; the `.bss`-head placement (#10690, withdrawn).
