# ALLOC-TOKEN-BOUNDARY: handoff (leg 4, ALLOC-TOKEN-BOUNDARY-3)

Branch `task/alloc-token-boundary-3` (continues `task/alloc-token-boundary-2`), code head bb86fcb99.
State: review CR-ALLOC-TOKEN-BOUNDARY-2-R1's two blocking items fixed in leg 4 (section below); proof jobs there.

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
- The check reads identifiers (leg 4), never a call's text: in boundary outside heap.rs `grant` stands only as
  `heap::grant()` (an import, rename, glob import's bare call, function value is red); a site grant must lie in
  that function's brace span (an initialiser after it is not); `assume` only in its definitions (cap.rs, mode.rs)
  and heap.rs. Compiler enforcement (grant visible only to entry modules) was not small: 22 files name it.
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

## Done (do not redo)

- Leg 1: token plumbing and the alloc-grant check (956a0ae58).
- Leg 2: clippy fix (caller_alloc reallocarray, export build), cap.rs module text and D-22.38 state the guarantee
  and the two bypasses (7f974248b); cargo xtask clippy and static clean on the role. Plants file on the role at
  ~/work/ALLOC-TOKEN-BOUNDARY/plants.txt (7 plants: fork child and close allocate without a token (E0061), fork
  child reaches the context (E0603), a grant in close, fork, child_reset and the aio close path (alloc-grant)).
- Counts: before = a copy of origin/next 280349348 in RAM on the role host (base/), after = the role; script
  ~/work/ALLOC-TOKEN-BOUNDARY/counts.sh (cbench_malloc, cbench_startup, cbench_process; --compare --counters).

## Results (shiki, code head 7f974248b)

- gate alloc-token-boundary-gate: rc 0 (direct tier, affected: ok). plants alloc-token-boundary-plants: 7 of 7 CAUGHT.
- counts (cbench_malloc, cbench_startup, cbench_process; --compare --counters; base = origin/next 280349348):
  start-up static instr equal (startup_instr_c 2106, printf 59589, setloc 55284, wctype 55763); dynamic
  145498 -> 145214 (-284). Heap rows equal within 0.1 instr/op (malloc_free_64 121.2/121.2, calloc_free_64
  172.2/172.2, heap_mix_real 144.0/143.9). Process rows include kernel work and swing both ways in both columns:
  fork_exit_wait 151618 -> 153574 (+1.3%; dynamic +0.5%), posix_spawn_true 87225 -> 83454 (-4.3%; dynamic +0.5%),
  glibc posix_spawn_true 87577 -> 84729 between the two runs. A second head sample (counts-head2) gives the spread.
- start-up checks (developer-flow section 9): alloc-token-boundary-startup, run in a RAM copy of the head tree.

## Leg 3 (ALLOC-TOKEN-BOUNDARY-2; shiki, role synced against origin/next, merge base 280349348)

- Leg 2's red, alloc-token-boundary-startup, ran the whole workspace (`cargo xtask test`) and failed only
  `plants::clock::tests::a_run_of_many_processes_is_charged_its_cpu_share_under_load` (a load-sensitive xtask test this change
  does not touch; briefed as CLOCK-TEST-UNDER-LOAD). Story proofs are the direct gate, plants, startup-pair and counts.
- The dispatcher's sync used the predecessor branch as base (empty `.changed`, a gate would select nothing): resync with
  `--base origin/next`.
- precheck rc 0; gate alloc-token-boundary-2-gate rc 0 (direct tier, 262 targets incl. hot_text_products, affected: ok);
  plants alloc-token-boundary-2-plants 7 of 7 CAUGHT (file: handoff/ALLOC-TOKEN-BOUNDARY-2-plants.txt).
- startup-pair alloc-token-boundary-2-startup-pair rc 1: WORSE only on startup_instr_wctype, 54094 -> 54095 (+1, every
  run; c, setloc, printf equal). LAYOUT-JITTER, accepted by ruling #11230, no code change: gdb single-step traces of both
  programs give identical per-function counts (57313 steps each); `perf stat` gives the wctype child 41 page faults
  against 40 (setlocale part 31 both), and on this CPU each fault adds 1 to instructions:u. The fault is cold text:
  towupper (head 0x767500) lies in a different 64 KB fault-around block than iswalpha (0x75d300); in base both are in
  block 0x7e0000 (0x7e1ac0, 0x7ebcc0). The hot start-up group (0x410000-0x5f1c96, 2324 symbols) has identical addresses;
  the cold text after it was regrouped by rustc's codegen units (blocks of 87-470 KB moved by up to 0x84000; text +872 B).
  The +1 holds at all 32 environment paddings (it is not stack alignment).
- counts alloc-token-boundary-2-counts (cbench_malloc, cbench_startup, cbench_process; --compare --counters), head vs
  leg 2's base run on 280349348: heap rows equal or lower (malloc_free_* 121.2 -> 121.1, calloc_free_64 172.2 = 172.2,
  heap_mix_real 144.0 -> 143.9, realloc_grow_16step 5733.3 -> 5731.6); start-up user rows equal (c 2106, setloc 55284,
  printf 59589, wctype 55763); startup_kinstr_c 143057 -> 143085 (+0.02%, kernel; glibc 681890 -> 683513).
  Process rows count kernel work and move both ways with glibc's column: posix_spawn_true 87225 -> 86132
  (glibc 87577 -> 84669), system_exit0 93525 -> 88058 (glibc 92032 -> 90502), fork_exit_wait 151618 -> 151883 (+0.17%;
  glibc +0.26%), popen_pclose_true +0.49% (glibc -3.3%), tty rows (tcgetattr, ttyname_r, isatty_*) +0.2..0.45% (glibc
  +0.3..0.5%), cfsetspeed_cfgetospeed 86.2 -> 86.3, openpty_close equal.

## Leg 4 (ALLOC-TOKEN-BOUNDARY-3; review CR-ALLOC-TOKEN-BOUNDARY-2-R1, the two blocking items only)

- Blocking 1 (grant found by text): `alloc-grant` now works on identifiers (xtask/src/mode_reads.rs `grant_check`,
  `idents`, `fn_bodies`); unit tests `a_grant_is_counted_only_as_a_direct_call_in_an_allowed_body`,
  `a_grant_named_any_other_way_is_red` (import, group import, rename, glob, module alias, function value, macro
  argument, `myheap::`), `an_initialiser_after_a_grant_site_is_not_in_it`,
  `the_token_is_made_only_by_its_constructor_in_the_heap`. Still 91 grants, all allowed. cap.rs and D-22.38 updated.
- Blocking 2 (close path untested): sigev_thread.rs `aio_close_notifies_the_cancelled_request`, both engines (fresh
  process each): read A blocked on an empty pipe, SIGEV_THREAD read B queued behind it, `close` of the read end ->
  B is ECANCELED at once and its function runs once (still once 300 ms after A ends). A `write` to the pipe after
  the close gets EPIPE, so A is ended by closing the write end.
- Plants (handoff/ALLOC-TOKEN-BOUNDARY-3-plants.txt, 5): grant-import (import + bare `grant()` in child_reset),
  check-form, check-span, check-assume (mutants of the check, caught by its unit tests), aio-close-queue
  (deliver_later without the RETRIES push, caught by the new test). plants-1: 4 CAUGHT, grant-import WARN-NO-MSG
  (caught with the right message; `\d` is not grep -E): fixed in be547b379, plants-2 reruns all five.
- gate-1 (head bb86fcb99) failed only two existing timer tests' wall-clock asserts (`late < 1500 ms`:
  timer_notification_retried 1.60 s, timer_retry_back_off_ceiling_and_reset 1.53 s) at host load ~21/26 CPUs; no timer
  or library code changed in this leg; flagged #11325. gate-2 (head be547b379, no job of mine alongside): rc 0, 27
  suites ok, 11667 passed, affected: ok. plants-2: 5 of 5 CAUGHT.
- counts alloc-token-boundary-3-counts (same script, vs leg 3's head): every heap row and the start-up user rows
  equal (malloc_free_64 121.1, calloc_free_64 172.2, heap_mix_real 143.9, startup_instr_c 2106, setloc 55284,
  printf 59589, wctype 55763); startup_kinstr_c 143085 -> 143573 (+0.34%, kernel; glibc 683513 -> 677829). No
  product code changed in this leg (cap.rs: comment only). cbench_process was still running at hand-back (PENDING JOBS);
  compare with ~/work/ALLOC-TOKEN-BOUNDARY-3/cmp.py on the role host (vs ~/work/ALLOC-TOKEN-BOUNDARY-2/counts-head).
- Not done (non-blocking review notes, out of this leg's scope): as_safety.rs lacks `__close`, `close_range`,
  `closefrom`, `dup3` (the check would accept a grant there); aio.rs module text on the close path's helper delivery;
  `_a` vs `al` token names in heap.rs; mallinfo/mallinfo2/malloc_trim/mallopt take a grant only to read statistics;
  the stdio `parts` site covers report::emit.

## Exact next step

Nothing left in this story (the non-blocking notes above are follow-ups). Possible follow-up (stated in cap.rs and D-22.38): the global allocator and
`caller_alloc` still allocate without a token. D-22.38 text is in records/decisions/D-22/D-22.38.toml.
