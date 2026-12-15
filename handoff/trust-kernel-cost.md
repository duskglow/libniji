# TRUST-KERNEL-COST-BISECT (planning; findings only), branch task/trust-kernel-cost-bisect

Head: dcddc0158 (findings). Output: docs/plans/TRUST-KERNEL-COST.md (scripts and raw outputs in docs/plans/TRUST-KERNEL-COST/). No product change.

Finding: the +14.5k kernel instructions per plain dynamic start are **two extra VMAs from layout luck**, not trust
code:
- libc.so.6: head's text segment is 0x1c0 bytes smaller and ends a page short of the 64 KiB-aligned rodata. libniji's
  ld.so leaves that page of its reservation as a `PROT_NONE` VMA. Base's text happened to reach the rodata start.
- ld.so: head's start-path code grows ld.so text by 0x2580, which shrinks the free gap between ld.so's text and
  rodata from 16 KiB to 8 KiB. A 6,928-byte anonymous mmap that merged inside the gap now lands beside the
  `MAP_STACK|MAP_NORESERVE` map and does not merge.

Proof: header-only patches of copies (`phpatch.py`, no instruction changed) close each gap. With both closed, head =
base within the floor (+0.9k, floor ±2k, 15 paired rounds). Cache-reading start (prefix install in `unshare -r -m`):
head +30.0k over base; with the gaps closed +2.6k kernel / +349 user, which is the cache path's own cost.

Decisions in force: none new. Recommendation for a maintainer ruling: close in-image segment gaps by construction,
keeping the gap non-executable (option (a) in the doc).

What not to redo: object swaps between builds are refused by the NIJI_PRIVATE build tag. Reverting time.rs or trust.rs
alone does not compile (the `Who` API couples them). shiki's load (15-30) needs 15 rounds and paired medians;
3 rounds are not enough. The work tree on shiki is ~/work/TKCB (combos in c/, programs in p/).

Open: kernel symbols are hidden on shiki (`kptr_restrict=1`), so the per-VMA cost (non-additive: +13k for the first,
less for the second) is not split by kernel function.

Next step: owner ruling on the fix option. Then a story that implements it, verified by an equal VMA list across
builds (ASLR off) and the two tables in the doc.
