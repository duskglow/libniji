# STATIC-MALLOC-REALLOC-KEY (handoff, leg 3): link-time static route keyed on `realloc`

Branch `task/static-malloc-realloc-key`: next e0ec02283 + merge of `origin/task/static-malloc-link-route` (brief:
"build on it") + this story's commits. Role mei:~/w/s1. Plan: handoff/STATIC-MALLOC-PROFILE.md "Implementation brief"
(on task/static-malloc-profile), steps 1-5. Probe scripts: chisato `~/w/.scratch/STATIC-MALLOC-REALLOC-KEY/probe/`
(copies on mei in `~/scratch/smrk/`): `partial2.c` (-DM -DF -DC -DR picks the replaced functions; calls to the
program's family per operation), `niji2.sh <tree> <tag>` (every set, static and static-pie), `disasm.sh <base>
<head> <syms...>` (functions compared with addresses dropped), `glibc.sh`. Next baseline tree (built):
mei `/dev/shm/claude/STATIC-MALLOC-REALLOC-KEY/next` (e0ec02283).

## Manual confirmed (brief's step before 1)
GNU C Library manual 2.39, 3.2.5 "Replacing malloc": "The minimum set of functions which has to be provided by a
custom malloc is given in the table below. malloc free calloc realloc  These malloc-related functions are required
for the GNU C Library to work."

## Design in force (D-X.220)
* libc.a: the Rust member's weak `realloc` renamed `__niji_libc_realloc` (still weak); appended `niji-realloc.o`
  (csys/src/machine/realloc.S): weak `realloc: jmp __niji_libc_realloc` + absolute `__niji_realloc_own` = 0xfff9
  (closed). Static anchors (entry.S, NIJI_STATIC_ANCHOR) define the marker weak = `NIJI_REALLOC_ROUTED` (so.rs
  `REALLOC_ROUTED_VALUE` = -1, all ones = routed). libc.so.6: `--defsym` 0xfff9, not exported.
* `heap::RESERVE_LAST` = `RouteWord(AtomicPtr<u8>)` (`#[repr(transparent)]`, initial value `&raw const
  caller_alloc::REALLOC_OWN`, no arithmetic); `RouteWord::as_ptr()` -> `*mut usize`, so the one permitted
  process-flag read `*RESERVE_LAST.as_ptr()` is unchanged and an integer load (a pointer compare flipped rust_alloc's
  fast-path layout: leg 3 found and fixed). Extern decl in caller_alloc.rs (audit: `extern` category's file).
  `open_own_fast` = `fetch_byte_sub(1)` with `#[allow(clippy::incompatible_msrv)]` (rust-version 1.95, D-X.185).

## Brief item 3 (behaviour), probe partial2.c, mei, per operation (opendir/closedir/qsort/setlocale x2)
| set | glibc 2.39 static | next (static, static-pie) | branch 788dcdc1a (both) |
|---|---|---|---|
| none | links | links, not routed | links, not routed (word 0xfff9) |
| M, MF, MFC | LINK FAIL (multiple definition of malloc) | links, 0 calls to program malloc | same: 0 calls (word 0xfff9) |
| MFCR | links, routed | links, NOT routed (0 calls) | links, routed: opendir 3, qsort 1, setlocale 3 |
| R | LINK FAIL | links, not routed | links, word routed (all ones; internal calls reach the program's realloc only) |
Leg 2's "M/MF/MFC internal=routed" was the probe's own strdup counted before the compare; per operation it is 0. The
conformance test x_internal_alloc_static_malloc_only.c was right (its `before` comes after strdup/asprintf): unchanged.

## Brief item 2 (allocation paths): disassembly, next vs branch (disasm.sh)
Identical instruction for instruction (addresses dropped): `__niji_libc___libc_malloc` 86, `..._free` 70,
`..._calloc` 165, `..._realloc` 103, rust_alloc 162, rust_dealloc 173, rust_alloc_zeroed 185 (so), rust_alloc_gated
381, rust_dealloc_private 222; in static, static-pie and libc.so.6. New: static `realloc` = 1 insn (`jmp`), so
realloc is +1 per call in a static program that does not define it; dynamic +0. Per-call bench rows: gate2 log.

## Jobs (head 788dcdc1a)
* static-malloc-realloc-key-gate2 (mei, script ~/work/STATIC-MALLOC-REALLOC-KEY/gate.sh): precheck, `affected --run`,
  `cargo xtask test`, `startup-pair --base <next tree> --runs 5`, `bench --compare --counters cbench_malloc` in next
  and branch, layout-bins.tsv diff, `NIJI_FULL_PROFILE=1` so + hot_text_products. Sections marked `=== `.
* static-malloc-realloc-key-plants4: 3 plants (handoff/STATIC-MALLOC-REALLOC-KEY-plants.txt).
* Superseded: -so4/-so5 (older heads), -precheck/-precheck2 (red: audit, clippy msrv, path; fixed), -gate (ended at
  the red precheck), -plants (killed: comment-only change after it started), -nextso (base build, not a proof).

## Open
* keke fast dyn empty main ratio: not run (no role on keke). libc.so.6 allocator code is identical to next and
  libc.so.6 gains no import/export (marker local); hot_text_products' dyn count on mei is in gate2.

## Exact next step
Read gate2's `=== ` sections: startup-pair must be +0 on all five rows (exit 0), per-call rows equal in both trees,
hot_text_products green. All green: COMPLETE. Any WORSE: DO NOT LAND with the numbers (never raise a bound).
