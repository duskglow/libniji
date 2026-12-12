# TRUST-VERDICT: TF-1 of TRUSTED-FILES-DESIGN

Id: TRUST-VERDICT
Kind: code
Size: S
Stacks-on: -
Premise: docs/plans/TRUSTED-FILES-DESIGN.md (D-X.253 proposed; owner rulings R1-R6 in its section 8 decide whether this story runs as written). Design section: 6 item 1, 3, 4.
Clean room: kernel interfaces from their documentation only; no other C library as reference.

## The change

One pure policy `verdict(facts, who) -> Use | Ignored(Reason)` in a crate without system calls (next to ld/src/exec_list.rs; `exec_list::trusted` folds into it): regular file; owner root, the loader's owner (lazy query, asked only when the owner is neither root nor the real user), or the real user outside a secure process; `mode & 0o022 == 0`; the kind's size bound. One boundary helper `open_trusted(kind, path)` (openat, fstat, verdict, map) returning Absent | Ignored(reason, identity) | Mapped(view, identity). Add an `xtask static` check: no `open_whole`/`Mapper::map` on a constant system path outside the helper (allow-list rows for today's callers until TF-3/TF-5 move them).

## Proof

Unit table over type, owner, mode (ACL-mask group bit included), secure/plain; plants on each clause.
Plants through `cargo xtask plants` on each new clause.

## Cost

None: no reader switched in this story.
