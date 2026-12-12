# BSS-BY-FIRST-USE handoff (leg 3, PENDING JOBS: verdict by the dispatcher)

Branch task/bss-by-first-use, stacked on origin/task/static-archive-split-4 (merge base b48f812e0). Head 297b03ad1
(code) + this handoff commit. Role keke:~/w/r3, synced with `--base origin/task/static-archive-split-4`.

## Decisions in force (D-X.249; coordinator answer to #11440)

- `global_locale::SLOTS`: INLINE 1024 -> 36 (one 4 KiB page, page-aligned), the last first-call entry of
  `crates/libc-so/startup-state.list` (b8e72b4a9); spill chunks (D-7.20) beyond. A size of 4096 or less must be in
  the list (the access test refuses a start-up-touched object up to 8 KiB outside the cluster).
- `classes::FILE_TABLES` removed: `ClassTable::for_file(perm)` makes a compiled view's table in the permanent arena.
- `heap::RESERVE_MEM` and `classes::POOL` stay static (agreed).

## Leg 3 (297b03ad1)

- The page-fault regression (+3 dynamic, +4 static per process; leg 2's cause: the 17 KiB `ClassTable::new()` by-value
  temporary in a frame on the setlocale path, stack probe) is addressed LOCALLY: the build moved into
  `ClassTable::make_view_table`, `#[cold] #[inline(never)]`, entered only when a compiled view gets a table. A process
  that makes no compiled view no longer enters the large frame.
- Why not the systemic primitive the leg-2 handoff named (`Permanent::zeroed<T: Zeroable>`): with ~60 min to the run
  deadline it needed either an `unsafe trait` contract in core (unsafe is only allowed in niji-boundary) or a
  ClassTable layout change (stage1 behind a reference: one more load on every class lookup, a per-call risk). Neither
  could be done and proven in this leg. What is still left: under a COMPILED locale the table is still built on the
  stack and copied (17 KiB written to arena pages that the old .bss slot touched only where used). The follow-up is a
  boundary-side zeroed placement (fresh arena mmap bytes are already zero) through a core API that needs no unsafe in
  core, e.g. `Permanent::atomic_u32s::<N>() -> &'static [AtomicU32; N]` plus a ClassTable that can be one. That needs a
  maintainer's view on the layout cost.

## Jobs (keke), started 04:52Z on 297b03ad1, all queued for a slot at hand-back

- bss-by-first-use-gate4: direct-tier gate (`cargo xtask affected --run`). Checks b8e72b4a9's two layout fixes too.
- bss-by-first-use-plants4: `cargo xtask plants handoff/BSS-BY-FIRST-USE.plants --dir /dev/shm/claude/bss-by-first-use/plants-4`.
- bss-by-first-use-counts4: ~/work/bss-by-first-use/measure.sh (wl_count dynamic+static vs b48f812e0, VmSize probes,
  .bss). The static probe is still broken (niji-cc found no include/ in the products dir; use the role's target/niji).
  Bar: every wl_count page-fault row <= base; kit seq LANG=C stack faults back to 5 (faultdiff.sh in scratch, update
  its NEW sha).

## Exact next step

1. Read gate4/plants4/counts4. Gate red: fix. Faults still worse: run faultdiff.sh with the new kit sha.
2. Percall: `~/work/bss-by-first-use/percall.sh --only cbench_locale,cbench_malloc` (base tree is built).
3. Then precheck on the synced head, and decide whether the compiled-locale in-place table needs a ruling (above).

## Superseded jobs (keke)

gate, gate2, gate3, plants, plants2, plants3, counts, counts2, percall, percall2 (all on older heads).
