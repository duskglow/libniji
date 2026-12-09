# LOADER-DESIGN-ANALYSIS handoff

Branch `task/loader-design-analysis`, base `ced4ee145`. Research only: the deliverable is
`docs/plans/LOADER-DESIGN-ANALYSIS.md`. No product code changed.

## Result

The loader's kernels are shared and sound: one lookup and one relocation driver serve start and `dlopen`. What is
missing is a per-object record derived once. Six findings of repeated derivation (plan section 1), measured in
section 2. Proposed: design A (LOADER-OBJECT-RECORD), C (LD-ELF-VIEW-ONCE, measurement first), and B as an option
inside LD-START-TABLE-WALKS. Owner decisions are in section 6.

## Measurements (host mei, role s1, Skylake-SP)

* Build job `loader-design-analysis-so` (`cargo xtask so`, rc 0).
* Job `loader-design-analysis-measure-2`: `handoff/LOADER-DESIGN-ANALYSIS/run.sh`, installed with
  `jobrun --script` under `~/work/LOADER-DESIGN-ANALYSIS/` with `dlprobe.c`. Log: mei `~/logs/loader-design-analysis-measure-2.log`.
  * Its count rows run `env -i` inside the measured command, so they include the launcher. Their labels print
    concatenated (a variable reused in `three()`); the row order is stock lazy, stock `LD_BIND_NOW`, libniji. The
    plan uses them only as increments.
  * The plan's table 2.1 is `counts-no-launcher.txt`: `perf stat -r 5` started under `env -i`, run by hand on mei
    after the job, same products.
* Phase shares: `phases.sh LABEL REPS` over the job's `perf record` files, run by hand on mei. perf throttled the
  `-c 2003` sampling (the absolute totals are too low), so only the shares are used.
* The first job, `loader-design-analysis-measure`, failed at once (rc 1): the script looked for `ld.so`, but the
  product is `ld-linux-x86-64.so.2`. Superseded.

## INFORMATIONAL (not this story's)

A program linked with `-Wl,--dynamic-linker=<products>/ld-linux-x86-64.so.2 -Wl,-rpath,<products>` and started by
the kernel fails under libniji's loader with "libc.so.6: cannot open shared object file". This happens with both
`DT_RUNPATH` and `DT_RPATH` (`--disable-new-dtags`); `LD_LIBRARY_PATH=<products>` works. Not investigated. It may be
a defect in the start's search with the program's own path lists, or a rule unknown to this story. Reproduce with
`dlprobe.c` on mei.

## Not to redo

* The `IRELATIVE` survey: libniji's libc.so.6 and libm.so.6 have none, and no object in the `ls`, vim, python3 or
  gdb closures has one under libniji, so finding 5 is latent.
* G1a (setlocale building the `dlopen` state) is fixed (D-27.109).

## Next step

The owner rules on section 6. Then the coordinator briefs LOADER-OBJECT-RECORD (after LD-SYMBOL-INDEX-MEMO lands)
and LD-ELF-VIEW-ONCE, and passes design B to LD-START-TABLE-WALKS as an option.
