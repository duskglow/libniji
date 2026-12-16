# TB-TID-AT-720: the thread block's TID at offset 720 (libniji#41)

Branch `task/tb-tid-at-720`, one commit on `origin/next` 284aa4aa6 (head: see the report json).

## What changed

- `crates/rt/src/tls.rs`: `ThreadBlock::tid` moved from 0x84 to 0x2d0 (720), glibc's x86-64 offset,
  where Chromium's namespace sandbox (Firefox, Chromium, Electron) reads and rewrites the TID through
  `(char *)pthread_self() + 720` after a raw `clone()`. One field, no mirror: every reader (mutex
  owners via `tb::Tid`, `gettid`, `set_tid_address`, clone's PARENT_SETTID/CHILD_CLEARTID, join,
  fork, the thread_db `Debug` descriptor) takes it through `offset_of!`. Const asserts pin
  `tid == 0x2d0`, `keep_2c0 == 0x2c0` (0x2c0-0x2d0 kept free of libniji writes) and the split tail.
  0x84 is now an unused `pad84`. Block size unchanged (0x300).
- Records: D-22.10 gains the layout paragraph (brief step 2); D-22.9's "0x84" corrected to 0x2d0.
  Stale "0x84" comments in `crates/boundary/src/tb.rs` and `posix/s18_processes.rs`, and the
  layout table in `docs/architecture.md`, updated (outside the brief's Touches, comment rule).
- Test: new `conformance/c/s22_tid_offset.c`, run by `sym_pthread_self` statically and through
  `conformance_dynamic` (libniji's ld.so, plus the reference library). It checks +720 == gettid()
  in the main and a created thread, and the sandbox sequence in a fork-like raw `SYS_clone` child
  (stale recursive-mutex owner == +720, write real TID, new recursive mutex reports it), once
  single-threaded and once after a thread exists. Passes on the host glibc 2.39 (probed on the
  build host with gcc). Not added to `s22_mutex_clone.c`: that program tests libniji's own CLONE_VM
  mutex mode (MUTEX-3) and runs statically only.
- Plant: `handoff/TB-TID-AT-720-plants.txt` (field back at 0x84, its assert removed).
- Release note: `docs/release-notes.d/TB-TID-AT-720.md`.

## Open / not redone

- `records/decisions/D-X/D-X.60.toml` still says "The tid word (0x84) is unchanged" (a statement
  about that story; outside this brief's Touches). `crates/boundary/tests/tb_foreign_low_words.rs`
  still includes `tid` in its "0x80-0x9b low words" set: it now writes garbage briefly at 0x2d0
  (the host library's own TID word in that test process) and restores it. Both are follow-up
  wording/test-scope items, not correctness issues for libniji processes.
- Start-up rows: the TID store at start now lands on the block's 0x2c0 cache line instead of the
  0x80 one; the block is one 0x300 region already written at start (self pointer, flags), so no
  new page. See the report for what was measured.
