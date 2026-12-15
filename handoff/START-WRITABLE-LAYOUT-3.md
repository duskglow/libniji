# START-WRITABLE-LAYOUT-3

Branch task/start-writable-layout-3 (on task/start-writable-layout-2). Role shiki:~/w/sh4.

Step 0: clippy and static clean on the inherited head.
Instruction bound (coordinator #12732), on shiki (Haswell-EP, E5-2697 v3; keke not my role), 5 runs each, all identical:
merge base 6b761cb1e 13132, origin/next d383f70a2 13157, this head 13129, bound 13655. Not over anywhere on shiki; this head is the lowest.
The keke medians were not taken (no role there): the coordinator can rerun hot_text_products::init_dynamic_empty_main_stays_within_its_instruction_bound there.

Gate 1 (start-writable-layout-3-gate): one red, heap_meta_products::a_large_pair_alone_takes_no_locked_instruction (9.2e15 per pair).
Cause: tests/oracle heap_large_locked.c subtracted two u64 counts; noise making the 1000-pair count exceed the 3000-pair count wrapped. Passes alone 3/3 on all three trees.
Fix: signed difference (a lower count is no evidence of atomics). Plant is equivalent (noise cannot be forced).

Not redone: layout work (floor per #12644/#12701). Next step: none beyond the gate.
