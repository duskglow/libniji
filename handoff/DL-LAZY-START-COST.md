# DL-LAZY-START-COST handoff (leg 1)

Branch task/dl-lazy-start-cost, merge base 567155013 (origin/next). Commits:
- 0efdf3a4a reloc.rs: pass 1 and pass 2 entry walks (`pass1_walk`, `pass2_walk`) are again the plain 451aaee3d loop
  bodies (`let t = t?;`, `one(...)?`). Per table, `while let Err(e) = walk(&mut rs, ..) { unresolved_slot(.., &rs, ..)? }`:
  the cold `unresolved_slot` decodes the entry the walk stopped on (`Relas::just_read`, elf.rs: the entry before
  `off`) and either leaves a lazy JUMP_SLOT, so the walk resumes past it, or returns the error. `lazy_or` and
  `one_or_lazy` are gone. (Does not build alone: e1a9294ff fixes `just_read`.)
- e1a9294ff startup-pair prints `startup_kinstr_c split (medians): user .. kernel ..` (`kernel_split`, unit test
  extended in `a_flip_alone_passes...`) and a line saying its programs are static. Also fixes `just_read`.

## Premise check (flag #12536, info)
startup-pair's cbench_startup is linked STATICALLY for libniji, so its user rows were +0 and the +222 in
startup_kinstr_c was kernel. The real gap is that no dynamic row is counted there. The step-3 change prints the
split and the static-only note.

## Counts so far (Zen 1, keke, kit execcount, ASLR off, 2 rounds x 101, min; script ~/work/DL-LAZY-START-COST/counts.sh)
- base 12-13.1 (451aaee3d) pie0 114677, pie3 175104 (60 faults), time 122628
- head 12-14.1 (40f3a29e1) pie0 114878 (+201), pie3 175363 (+259, 59 faults), time 122832 (+204): finding reproduced
- fix (e1a9294ff, NIJI_FULL_PROFILE=1 on keke, crt1 from head): pie0 115350, pie3 176057, time 123326. NOT comparable:
  a different build (host, recipe, trace/product cache). The control is running: `dl-lazy-start-cost-ctl` builds
  origin/next (copy of ~/wl/src/567155013..) the same way, then `dl-lazy-start-cost-counts5` counts base/head/ctl/fix.
  Judge fix against ctl (same recipe): the bar is fix <= ctl - ~201 (i.e. back to the base's code cost).
- The fast-profile build (counts2) read +11k: the role's default `cargo xtask so` is not the snapshot's profile.

## Jobs (keke)
- dl-lazy-start-cost-gate: affected --run + FULL_PROFILE so + hot_text_products on e1a9294ff (started after counts3).
- dl-lazy-start-cost-ctl -> dl-lazy-start-cost-counts5 (chained).
- SUPERSEDED: counts (compile error), counts2 (fast profile), counts3 (tar of missing crt1), counts4 (no control).

## Exact next step
1. `~/bin/jobwait dl-lazy-start-cost-counts5` on keke; grep `^COUNT` in ~/logs/dl-lazy-start-cost-counts5.log.
   If fix > ctl - 150 on any row, the walk restructure did not remove the cost: compare `objdump -d` of ld.so's
   pass1 (libniji's own products) between ctl and fix.
2. Skylake-SP (mei): lab_copy `work/DL-LAZY-START-COST/{counts.sh,fix-products.tgz,ctl-products.tgz}` keke -> mei;
   run counts.sh nobuild with RAM dir /mnt/zram/claude/DL-LAZY-START-COST/counts-skl-1 (K path exists on mei).
3. Read the gate log's `dynamic empty main, release, AMD EPYC 7551` ratio line; tighten
   `DYN_START_RATIO/AMD EPYC 7551 32-Core Processor` (crates/core/tests/data/hot_text_bounds.tsv) to the measured
   ratio + 2 with a history comment (both columns, if both measured), so +200 user instructions (~+24/10000) fails.
4. Plant file handoff/DL-LAZY-START-COST-plants.txt: a per-relocation lazy check put back in pass1_walk, e.g.
   `lazy-per-entry | crates/ld/src/reloc.rs | lit:            if let Some(t) = quick { ==>            if core::hint::black_box(r.kind == RelocKind::JumpSlot) && binds_lazily(o) { core::hint::black_box(img.lazy_words(i)); } if let Some(t) = quick { | NIJI_FULL_PROFILE=1 cargo xtask nextest --test hot_text_products init_dynamic_empty_main | msg:the interpreter's or libc.so.6's start-up grew`
   (check `lit` occurs once; check the nextest filter form). Run through `cargo xtask plants` (developer-flow step 5).
5. Final gate on the final head, then report JSON + hand-back (JOBS: gate, plants, counts).
