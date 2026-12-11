# STATIC-MALLOC-LINK-ROUTE (handoff): DO NOT LAND, start paths at +0, allocating static rows still WORSE

Branch `task/static-malloc-link-route`: -4's branch (task/static-malloc-internal-4, 0c5a11617) merged onto next
f05720426 (91376ac1a), code head 3747d2be4. Final head: the commit adding this note and the report. Role shiki:~/w/sh3.
Rulings in force: #7583, #10221 (keep c42f22f11's defsym and the libc.so.6 import check: kept), coordinator #10239
(accepted the design below), my flag #10258 (allocating rows, below; answer pending).

## Step 0: the two options (RETHINK)
* **A, decide at link time.** libc.a holds the whole Rust crate in ONE member (`c-*.rcgu.o`, 366 members), which
  always defines `malloc` (weak) and is always pulled. The only link-time signal for "the program defines malloc" is
  archive-member selection: a separate member that defines `malloc` (and an absolute marker symbol feeding
  `RESERVE_LAST`'s initial value) is pulled only when `malloc` is still undefined. That member can only be a
  `jmp __niji_libc_malloc` thunk, so every `malloc` call in a static program costs +1 instruction, and the crate's
  own `malloc` definition has to leave the big member while its *references* to `malloc` (the routed calls) stay.
  objcopy cannot split those in one object, so the Rust export would have to change. Cost: 0 at start and 0 decision
  cost; +1 instruction per program call. Complexity: high (archive surgery, per-product export). A variant puts the
  marker on `realloc` (thunk only on realloc calls; routed iff the program defines realloc).
* **B, no exit-time stream slot in an empty program.** Moot. Under gdb (libniji only), an empty static program and
  `cbench_startup true` reach neither `stdio::new_slot` nor `heap::settle_cold`. Breakpoints were verified: they
  fire in `echo` via puts. -4's "every static program makes a slot at exit" does not hold, and `flush_all` uses the
  core `parts` (no first use).
* The +2 on -4 was the start's `defer_route_static` store ahead of `init_initial`'s `fetch_sub`.
* **Chosen (coordinator #10239):** `init_initial`'s static arm stores the undecided state in place of the
  `fetch_sub` (`heap::open_own_fast_static`); the dynamic arm keeps `open_own_fast`; no defer store. Correctness:
  as -4. The decision stays lazy (`settle_cold` at the first library allocation or thread creation), and the
  `routed_reserve` stream-slot fallback and s12_malloc_fails are unchanged. Nothing in the static start allocates
  for the library before `init_initial` (code read; IRELATIVE resolvers there are the program's).

## Measurements (shiki, Xeon E5-2697 v3; base = next f05720426 built in zram; job static-malloc-link-route-counts)
| row | next | head | delta |
|---|---|---|---|
| fast dynamic empty main, user instr (hot_text_products) | 148097 | 148097 | +0 (0 own-name imports in libc.so.6) |
| startup_instr_c (startup-pair, 5 runs, median) | 2264 | 2264 | +0 |
| startup_instr_printf | 58830 | 58886 | **+56 WORSE** |
| startup_instr_setloc | 54287 | 54348 | **+61 WORSE** |
| startup_instr_wctype | 54767 | 54823 | **+56 WORSE** |
Elimination variant (job static-malloc-link-route-variant): head with the static arm opening the fast path (no static
routing at all, as next): printf +24, setloc +30, wctype +27, startup_instr_c +0. So about 30 instructions per
allocating static process are the lazy decision and its detour (rust_alloc_closed -> settle_cold -> C check ->
re-dispatch). About 27 are the chain's other code on those paths (settled_last compares in routed(), new_slot's
reserve fallback match, gated-path layout; not split yet). -4's "-143 dyn" was measured against an older next
(762175bc6); current next already counts 148097. The keke dyn ratio was not run: my role is on shiki only (ratio
here 15062/10000, bound 15398).

## Not to redo
* Option B (exit-slot removal): there is no exit-time slot to remove.
* A thunk-free link-time decision with the single-member libc.a: none found (relocations cannot subtract two
  symbols; weak/first-definition rules defeat a marker member while the big member defines `malloc`).

## Exact next step (needs the ruling on #10258)
Profile first: a per-phase split of `startup_instr_printf`, branch against next (validation/wl_trace.sh), to place the
~27 instructions that remain with no static routing. Then choose: trim the chain's path code, plus the link-time
thunk (A, or the realloc-marker variant), or decide eagerly in the static arm (about 5 instructions on
startup_instr_c, a ruling against "0 on start").

## Jobs
* static-malloc-link-route-plants: rc 0 on code head 3747d2be4 (3 plants caught: handoff/STATIC-MALLOC-LINK-ROUTE-plants.txt).
* static-malloc-link-route-gate2: direct gate (clippy, static, affected) on code head 3747d2be4.
* Evidence, not proving the head (rc 1 = WORSE is the finding): static-malloc-link-route-counts, static-malloc-link-route-variant.
* Superseded: static-malloc-link-route-gate. The counts job rebuilt the products in the same role tree mid-gate
  ("products are missing or half-built"), so I killed it (rc 143). static-malloc-link-route-so1: the first build,
  used for the gdb trace.
