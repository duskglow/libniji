# EXECCOUNT-PATH-NORMALISE: premise gone (COUNT-ENV-LENGTH fixed backlog #56 on 12-08)

Branch `task/execcount-path-normalise`, from origin/next 611a2680a. Role shiki `~/w/sh4`. No code change: this
branch carries only this note and the report.

## Premise check

Backlog #56 (11-20): an execcount start-up pair across two trees whose product paths differ by 16 characters read
166-586 instructions apart. COUNT-ENV-LENGTH (259d737dd, on next and main since 12-08) measured and fixed this
cause (handoff/COUNT-ENV-LENGTH.md: "#56 is the inputs"). The counter is now `tools/snapshot/kit/execcount.c`:

- normalised: argv is `{"prog"}` and the program runs through `execveat(9, "", ..., AT_EMPTY_PATH)`, so argv[0] and
  AT_EXECFN no longer carry the path;
- refused: `--pair` exits 6 before anything runs when the LD_LIBRARY_PATH or PT_INTERP lengths differ (the loader's
  own work on them, which no padding removes); single runs print `libpath_len` and `interp_len` on each line.
- Test `execcount_normalises_or_refuses` (`xtask/tests/snapshot_validate.rs`); plants in
  `handoff/COUNT-ENV-LENGTH-plants.txt` (6 of 6 caught, including removing each refusal).

The other two-tree tools:

- `cargo xtask startup-pair` links static programs with no PT_INTERP and no LD_LIBRARY_PATH, under one root
  (`target/niji/bench/pair/{base,head}-pad<k>/`, equal length). `cbench_startup` fixes argv[0], the environment
  and AT_EXECFN.
- `wl_count.sh` and `wl_percall.sh` take both sides from `~/wl/products/<40-hex sha>[-release][-dyn]` with one
  profile and one link per run, so the paths have equal length by construction.

## Proof (shiki, the branch head: next 611a2680a plus this note, fast products, ASLR off, 101 runs)

- `execcount-path-normalise-demo-pair-4` (rc 0; same figures in the earlier `-demo-pair`, `-2`, `-3`): libniji products copied to `/dev/shm/.../p` (42 bytes) and
  `.../p0123456789abcdef` (58 bytes, +16), plus `.../q` (42 bytes):
  - single runs: p 149,112, long 149,483 (+371; the lines show `libpath_len 42/58 interp_len 48/64`), q 149,112;
  - `--pair p long`: `execcount: refused: the LD_LIBRARY_PATH lengths differ (42 and 58 bytes)`, rc 6;
  - `--pair p q`: A 149,112 = B 149,112 (min and median), rc 0.
- `execcount-path-normalise-gate-3` (rc 0): `cargo xtask affected --run` (`affected: ok`), then `cargo test -p xtask --test snapshot_validate -- execcount`; the counting
  part ran (it was not skipped).

## Open (not this story's)

- The snapshot kits on the hosts still compile their own copy of execcount. RELEASE-SNAPSHOT-1209A did not adopt
  the repo counter ("not NEEDED; report OPTIONAL"). Until a kit adopts it, a kit's single-form COUNT lines still
  carry the path. This is step 1 of COUNT-ENV-LENGTH's next steps, for a snapshot agent.

## Do not redo

The premise search above, and COUNT-ENV-LENGTH's sweep.
