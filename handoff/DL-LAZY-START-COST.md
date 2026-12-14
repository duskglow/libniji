# DL-LAZY-START-COST handoff (leg 4, DL-LAZY-START-COST-2)

Branch task/dl-lazy-start-cost-2 (the same history as task/dl-lazy-start-cost, plus leg 4). Merge base 567155013
(origin/next). Final head: see `git log -1`.

## What changed (legs 1-3, kept)
- crates/ld/src/reloc.rs: pass 1 is 451aaee3d's code again (`pass1` / `pass1_entries`, `const LAZY = false`).
  `relocate_first` decides lazy binding once per object, only after pass 1 failed: `Err(Undefined) if
  binds_lazily(&o)` -> `#[cold] pass1_lazy` (RELA + JMPREL again, not RELR), whose `LAZY = true` copy sends an
  entry's error to `unresolved_slot`. Pass 2: `pass2_walk` + `while let Err(e) = walk { unresolved_slot(..)? }`.
- crates/ld/src/elf.rs: `Relas::just_read`, `Clone` by hand. xtask/src/startpair.rs: user/kernel split line.
- hot_text_bounds.tsv: DYN_START_RATIO Zen 1 row 13467/12278 (measured + 5).

## Leg 4 (this run)
- Tidy-up, 4f83aa282: story id removed from a comment, long lines wrapped (reloc.rs, startpair.rs), two rows in
  validation/code-health-accepted.tsv (grown_fns pass1_entries; huge_files elf.rs). Precheck health: ok.
  ld.so `.text` before and after is byte-identical (Haswell-EP build; only 15 `.rodata` bytes, panic-location line
  numbers, differ), so the counts below still hold. An inlined helper for the LAZY error arms was tried twice and
  dropped: pass1 became 10131 or 10083 bytes (base 10100) and 2491 disassembly lines changed.
- gate8 (keke, leg 3's head) was red on three xtask transcripts tests only: "libc-by-path.so: NIJI_PRIVATE build tag
  differs from the dynamic loader's" (target/niji-test links). The fork test passed. The role had just run forkbase
  (the merge base) before gate8, so a stale target/niji-test is the likely cause. Not proven; not this code.
- forkrep moved to SUPERSEDED (coordinator: fork-trace harness flake, #12564, #12525, FORK-TRACE-FOLLOW-FLAKE).

## Counts (legs 2-3; kit execcount, ASLR off, min of 101 x 2 rounds)
Zen 1: pie0 base 451aaee3d 114281 / next 114450 / fix 114116; pie3 174498 / 174725 / 174337; time 122232 / 122404
/ 122072. Skylake-SP: pie0 114725 / 114894 / 114560; pie3 175107 / 175334 / 174946; time 122647 / 122819 / 122487.
Why fix < 451aaee3d (#12562): not analysed per commit. reloc.rs's walks at the fix are 451aaee3d's (pass 2's loop
is the same code; pass 1 adds only the never-taken `LAZY` copy). The restructure removed the per-entry
`lazy_or` / `one_or_lazy` wrappers (about 330 instructions against next). So the other -160 comes from outside the
relocation walks, in the 191 commits from 451aaee3d to 567155013.

## Jobs (this leg, shiki unless named)
dl-lazy-start-cost-2-gate, dl-lazy-start-cost-2-plants (results: handoff/DL-LAZY-START-COST-plants.txt).
Superseded: keke dl-lazy-start-cost-forkrep, -gate7, -gate8 (above).

## Exact next step
None if the jobs above are green. Open: the `*`, Skylake-SP and Haswell-EP DYN_START_RATIO rows are not tightened.
