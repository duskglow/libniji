# STATIC-MALLOC-REALLOC-KEY (handoff, leg 2 -> leg 3): link-time static route keyed on `realloc`

Branch `task/static-malloc-realloc-key`: next e0ec02283 + merge of `origin/task/static-malloc-link-route` (brief:
"build on it") + WIP commits. Role mei:~/w/s1. Plan: handoff/STATIC-MALLOC-PROFILE.md "Implementation brief"
(on task/static-malloc-profile), steps 1-5. Probe scripts: chisato `/home/claude/w/.scratch/STATIC-MALLOC-REALLOC-KEY/probe/`
(copies on mei in `~/scratch/smrk/`): `partial.c` (-DM -DF -DC -DR picks the replaced functions), `glibc.sh`,
`niji.sh <tree> <tag>` (links every set, static and static-pie, against `<tree>/target/niji/libc.a`; prints
link result, routing, whether the realloc member was linked, RESERVE_LAST's initial word, relocations at it).

## Manual confirmed (brief's step before 1)
GNU C Library manual 2.39, 3.2.5 "Replacing malloc" (sourceware.org/glibc/manual/2.39/html_node/Replacing-malloc.html):
"The minimum set of functions which has to be provided by a custom malloc is given in the table below.
malloc free calloc realloc  These malloc-related functions are required for the GNU C Library to work."
And: "Note: Failure to provide a complete set of replacement functions (that is, all the functions used by the
application, the GNU C Library, and other linked-in libraries) can lead to static linking failures, and, at run time,
to heap corruption and application crashes."

## Design in force (leg 2; leg 1's design changed in two places, see "Found in leg 2")
* Step 3 as leg 1: next's `thread.rs`, `caller_alloc.rs`, `csys/src/adapter/runtime.c` restored (no run-time static
  decision); kept from link-route: `heap::routed_reserve`, stdio.rs new_slot fallback, conv.rs comment.
* `heap::RESERVE_LAST` stays a Rust static (`AtomicPtr<u8>`, so the link can give its initial value; reads take
  `.addr()`, `open_own_fast` = `fetch_byte_sub(1)`), initialised (feature `runtime`) to `&raw const REALLOC_OWN`
  (extern `__niji_realloc_own`) with NO arithmetic. Not a C-layer word: rustc reaches another object's data through
  the GOT, +1 instruction on every release test (D-X.140).
* Marker `__niji_realloc_own` = `RESERVE_OPEN + 1` = 0xfff9 (closed, next's constant): defined absolute in libc.a's
  `niji-realloc.o` (csys/src/machine/realloc.S, `-DNIJI_REALLOC_OWN`) and by `--defsym` in libc.so.6. The static
  anchors (csys/src/machine/entry.S, NIJI_STATIC_ANCHOR block, libc.a's first input in every static link) define it
  WEAK = -1 (all ones = routed): it stands when the program defines realloc (thunk member not linked). Value
  single-sourced: heap.rs `REALLOC_OWN_VALUE` + const assert; xtask test `realloc_own_value_matches_the_heap`.
* xtask/src/so.rs `static_realloc_member` (runs before `insert_static_anchors`): the crate member's weak `realloc` is
  RENAMED `--redefine-sym=realloc=__niji_libc_realloc` (stays weak); refs to `__niji_realloc_own` weakened; appends
  `niji-realloc.o` (`realloc: jmp __niji_libc_realloc`, weak, no endbr64). Guard: in that member every relocation
  naming `realloc` must be `R_X86_64_REX_GOTPCRELX` (an address load), else the build fails.

## Found in leg 2 (record both in D-X.220)
1. `--strip-symbol=realloc` is refused by objcopy: `heap::entry_points` (MALLOC_TRACE's caller search, inlined into
   `Caller::new`) loads `realloc`'s address. Rename instead: the table then holds the library's realloc body, the
   frame a trace sees (the thunk is a jmp, no frame).
2. so3 (leg 1's `REALLOC_OWN - 1` initialiser) built but was WRONG: libc.a had `R_X86_64_64 __niji_realloc_own + 0`
   (word 0xfffa, never opens) and a malloc-only static program was routed. Minimal crate on mei
   (`~/scratch/smrk/addend.rs`, rustc 1.99.1): `const C = (&raw const EXT).wrapping_sub(1)` used in a static gives
   `@EXT` (offset dropped); inline `wrapping_byte_sub(1)` gives `getelementptr inbounds (i8, @EXT, -1)` (out of the
   object: poison to LLVM). Hence no arithmetic, and the anchor's weak all-ones fallback.

## Baselines measured (brief item 3)
* glibc 2.39 static (mei, black box, `glibc.sh`): malloc only, malloc+free, malloc+free+calloc: LINK FAIL
  ("multiple definition of `malloc'"); realloc only: LINK FAIL (realloc); all four: links, routed (internal=routed,
  strdup=program).
* next: a static program is never routed (`caller_alloc::family_replaced` compares against the image, which in a
  static program holds both families). So every partial set: links, internal not routed. Branch must give: all sets
  link; none, M, MF, MFC: not routed (thunk linked, word 0xfff9); MFCR and R: routed (word all ones).
* Not yet: next's libc.a for `niji.sh` (no next build on mei; startup-pair's base build or `~/wl/src/e0ec02283...`).

## so4 (e8bd94469, job static-malloc-realloc-key-so4 rc 0) checked in leg 2
* `nm libc.a`: both anchors `W ffffffffffffffff`, crate member `w`, niji-realloc.o `A fff9`; `nm -D libc.so.6`: none;
  `ar t`: anchors first. `niji.sh ~/w/s1 branch4` (static and static-pie): every set links and runs; word 0xfff9 for
  none/M/MF/MFC, all ones for MFCR/R; relocs_at_word=0 in all 12. (niji.sh's `thunk_member` column counts the
  anchors' symbol too, so it always reads 1: use the word.)
* OPEN, decide first in leg 3: M, MF and MFC print `internal=routed` (calls > before across opendir/closedir, qsort,
  setlocale) although the word is closed. Likely library code that calls the C `malloc` symbol directly (caller
  allocations, not routing). Judge only against next: build next (or use startup-pair's base tree), run
  `niji.sh <next tree> next` and compare per set. If next shows the same, behaviour is unchanged (brief item 3 holds)
  and conformance/c/x_internal_alloc_static_malloc_only.c's `calls == before` is wrong: narrow it to the calls next
  does not make (count per operation in the probe; the "none"/"R" rows say nothing as they define no malloc).
  Run the new test once before the gate.

## Exact next steps (leg 3)
1. Resolve the OPEN item above (next baseline per set; fix the malloc-only test).
2. objdump of rust_alloc / rust_dealloc / open_own_fast (and the release test) identical to next (`cmpq $imm,(rip)`,
   `lock dec`/sub): needs a next build (startup-pair's base).
3. Records: D-X.220 rewritten to this design (with "Found in leg 2"), D-X.156 (static program now routed by its link,
   keyed on realloc; partial sets without realloc not routed), the differences fragment
   docs/differences.d/behaviour/the-library-s-own-allocations-when-a-program-an-ld-preload.md: add "a static program
   that defines part of the family without `realloc` links and keeps the library's own allocations (the reference
   refuses that link)"; release note `docs/release-notes.d/STATIC-MALLOC-REALLOC-KEY.md`; plants file
   `handoff/STATIC-MALLOC-REALLOC-KEY-plants.txt` (3 plants; read developer-flow-reference §4 for .S plants).
4. Jobs (labels `static-malloc-realloc-key-*`): precheck; gate `cargo xtask affected --run` plus §9's start-up checks
   (`cargo xtask test`, `NIJI_FULL_PROFILE=1 cargo xtask so && NIJI_FULL_PROFILE=1 cargo test -p niji --test
   hot_text_products`); plants; startup-pair static and dynamic vs next (+0 every row); percall malloc/free/calloc
   (+0) and realloc (+1), bench/instr_limits.tsv rows unchanged, list every realloc row; fast dyn empty main ratio on
   keke (book per §5 only if a timing; otherwise counts); layout-bins.tsv diff vs merge base (§9).
5. Hand-back per the brief (COMPLETE / DO NOT LAND with numbers), report json, `ops handback-check`.
