# HEADERS-ALIAS-KERNEL-SPELLING (ruling #11780; follows HEADERS-MAP-ANON, libniji#33, landed)

Branch task/headers-alias-kernel-spelling (stacked on task/headers-map-anon, which is now in next). Code head
e2cce0e24 (handoff commit on top). Fix: every name of a macro-aliases.tsv pair that the reference defines outright gets
a macro-spellings.tsv row, so the generator defines it outright under the emit-once guard (kernel-spelled names
otherwise stay under #ifndef and loop with their alias). F_GETLK/F_SETLK/F_SETLKW are one headers/macro-groups.tsv
group keyed on F_GETLK. aliases-order-known.tsv (252 rows) is removed and aliases.py has no allowance. Decision:
D-X.256.

Evidence (black box, keke; probe scripts in the story's work directory, not in the tree): a matrix over the 253
(header, alias, target) triples of the old known list plus sys/mman.h MAP_ANON, preludes none / X as Y / Y as X / both /
Y as its decimal / Y as the kernel's text / X as the kernel's text; the kernel header absent, before, after; a postlude
of Y as the kernel's text. Before: 2567 cells differ on the pair; after: 0 of 5086. Spellings: a redefinition probe
(`#define N <candidate>` after the header, no warning = token-identical); only names and warning presence are read.

Decisions in force: kernel text where the reference's equals it; else the reference's text the probe found; for
O_CLOEXEC, RLIM_INFINITY, S_IRUSR/S_IWUSR/S_IXUSR and _NSIG no literal candidate matched, so they use a text that is
neither the kernel's nor the decimal. mman: sys/mman.h then linux/mman.h 14 = 14 redefinitions, the reverse 13 = 13,
name for name; s07.d/50-map-anon-order.py compares both orders and the fcntl.h/asm-generic/fcntl.h pair live.

Leg 2 (gate reds of leg 1, all fixed):
- h2ph: PROT_NONE `0x0` and PT_HP_TLS `(PT_LOOS + 0x0)` (the reference-matching texts) lose their value in h2ph,
  which writes any all-zero hex literal as `0x` (probed: no token-identical spelling survives). Probe: the .ph files
  h2ph makes of the reference's <sys/mman.h>/<elf.h> define neither name either. h2ph.py counts a hexadecimal zero as
  an h2ph limit (like sizeof, escaped chars), self-test case FIX_HEXZ; release note says what h2ph users see.
- headers/macro-groups.tsv sorted by key (F_GETLK before L_SET); release-notes fragment given its front matter.
- plants test a_timed_out_step_leaves_no_process_of_its_group passed alone (gate-1 failure was load).
- mesa 25.0.7 src/gallium/auxiliary/rtasm/rtasm_execmem.c compiles (-fsyntax-only, meson's Linux defines) against
  libc-include + kernel UAPI only: 0 errors, the same warnings as against the reference with and without
  -Wsystem-headers (MAP_ANONYMOUS redefined in the system header + one mesa-own warning); MAP_ANONYMOUS 0x20 and
  MAP_ANON MAP_ANONYMOUS on both sides.

Not covered: whole-unit warnings for other names when a kernel header meets a libc header (about 2000 matrix cells,
names outside the pair: INADDR_*, SIG_*, O_*, ...). The same method applies per header pair; a follow-up story.
Do not redo: the matrix, the spelling oracle, the mesa compile, the h2ph probe.

Jobs (keke): gate headers-alias-kernel-spelling-gate-3, plants headers-alias-kernel-spelling-plants-3 (5 plants, plants2.txt
in the story's work directory; rows in handoff/HEADERS-ALIAS-KERNEL-SPELLING-plants.txt). Superseded: -gate (leg 1 reds), -gate-2 (stopped for the record
commit), -plants (4/4, older head), -plants-2 (5/5 on 836c689f9).
Next step: land after HEADERS-MAP-ANON (in next).
