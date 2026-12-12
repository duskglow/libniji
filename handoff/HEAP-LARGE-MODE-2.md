# HEAP-LARGE-MODE-2: where the Shared large path's extra instructions go (profile, no code change)

Branch `task/heap-large-mode-2` = `task/heap-large-mode` (6a736ee3a) + this note and report. The parent chain
(EBC-MODE-TYPES) is on next; D-22.38 in force. Read `handoff/HEAP-LARGE-MODE.md` first.

## Method

keke (Zen 1, EPYC), role n4. Base = 1ff4cfa16 (before the mode change), head = 6a736ee3a. Two probes (scratch, not in
the tree): `probe count` = per-pair locked operations (raw 0x0c25: event 0x25, unit masks 0x04 + 0x08) and
instructions, user space, difference of a 3000- and a 1000-pair loop, 3 runs; `stepper` = exact per-address count
of every user instruction of 10 pairs (ptrace single-step, ASLR off), mapped to `libc.so.6` symbols with `nm`.
Jobs `heap-large-mode-2-prof-1` (base, head) and `heap-large-mode-2-prof-2` (the inline attempt below).

## Counts (perf, 3 runs; locked / instructions per pair)

| row | base | head alone | head with one idle thread |
|---|---|---|---|
| malloc+free 256 KiB | 4 / 418 | **0** / 418 | 4 / 426 |
| malloc+free 1 MiB | 4 / 439 | **0** / 439 | 4 / 447 |
| malloc 192 KiB, realloc 2 MiB, free | 19-21 / 1140-1158 | **0** / 1123-1141 | 21 / 1174-1188 |
| malloc+free 64 B | 0 / 120 | 0 / 120 | 0 / 120 |

glibc on the same host: 0 / 365, 0 / 365, 0 / 516, 0 / 144; with a thread 4 / 390, 4 / 390, 6 / 549, 0 / 144.
The perf rows run with ASLR on; the realloc row varies run to run (table probe lengths depend on addresses).

## Where the Shared cost goes (step traces, exact, per pair)

- **256 KiB and 1 MiB pair, +8.0** (427.2 -> 435.2 and 427.3 -> 435.3 steps): `alloc_slow` +4 and `free_slow` +4.
  Each is the mode read at the large path's entry (`with_mode!`): `lea ALONE(%rip)`, `movzbl`, `test`, `je`. The
  body, `alloc_large<Shared>`, is 113 instructions as before; `free_large<Shared>` inlined in `free_slow` differs from
  the base only in register names. No outlined body or extra call on this row. Alone: 427.2 = 427.2.
- **Realloc growth, +34** (1143.6 -> 1177.6): the two entry reads (+8); `map_large<Shared>` +4 (register allocation
  and block order around the unlock; no call or lock added); `resize_slow` + `remap_large<Shared>` 131 + 170 = 301
  against the base's `resize_slow` + `large_slot` + `large_gen` 219 + 52 + 8 = 279 (+22): LLVM inlines
  `remap_large<Alone>` into `resize_slow` but outlines `<Shared>` (6 pushes, 6 pops, call, ret, and the mode read),
  with `large_slot` inlined into it. Alone: 1143.6 -> 1126.6 (-17).
- **Why the read is 4 instructions, not 2:** `ALONE` is a static of `niji_rt`, and the readers are generic code
  instantiated in `niji_boundary`. The stable compiler reaches another crate's static through the GOT (the same
  behaviour D-X.140 records), and the linker relaxes that to `lea` + load. Direct access would be
  `cmpb $0, ALONE(%rip)` + `je`. The C entries pay the same on every call: `malloc_general` and `free_general` read
  the debugging word as `lea` + `mov 0x30(%rcx)` + `test` + `jne`. `libc.so.6` has 17655 relaxed GOT calls
  (`addr32 call`) in 904295 instructions; `ld.so`, built with `-Crelocation-model=pie`, has 0.

## Tried and reverted

`#[inline(always)]` on `remap_large` (job `heap-large-mode-2-prof-2`): realloc growth was worse in both modes (Shared
1177.6 -> 1192.6, Alone 1126.6 -> 1157.6). LLVM then outlined `large_find` (+51 as a call). The large pairs did not
change. Reverted: do not redo it.

## libc.so.6 .text split (#11029; base 1ff4cfa16 vs head 6a736ee3a, `nm -S` function bytes)

Function bytes +29800 (`.text` +29376). `niji_rt::heap` functions: **+3962**. `free_slow` +1014 (both
`free_large` copies inlined), `remap_large<Shared>` 919 (outlined; `resize_slow` +21), `drop_large` +856,
`alloc_large` +825, `map_large` +647, `unmap_large` +358, `alloc_slow` +90, `trim` +32, `stats` -747, `large_gen`
-53. Functions with a mode instantiation: +3605. The remaining ~25.8 KB is inlining decisions that moved in code the
stack does not touch by mode (600 changed functions: netdb/nscache -6350, mb_compat +4910, utmp/users +2547, other
+24731). It was not split further.

## Rulings asked (report)

1. Accept the Shared +8 per large pair (two mode reads). The alternative is no mode on this path, which gives back
   the single-thread gain of 4 locked operations per pair.
2. A systemic story: direct (non-GOT) access to libniji's own non-exported statics in `libc.so.6`. It would halve
   every mode read and save one instruction on every malloc and free entry (the debugging word). Exported data
   (`stdin`, `environ`, ...) must stay GOT-indirect for copy relocations.
3. Accept the realloc growth +22 (an LLVM inlining split; forcing it measured worse). The row is dominated by
   `mremap` and its faults (21.5 us per growth on kotori, EBC-MODE-TYPES timing), so +22 instructions is under 0.1%.

## Exact next step

The coordinator rules on the three items above. With rulings 1 and 3 accepted, the branch lands as it is: its
library code is the parent's (EBC-MODE-TYPES, on next), and its tests and plants are HEAP-LARGE-MODE's.
