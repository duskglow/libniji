# STATIC-MALLOC-PROFILE (handoff): where the static malloc routing's start-up instructions go, and the design

Branch `task/static-malloc-profile` (next f05720426 plus this note and the report; no library code). JOBS: the trace. Measured:
the STATIC-MALLOC-LINK-ROUTE code head 3747d2be4 (synced to mei:~/w/s2) against next f05720426 (wl products),
mei (Xeon), jobs `static-malloc-profile-counts` (build + startup-pair, rc 1 = the known WORSE, the finding) and
`static-malloc-profile-trace` (rc 0). Rulings in force: #7583 (routing), #10239, #10258 (pending: this answers it).

## Pair (startup-pair, 5 runs, medians, unpadded: both 2 read-only PT_LOADs)
| row | next | 3747d2be4 | delta |
|---|---|---|---|
| startup_instr_c | 2272 | 2272 | +0 |
| startup_instr_printf | 59207 | 59267 | +60 |
| startup_instr_setloc | 54295 | 54356 | +61 |
| startup_instr_wctype | 54774 | 54831 | +57 |

## Per-phase split (exact: gdb single-steps the static child from exec to exit, every user pc counted per function)
Tools: scratch `trace.py` / `agg.py` / `fdiff.py` / `annot.py` (copies in mei:~/work/static-malloc-profile/).
Trace totals head - next: empty +0, printf +55, setlocale +56, wctype +56. Every added instruction:
| part | setloc | wctype | printf | code |
|---|---|---|---|---|
| D1 the family check | +19 | +19 | +19 | `niji_link_family_replaced_static` (runtime.c: 4 address XORs, endbr, setne...) |
| D2 the decision's store | +11 | +11 | +11 | `heap::settle_cold` (call, sbb/or, store, ret) |
| K undecided test per `routed()` site | +16 | +16 | +16 | `settled_last()` inlined: `cmpq $imm,(mem); jbe` (2) becomes `mov; cmp $0xfffa; je; cmp; jbe` (5): `intern_locked` 3 sites +9, `intern_name_locked` 2 sites +6, detour into `settle_cold` +1 |
| L layout (not chain logic) | +10 | +10 | +10 | `resolve_fold_slow` -> `page_zero_unmappable`: a run-time length scan of a constant path literal (word check, then a 5-instruction byte loop) whose rodata address moved 0x12 bytes: 6 -> 8 loop rounds |
| new_slot | 0 | 0 | -1 | the `TryBox` match (routed_reserve fallback) |
* `rust_alloc_closed` never runs in these rows: the first `routed()` (locale arena, `intern_name_locked`) settles the
  route before the library's first own allocation. A static program that allocates before any `routed()` site
  (puts/printf without setlocale) pays the closed detour too: about 5 more plus the re-dispatch (not measured here:
  no such pair row).
* The pair's extra +5/+5/+1 over the trace is not attributed (gdb runs argv[0] as a full path; the same kind of
  data-alignment loop as L is the likely source).
* The previous elimination variant (+24/+30/+27) is K + L: removing only the decision leaves both.

## Choice and predicted counts against next (rows: c / setloc / wctype / printf)
1. **Trim the chain** (undecided folded into `routed()`'s one compare, a smaller inline check): D shrinks to about
   12-15, K to 0. Predicted +0 / +12..15 / +12..15 / +12..15 (+L). **Fails the bar**: a run-time decision always costs.
2. **Link-time thunk keyed on `malloc`**: D = K = 0 (the routed state is the word's link-time initial value), +1 per
   `malloc` call. Predicted +0 / +0 / +0 / **+1** (one `malloc`: stdout's buffer), and +1 on every malloc fast path
   of every static program (about 5% of a ~20-instruction fast path). Fails the bar on printf.
3. **Link-time thunk keyed on `realloc` (CHOSEN)**: D = K = 0, routed() and the static arm are next's code again;
   +1 per `realloc` call only. Predicted **+0 / +0 / +0 / +0** (no start-up row calls realloc; the 4-instruction
   `malloc` entry unchanged), +0 dynamic (libc.so.6 unchanged), L is jitter either way (below).
   Merit: the GNU C Library manual ("Replacing malloc", the section D-X.156 cites) gives malloc, free, calloc and
   realloc as the minimum set a replacement provides (from my reading of the manual; not quoted in the repo: the
   ruling should confirm the text), so a conforming replacement always defines `realloc`; realloc is the rarest of the four and its body
   (a copy) dwarfs one `jmp`. Cost: a program that defines malloc but not realloc (outside the manual's contract)
   is no longer routed, where #7583's "any of the four" routes it. **RULING NEEDED** (owner, on #7583's scope):
   key the static route on `realloc` alone. If refused, option 2 (malloc key, printf +1) is the next best.
4. Combination (thunk + trimmed lazy check for the other three): brings K and D back; rejected.
* Optional gain, separate story: give `page_zero_unmappable`'s path a compile-time length (removes L's loop: the
  6-8 rounds x 5 plus its setup, about 40-60 instructions per static setlocale process, and the alignment jitter).

## Implementation brief (for the coordinator to submit; on top of task/static-malloc-link-route)
Story STATIC-MALLOC-REALLOC-KEY (needs the ruling above first). Goal: static allocating rows +0 against next.
1. `cargo xtask so` (libc.a only): the big member's `realloc` loses its weak `realloc` alias (keeps the strong
   `__niji_libc_realloc`; its references to `realloc` stay undefined); add a new member `niji_realloc.o`:
   `realloc: jmp __niji_libc_realloc` (weak, endbr64 if the archive's IBT note says so) and an absolute symbol
   `__niji_realloc_own = RESERVE_OPEN + 2`. libc.so.6: `--defsym __niji_realloc_own=...` (c42f22f11's pattern).
2. `RESERVE_LAST`'s initial value from the link: a C-layer word `uintptr_t niji_reserve_last = (uintptr_t)&__niji_realloc_own - 1;`
   (weak hidden reference; member not pulled = the program defines realloc = 0 - 1 = `usize::MAX`, routed;
   pulled = `RESERVE_OPEN + 1`, closed). Both arms of `init_initial` go back to next's single `open_own_fast`.
3. Remove: `RESERVE_UNDECIDED`, `open_own_fast_static`, `settled_last`, `settle_cold`, `settle_route` (and its call in
   `create_inner`), `rust_alloc_closed` (back to `rust_alloc_gated`), `niji_link_family_replaced_static`,
   `family_replaced_static`. Keep `routed_reserve` and new_slot's fallback (T22).
4. Check: static PIE gets no relocation for the absolute or weak-undefined marker (readelf -r); `ar t` order keeps the
   anchor first; s12_malloc_fails and the routing tests with a program defining realloc, and one defining only malloc
   (documents the ruling); plants: drop the thunk member, swap the marker sign.
5. Prove: startup-pair (+0 on all five rows), hot_text_products dyn 148097, a per-call count of realloc (+1).

## Not to redo
* Trace tooling exists (scratch scripts above); the decision and K costs are exact, not estimates.
* Thunk-free link-time alias inside one archive member: none (prior handoff); a linker-script libc.a with PROVIDE
  would do it with no thunk but changes what libc.a is (packaging, `ar t`): not proposed.
