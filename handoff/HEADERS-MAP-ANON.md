# HEADERS-MAP-ANON (libniji#33)

Branch task/headers-map-anon. Fix: MAP_ANONYMOUS has a macro-spellings.tsv row (0x20, the kernel's asm-generic/mman-common.h
text), so sys/mman.h defines it outright (emit-once guard) and MAP_ANON (outright, as MAP_ANONYMOUS) can no longer loop.
Reference probe (black box, keke): both names 32 in every order of the matrix, with and without <linux/mman.h> before or
after; no warning without -Wsystem-headers; with it, no warning only for the program text MAP_ANONYMOUS 0x20 or
MAP_ANON MAP_ANONYMOUS. libniji now matches in every -w and -Wall cell and in every -Wsystem-headers cell without kernel headers.

Checks: s07.d/50-map-anon-order.py (the matrix, the reference's expected column); aliases.py order (every
macro-aliases.tsv pair, both orders, both sides, 84 headers, about 3 s at 16 jobs).

Open: 252 (pair, order) rows still fail (program defines the target as the alias first). Every target is kernel-spelled
(41 names: ADJ_*, B9600/B19200/B38400, O_CLOEXEC, F_*LK64 targets, PT_/DT_/SHT_LO*, PF_PPPOX, PF_TIPC, RLIM_INFINITY, ...).
They are listed in spec/tools/header_checks/aliases-order-known.tsv (shrink-only). Next step: a follow-up story that gives
each of the 41 targets its kernel spelling in macro-spellings.tsv after a -Wsystem-headers spelling probe against the
reference (as MAP_ANONYMOUS here; a source - row where the reference's text differs), regenerates, and empties the list.
Do not redo: the reference matrix (in the fragment), the cause analysis (kernel-spelled under #ifndef).
Not verified: mesa's rtasm_execmem.c itself was not compiled (its construct is the matrix row MAP_ANONYMOUS as MAP_ANON).
Seen, not mine: sys/mman.h then <linux/mman.h> under -Wsystem-headers -Wall -Wextra gives 28 warnings with libniji
against 13 with the reference (PROT_*, MAP_TYPE, SHADOW_STACK_SET_TOKEN redefined: other kernel-spelled names).
