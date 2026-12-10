# STATIC-MALLOC-REALLOC-KEY (handoff, leg 1 -> leg 2): link-time static route keyed on `realloc`

Branch `task/static-malloc-realloc-key`: next e0ec02283 + merge of `origin/task/static-malloc-link-route` (brief:
"build on it") + leg 1's WIP commit (code written, NOT yet built or tested). Role mei:~/w/s1 (nothing synced or run yet).
Plan: handoff/STATIC-MALLOC-PROFILE.md "Implementation brief" (on task/static-malloc-profile), steps 1-5.

## Manual confirmed (brief's step before 1)
GNU C Library manual 2.39, 3.2.5 "Replacing malloc" (sourceware.org/glibc/manual/2.39/html_node/Replacing-malloc.html):
"The minimum set of functions which has to be provided by a custom malloc is given in the table below.
malloc free calloc realloc  These malloc-related functions are required for the GNU C Library to work."
And: "Note: Failure to provide a complete set of replacement functions (that is, all the functions used by the
application, the GNU C Library, and other linked-in libraries) can lead to static linking failures, and, at run time,
to heap corruption and application crashes."

## Decisions in force (leg 1)
* Step 3 done by restoring next's `thread.rs`, `caller_alloc.rs`, `csys/src/adapter/runtime.c`, `heap.rs` (removes
  RESERVE_UNDECIDED, open_own_fast_static, settled_last, settle_cold, settle_route, rust_alloc_closed,
  niji_link_family_replaced_static, family_replaced_static, the 4 `__niji_libc_*` add-symbols and their defsyms).
  Kept from link-route: `heap::routed_reserve` (re-added), stdio.rs new_slot fallback, conv.rs comment.
* DEVIATION from the handoff's step 2 (record it in D-X.220): the word is NOT a C-layer word. rustc reaches another
  object's data through the GOT (D-X.140): `mov GOTPCREL; cmp (reg)` = +1 instruction on every release/own-alloc
  test. Instead `heap::RESERVE_LAST` stays a Rust static, now `AtomicPtr<u8>`, initialised (feature `runtime` only)
  to `(&raw const REALLOC_OWN).wrapping_sub(1)` (`REALLOC_OWN` = extern `__niji_realloc_own`); other builds start at
  next's constant. Reads `(*RESERVE_LAST.as_ptr()).addr()`, `open_own_fast` uses `fetch_byte_sub(1)`. VERIFY the
  disassembly of rust_alloc / rust_dealloc / open_own_fast is identical to next (cmpq $imm,(rip); lock dec).
* Its section becomes `.data.rel.<sym>`: xtask/src/coldbss.rs state_sections now strips `.data.rel.` too
  (startup-state.list entry `niji_boundary::heap::RESERVE_LAST` must still match; check `so` output).
* xtask/src/so.rs `static_realloc_member` (after static_unwinder_member in finish_archive): the member defining weak
  `realloc` gets `--add-symbol=__niji_libc_realloc=<sec>:<val>,global,function --strip-symbol=realloc`; every member
  referring to `__niji_realloc_own` gets `--weaken-symbol` (probed: objcopy weakens an UND symbol); appends
  `niji-realloc.o` from csys/src/machine/realloc.S (`-DNIJI_REALLOC_OWN=0xfffa`; excluded in crates/boundary/build.rs);
  pre/post nm checks. libc.so.6: `--defsym=__niji_realloc_own=0xfffa` in forward_defsyms; check_no_static_unwinder
  also refuses it in `nm -D`. Value single-sourced by heap.rs `REALLOC_OWN_VALUE` + const assert and xtask test
  `realloc_own_value_matches_the_heap`.
* No endbr64 in the thunk: all 366 libc.a members carry a property note, 338 SHSTK-only (programs are not IBT);
  publish's cetnote::mark_archive gives the new member SHSTK. Probed on mei (binutils 2.42): static-pie and non-PIE
  give word = MAX (marker absent) / 0xfff9 (present) with no relocation at the word; a shared object with the
  defsym'd local ABS marker has no relocation at the word.

## Exact next steps (leg 2)
1. Leg 1 synced 663760963 and started job `static-malloc-realloc-key-so1` (`cargo xtask so` in mei:~/w/s1): read
   `~/logs/static-malloc-realloc-key-so1.log` (jobwait it) and
   fix compile/check errors (const-eval of wrapping_sub on the extern static; fetch_byte_sub availability).
2. Step 4 checks: `ar t` anchors first; static PIE `readelf -r` has no reloc at RESERVE_LAST; libc.so.6 none either;
   objdump the four hot functions vs next. Tests: s12_malloc_fails + routing tests (grep conformance for
   x_overrides / routed / s12_malloc_fails); extend an existing static routing test with a program defining only
   malloc (documents: not routed) and record partial replacements (malloc; malloc+free; malloc+free+calloc) link
   result + routing on next vs branch (brief item 3).
3. Records: D-X.220 (rewrite to this design + deviation), D-X.156 (static program now routed by its link),
   differences fragment for "defines malloc but not realloc in a static program: not routed" if it is a difference
   (glibc probe decides), plants (drop thunk member; swap marker sign) in docs/plants.md form, gate, startup-pair
   static rows vs next, hot_text_products dyn 148097, percall realloc (+1) and malloc/free/calloc (+0), keke dyn ratio.
