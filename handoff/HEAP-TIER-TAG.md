# HEAP-TIER-TAG: the tier_fns_untagged note for Heap::alloc_small_failed

Branch `task/heap-tier-tag` (from next 2411de3c4). Build role shiki `~/w/sh5`. Plants file:
`handoff/HEAP-TIER-TAG-plants.txt`.

## What and why

- Cause: a landing race. `Heap::alloc_small_failed` was added by the cross-class spill (D-3.34). That change landed
  on next at 297139c66 (12-11 23:09:46Z), one second before the code-health ratchet landed at 28c9da606
  (23:09:47Z). The ratchet's `baseline` rows in `validation/code-health-accepted.tsv` were made on a base without
  the function, and the spill branch could not see the rule. While `ratchet::ENFORCED` is false the per-site rule
  only prints a note, so nothing went red and every precheck since has carried it.
- Function or check: the function. It is a second path to one job, the cold, out-of-line side of `alloc_small`'s
  refill, which is the case the rule (CONTRIBUTING.md "Code health") targets. The `small` in its name is the size
  class, but the TIER tag is right whichever word matched. The check is unchanged.
- Fix: `// TIER(Heap::alloc_small): its cold side; cbench_malloc rows +0.0 instr/call, a spilled malloc 655
  (D-3.34).` sits between the doc comment and `#[cold]`. The numbers come from HEAP-ADDRSPACE-RECHECK-5's
  measurements on Zen 1: every cbench_malloc row was +0.0 instr/call against next, and one spilled malloc took
  655.06 instr against 71.06 on the class's own slab.
- No accepted row was added: a row would hide the site, while the tag records the reason in the code where it
  applies.

## Proof

- Plant `untag` changes `// TIER(Heap::alloc_small):` to `// Heap::alloc_small:`. Its command is
  `cargo xtask health --list tier_fns_untagged` with grep; it fails when cargo fails or when the site is listed.
  `cargo xtask health --base` and `static`'s `health-sites` can't be used: the first needs `.git`, which synced
  plant copies lack, and the second exits 0 until ENFORCED.
- Gate: direct tier on shiki.

## Open / next

- When D-X.233 switches to red, next has to be clean first. After this lands, check
  `cargo xtask static` on next for any other per-site note left by a branch that landed alongside the ratchet.
- Nothing here to redo.
