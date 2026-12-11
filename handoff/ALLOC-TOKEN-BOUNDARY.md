# ALLOC-TOKEN-BOUNDARY: handoff (leg 1)

Branch `task/alloc-token-boundary`, head: the WIP commit "WIP: Pass the allocation token through boundary".
Role: the story's admitted role (see `ops log ALLOC-TOKEN-BOUNDARY`). State: library and tests compile
(`cargo check -p niji-boundary --lib --tests`, default features and `export,runtime`); `cargo xtask alloc-grant`
passes (91 grants). Not yet run: clippy, full static, gate, plants, counts.

## Design in force (decide nothing again)

- `niji_legacy::malloc_compat::Ctx.alloc` is `pub(crate)`; contexts are made with `Ctx::new(heap, sys, pages, alloc)`.
- boundary `heap::CTX` is private. Allocating callers get it through `heap::ctx(al)`; freeing uses `heap::release`.
  Every allocating function of heap.rs that other code calls takes `Alloc<'_>`: `c_malloc`, `malloc_entry`,
  `c_calloc`, `c_realloc`, `c_realloc_held`, `c_reallocarray`, `c_aligned_alloc`, `c_aligned_calloc`, `c_memalign`,
  `c_posix_memalign`, `c_valloc`, `c_pvalloc`, `alloc_words`, `thread_atexit_block`, `obstack_grow_room`,
  `routed_reserve`, `rust_alloc`, `rust_alloc_zeroed`, `rust_realloc`, `drained`. Only `GlobalAlloc for Niji` uses
  the private const `A` without a caller's token.
- `heap::grant()` (pub(crate) const fn, ZST) is the one way to get a token outside heap.rs. `alloc-grant`
  (xtask/src/mode_reads.rs) allows it only (a) in an `export!`/`internal_entry!` body whose name is not in
  crates/core/tests/as_safety.rs and not fork/_Fork/vfork, never under the loader (`ld/`, `ld.rs`), or (b) at a
  `GRANT_SITES` row: stdio `parts` (standard stream slot on first use), printf `custom` (trait method),
  library-started threads (stacks `service_main`, timer `helper_main`, mqueue `service`, aio `worker_main`,
  `helper_main`). A stale row is red. `heap::test_grant()` exists only under `cfg(test)`.
- Everything else takes `al: Alloc<'_>` from its caller: a fork child's resets (`fork::child_reset`), a signal
  handler's path and the loader hold none, so an allocation through the heap entries there does not compile.

## Inventory (boundary allocation sites; context; how the token arrives)

| Site | Context | Token |
|---|---|---|
| fork.rs `register_with` | pthread_atfork, __register_atfork, owner pthread_atfork exports | export grant |
| aio.rs `alloc` (node_get, group_new, enqueue, submit, listio, cancel) | aio_* / lio_listio exports; aio worker/helper threads | export grant / thread site |
| **aio.rs close path** (`closing_where` -> `deliver` -> `stacks::launch`) | close, dup2, close_range, closefrom (async-signal-safe) | **BUG, fixed**: `Batch::deliver_later` queues a SIGEV_THREAD notification for the timers' helper (due at once, `E_RETRY_AT` 0) instead of starting the thread (its stack record is a heap block). Signal notifications unchanged. |
| timer.rs `free_record` (publish, create) | timer_create; timer helper thread | export grant / thread site |
| mqueue.rs `free_record` (register, notify) | mq_notify; mqueue service thread | export grant / thread site |
| stacks.rs `alloc` (occupy, launch) | thread notifications (aio, timer, mqueue); stacks service thread | from callers / thread site |
| pthread.rs `copy_mask`, `attr_copy` | pthread_attr_setaffinity_np, pthread_getattr_np, get/setattr_default_np; aio/timer event attrs | export grant / callers |
| stdio.rs `new_slot` (routed_reserve), `open_stream` | fopen, fdopen, fmemopen, open_memstream, open_wmemstream, fopencookie, tmpfile | export grant |
| stdio.rs `parts_first_use` | any stream operation's first use of a standard stream | GRANT_SITES `parts` |
| printf.rs `obstack_vprintf` / `custom` | obstack_vprintf exports / registered conversion | export grant / GRANT_SITES |
| spawn.rs `popen` | popen | export grant |
| sync.rs old cond (`OldHeap.alloc` now takes the token) | compat pthread_cond_* internal entries | entry grant |
| locale.rs `new_object`; iconv `open`; catalog `catopen` | newlocale, duplocale; iconv_open; catopen | export grant |
| process.rs env table, `thread_atexit` | setenv, putenv, unsetenv, clearenv, niji_env_*; __cxa_thread_atexit_impl | export grant |
| s29 xdr (`target`, xdrrec_create); native heap; s03 malloc family | entries | entry grant |

Still bypassing the token (state precisely in cap.rs and D-22.38): Rust's global allocator (`Vec`/`Box`/`String`
in boundary, about 200 lines: argp, printf, resolv, ...; `GlobalAlloc` takes no token), and `caller_alloc::{malloc,
calloc,realloc}` (95 uses; they call the C symbol `malloc`, so they can reach a replacement allocator). Not covered
statically in the no-allocate contexts; the run-time as_safety test still covers the signal-safe entries.

## Exact next steps

1. `cargo xtask clippy` and `cargo xtask static` on the role; fix (import order of the inserted
   `use niji_rt::cap::Alloc;` lines, unused imports).
2. Docs: cap.rs module text and D-22.38 (plan/07-decisions/s22-threads.md) state the guarantee as above, with the
   two bypasses; heap.rs comments are current. Release note not needed (no user-visible change) unless the aio
   close deferral counts: add `docs/release-notes.d/ALLOC-TOKEN-BOUNDARY.md` if the gate's release-notes check asks.
3. Plants file in `~/work/ALLOC-TOKEN-BOUNDARY/plants.txt` on the role (format: docs/plants.md):
   fork child (`fn child_reset() {` + `let _ = crate::heap::alloc_words(1);`, cmd `cargo check -p niji-boundary
   --lib`, msg:E0061); async-signal-safe entry (same in the `close` export body, s11_lowio.rs); a grant in `close`'s
   body and in `child_reset` (cmd `cargo xtask alloc-grant`, msg:async-signal-safe / not an entry's body).
4. Commit (squash-free: a new commit on top), push, gate (`cargo xtask affected --run`), plants, counts
   (start-up, heap bench rows, fork row: before = origin/next, after = head; ZST tokens should be identical).
