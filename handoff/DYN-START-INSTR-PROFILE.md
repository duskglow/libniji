# DYN-START-INSTR-PROFILE: why dynamic starts cost more than the reference, and the name-hash cut

Branch `task/dyn-start-instr-profile` from origin/next dc4cb6ded; one commit (code + docs). Role shiki `~/w/sh3`.
Attribution: `docs/plans/DYN-START-INSTR-PROFILE.md`. Decision D-27.115. Plants: `handoff/DYN-START-INSTR-PROFILE-plants.txt`.

## What was found (premise challenged, #10329, accepted)
* The per-program ratios of the nightly table are an environment effect. Without locale variables every program is
  1.38-1.56x (printf too); under `C.UTF-8` libniji is cheaper (0.70-0.98); under `en_US.UTF-8` the coreutils hide
  the loader surplus behind the reference's dearer locale path. The kit's gawk needs only libm and libc: DT_NEEDED
  count is not the driver there (the distribution's gawk, with gmp/mpfr/readline, is: loader 1.93M vs reference 959k).
* Nightly env: its values (glibc gzip 206k) match none of the envs measured exactly; closest is `LANG=en_US.UTF-8`
  without `LC_CTYPE` plus a job-sized environment (inferred: the timer's ssh session passes LANG only; an interactive
  session also passes `LC_CTYPE=C.UTF-8`: gzip 264k/291k). Not proven; a one-line `env` dump in wl_kits.sh's
  per-start step would settle it.
* PERF-GAPS-1210's invalid dynamic rows: `LD_LIBRARY_PATH` set around `perf` makes perf (glibc-linked) load libniji's
  libc.so.6 under the host loader: the host loader's assertion text, the program never runs. Use `--library-path`.
* Split (gzip, no locale vars, exact sstep trace on Zen 1, 611a2680 kit): loader 219.9k, libc 15.9k, program 1.3k;
  reference (sampled, object level): loader ~123k, libc ~42.5k. Loader phases: relocation 154k (70%; lookup 100k,
  name hash 19.5k), per-object views 40k, mapping 18.7k, entry/self-relocation 12k. ~1,170 per symbolic relocation.

## The cut
`name_hash` in `crates/ld/src/elf.rs`: 8 bytes per step (zero-byte mask, lane-parallel polynomial, `33^n` advance).
A/B on shiki (Haswell), distribution programs via `--library-path`, median of 9: gzip -3.0%, printf -3.1%, bash -2.8%,
ls -3.2%, gawk -3.6%, true -2.9% (no locale vars); -1.95%..-3.5% under en_US. Faults +-1..5, no direction (no ld.so
layout trace yet, §9). Jobs `dyn-start-instr-profile-ab-3` (before lint-only edits), `-ab-4` (final head: gzip -3.1%,
printf -3.1%, gawk -3.7%, bash -2.9%, ls -3.2%, true -3.0%; faults +1..+3 on 5 of 6 rows without locale vars: RULING asked).

## Not done / next
* Kit on current next done (keke job `dyn-start-instr-profile-kits`, job env; numbers in the doc section 1). Not done:
  a per-start kit run with a fixed, recorded environment.
* Ranked follow-ups (doc section 4): (1) `quick_target`'s ~330 straight-line instructions per lookup (456-byte frame);
  (2) per-object views 40k fixed (tables read up to three times); (3) mapping 18.7k.
* Do not redo: the sampled split needs period >= ~40k on these hosts (8000/s limit: 32 samples per tick), and a
  per-process counter never reaches a period above the process's own instruction count.
* Kit scripts (scratch, not in tree): sstep.c/attr.py from handoff/LD-LOOKUP-RETHINK/kit; hist.py (per-instruction
  counts of one function from an sstep trace) is worth adding to that kit.
