# STATIC-MALLOC-INTERNAL-4 (handoff): DO NOT LAND, evidence for the RETHINK

Branch `task/static-malloc-internal-4` (stacked on -3, ec538ceae), code head c42f22f11; final head: the commit
adding this note and the report. Role shiki:~/w/sh4. Rulings in force: #7583, #9467; coordinator note #10210
(0 added instructions on both start paths under the existing bounds, else DO NOT LAND; the chain stops and a
RETHINK for a link-time decision follows).

## The -3 CI red (dynamic empty main): cause found and fixed
`csys/src/adapter/runtime.c` (compiled once for both products) refers weakly to libc.a's own names
`__niji_libc_{malloc,calloc,realloc,free}`. In libc.so.6 they stayed as four `WEAK DEFAULT UND` dynamic symbols
with `R_X86_64_GLOB_DAT` relocations: the loader looked each up and failed on every dynamic start.
Fix (c42f22f11): `forward_defsyms` (xtask/src/so.rs, both libc links) defines the four as 0, so they bind in
the link; `check_no_static_unwinder` now also rejects any of the four in libc.so.6's dynamic symbols. D-X.156
amended. Plant `no-defsym` (handoff/STATIC-MALLOC-INTERNAL-4-plants.txt) written, NOT run (see Jobs).
Tried and dropped: moving the check into machine/unwinder.S's two forms (D-22.21). The xtask-assembled libc.a
member runs in the static start-up trace but cannot join the traced hot group: STARTUP-TEXT-WINDOWS broke.

## Measurements (shiki, Xeon E5-2697 v3; next 762175bc6; merged = `git merge-tree` of next and the branch)
| tree | dyn empty main user instr (fast) | libc.so.6 own-name imports | startup_instr_c (startup-pair, 3 runs) |
|---|---|---|---|
| old base 70c0bf170 | 170552 | 0 | - |
| next | 148240 | 0 | 2264 |
| next + -3 (ec538ceae) | 150407 (+2167) | 4 | - |
| next + -4 (c42f22f11) | 148097 (-143) | 0 | 2266 (+2, WORSE) |
startup-pair on the -4 merge, the other rows: printf 59364 -> 58895, setloc 54826 -> 54353, wctype 55301 -> 54833
(about -470 each, not analysed), kinstr_c -314 (median; not gated). 13/13 layout contracts hold on the -4 merge.

## Why the static start cannot reach 0 in this design
Even an empty static program allocates at exit: the trace's `true` mode on next already runs
`each_stream<flush_all>`, `stdio::parts_first_use`, `stdio::new_slot` and `heap::rust_alloc`, so a standard
stream's slot is made. On the branch that first allocation finds the fast path closed (undecided) and runs
`rust_alloc_closed` -> `settle_cold` -> `niji_link_family_replaced_static`, and `runtime::start` pays the
`defer_route_static` store. A decision made when first needed therefore runs in every static process.

## For the RETHINK (link-time decision)
* In a static program the answer is fixed at link time. One shape: `RESERVE_LAST`'s initial value carries an
  absolute-symbol bias (0 in libc.so.6 by `--defsym`, as done here; set by a libc.a-only member), so no start
  store and no check. Whether a member can tell "the program defines malloc" with no code is the open question.
* Or stop the empty program's exit-time slot set-up (flushing a standard stream never used needs no slot); then the
  decision would run only in programs that use stdio or allocate. That is a separate stdio gain on next too.
* Keep: the defsym + libc.so.6 check from c42f22f11 (any design that refers weakly to the own names needs it).

## Jobs
* shiki static-malloc-internal-4-static: clippy and `cargo xtask static` on the final head (the hand-back's JOBS).
* shiki static-malloc-internal-4-counts: evidence, the -4 merge's numbers above (rc 1 = startup-pair WORSE on
  startup_instr_c); not in JOBS (§8: its rc 1 is the finding).
* Baselines and superseded runs (labels outside the story prefix; ran outside the role): smi4-dyn-next,
  smi4-dyn-base, smi4-dyn-merged (-3 merge), smi4-pair-merged2 (unwinder.S attempt, STARTUP-TEXT-WINDOWS broken),
  smi4-pair-merged3 (conflicting merge, xtask did not compile).
* Gate and plants: not run (refused labels smi4-gate, smi4-plants; then not restarted because of DO NOT LAND).

## Exact next step
None on this chain (coordinator #10210): RETHINK for a link-time decision, from the notes above.
