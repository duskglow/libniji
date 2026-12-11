# STATIC-MALLOC-REALLOC-KEY-4 (handoff): the routing marker made address-only

Branch `task/static-malloc-realloc-key-4` = `task/static-malloc-realloc-key-3` 13c59a570 + this run's commits. Role
mei:~/w/s1, synced with `--base origin/next` (merge base e0ec02283). Design, behaviour and measurements:
handoff/STATIC-MALLOC-REALLOC-KEY.md and -2.md, unchanged (the coordinator ruled that the measurements stand).

## Why this run
Review CR-STATIC-MALLOC-REALLOC-KEY-3-R1, blocking 1: `pub(crate) safe static REALLOC_OWN: u8` declared an absolute
symbol with no object behind it (0xfff9 or all ones) as safe to read, so `let b = REALLOC_OWN;` would compile in safe
code and fault. Coordinator note 12-11T03:01Z: make it address-only by construction, UNSAFE reason at the one site,
nothing else changes.

## Step 0
Inherited head 13c59a570 on mei: clippy rc 0, `cargo xtask static` rc 0. The -3 jobs had both ended green:
static-malloc-realloc-key-3-gate rc 0, static-malloc-realloc-key-3-plants 3 of 3 CAUGHT.

## What changed
* aacb43c42 crates/boundary/src/caller_alloc.rs: the extern static is no longer `safe` and no longer `pub(crate)`.
  A read needs `unsafe`, and no other module can name it. The only thing that leaves the module is
  `pub(crate) const REALLOC_OWN_ADDR: *mut u8 = (&raw const REALLOC_OWN).cast_mut();`, a raw borrow that is safe
  without `unsafe` (Rust 1.82+; precheck's msrv step built it with 1.95.0). heap.rs `RESERVE_FIRST` = that constant;
  its three comment references point at it. The UNSAFE(extern) comment is on the declaration.
  (That commit's body has a wording slip, "two copies of two identical copies"; it is pushed, so it stays. This
  note is the accurate version.)
* 1f1f30c32 xtask/src/so.rs: one stale comment now names `caller_alloc.rs REALLOC_OWN_ADDR`.
* handoff/STATIC-MALLOC-REALLOC-KEY-4-plants.txt: the 3 marker plants from -2 plus `addr-fixed` (the constant
  ignores the link: all ones).

## No code-generation change (built before and after on mei, same tree otherwise)
* libc.a: `objdump -d` identical once LLVM's per-build `.llvm.<hash>` local-symbol suffixes are removed.
* libc.so.6: .rodata, .data, .data.rel.ro, .dynsym, .dynstr, .rela.dyn byte-identical; .text the same size. After
  removing the suffixes, all 80 differing disassembly lines are calls that swap between two copies of
  `drop_in_place<niji::names::nss::Config>` (0x99d80 / 0x99f80). The two copies have identical bodies in both builds.
  .strtab grows by 364 bytes, from the suffixes.
* Warnings: the same 25 before and after.
So no counts job was run: the start-up and per-call rows can't move with the instructions unchanged.

## Jobs (mei, head with the plants file)
* precheck (foreground): GREEN, 35 checks.
* static-malloc-realloc-key-4-gate (`cargo xtask affected --run`, tier Direct, head 3cd29baf9): rc 0, `affected: ok`.
  Its near-edge WARN lines (openat 5 of 5, fork-child and startup-only page faults) were in the -3 gate too.
  FULL lines (the train's): build.rs, entry.S, realloc.S, coldbss.rs, so.rs, the chain's changes against next.
* static-malloc-realloc-key-4-plants (dir /mnt/zram/claude/STATIC-MALLOC-REALLOC-KEY-4/plants-1): 4 of 4 CAUGHT.
  addr-fixed was caught by `cargo xtask so`'s archive check ("no member refers to __niji_realloc_own"): a constant that
  ignores the link drops the only reference to the marker, and the build rejects that.
* Commits after 3cd29baf9 touch only handoff/.

## Review notes not acted on (coordinator: nothing else changes); open for a later run
* records/decisions/D-X/D-X.156.toml:8 still says the 64 KiB reserve is not used for a replacement's refusal, but
  `heap::routed_reserve` (stdio::new_slot) uses it for a standard stream's slot (D-12.17). The two records disagree.
* heap.rs 541-551, entry.S:188, realloc.S:1 and the two conformance headers carry history (story ids, ruling numbers,
  a rustc-version anecdote that D-X.225 already records). The owner's 12-11 comment rule says to cut it.
* so.rs:2031: the archive check proves only that SOME libc.a member refers to the marker. Today the always-linked
  runtime.c reference pulls the thunk. If that reference moved into a member only some programs pull, a static
  program with no allocator of its own would start routed without any failure (only the counts would show it).

## Not to redo
Everything in the -2 note (trace tooling, setloc +0, start-up pair, per-call counts) and the -3 renumber.

## Exact next step
None for code, if the gate and plants are green. If either is red: ~/logs/static-malloc-realloc-key-4-{gate,plants}.log
on mei.
