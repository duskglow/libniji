# HEADERS-STAGE2-GAPS-R: `<sys/rseq.h>` objects and the kernel's rseq definitions (llvm-19 llvm-exegesis)

Branch task/headers-stage2-gaps-r, cut from origin/next 779c71b28, no merge. Role keke:~/w/n1. Job scripts and outputs in
keke:~/work/headers-stage2-gaps-r/ (probe.py + runprobe.sh `<run>` = the black-box probe, summ.py; fetch.sh = the
llvm-exegesis sources from the local mirror; pkg.sh + inroot.sh = the system-flavour proof; llvm.log = Yohane's
stage-2 log). Plants: handoff/HEADERS-STAGE2-GAPS-R-plants.txt.

## Method (clean room)
Stock only through the compiler: probe.py compiles one check per unit and reads the exit status. It covers every
ftm-configs.tsv configuration (time64only rejects the header), C and C++, with `<linux/rseq.h>` reachable and hidden.
Hidden means a copy of /usr/include/linux without rseq.h, bind-mounted under `unshare -r -m`. The kernel's UAPI header
gave the candidate names. llvm's BenchmarkRunner.cpp was read for what it expects.

## Decisions in force
* The three objects come from the existing visibility.tsv/typedefs.tsv rows. headers/reserved.tsv now emits them
  (`__x` names are omitted by default).
* sys/rseq.h includes `<linux/rseq.h>` when `__has_include` finds it. Otherwise, under `#ifndef _LINUX_RSEQ_H`, it
  gives stock's fallback: the 4 enumerations (`@@enum ... plain`, from enumerators.tsv), struct rseq_cs (5 members) and
  struct rseq (4 members up to flags, uint64_t), both 32/32. The template owns `rseq` and `__LITTLE_ENDIAN`: stock
  without the kernel's header shows no `__LITTLE_ENDIAN`, and with it the kernel's header defines it.
* s08.tsv uapi cell `linux/rseq.h` (P8, both include orders). header_check.py: under `--only`, a module's problems
  run when the regex matches its `problems_title`, so the plants exercise the hidden-kernel checks.
* No Rust or loader change. The layout is unchanged: the kernel's offsets in both modes, and the existing
  uapi_vs_abi test pairs the kernel's Rseq with struct_rseq.

## Proof
* Probe run p1: stock vs libniji, 3372 checks per mode, 0 DIFF with the kernel header and 0 DIFF without it.
* pkg job: the system-flavour debs of a32a57f49 (header content as at the final head) in a trixie root. Yohane's repro
  compiles in C and C++, with and without linux/rseq.h, on stock and on libniji. BenchmarkRunner.cpp compiles with the
  log's flags (clang++-19; llvm-19-dev headers; a stub config.h with HAVE_BUILTIN_THREAD_POINTER) on both, and the
  rseq block is compiled in (2 undefined __rseq_* references).
* The beside flavour is the probe's libniji tree (niji-gcc's include order).

## Open / not done
* Not checked: whether stock's declarations carry attributes visible in code generation (e.g. visibility). The types
  are identical.
* The full llvm-19 build is Aqours' check (stage 2).

## Next step
None for this story beyond landing. Aqours: rebuild llvm-toolchain-19 on the next snapshot.
