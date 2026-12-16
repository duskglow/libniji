# HEADERS-M32-DATA-MODEL handoff

Branch `task/headers-m32-data-model` (the stacked base HEADERS-SIZE-TYPE-M32 has landed on next: sync with
`--base origin/next`). Role keke:~/w/n1 (gcc-multilib and clang-19 installed: the -m32 units run there).
After every generator change: `cargo xtask headers-gen` on keke, then `rsync -rc keke:w/n1/libc-include/ libc-include/`
and commit.

## Done
- `xtask/src/headers/datamodel.rs`: the one switch `ILP32` = `defined __ILP32__` (gcc 13 and clang-19 define it for
  -m32 and -mx32, not for x86-64: probed on keke); `compiler_type` (twins, 64-bit file types, ELF 64-bit types,
  fast64), `COMPILER_VALUES` (limits and widths from the compiler's macros), `ilp32_value` (PRI/SCN "ll" for 64/LEAST64/
  FAST64/MAX, no modifier for PTR; other wide long values sign-extended to 32 bits, anything else a generator error),
  `ilp32_intc`, `define`. emit.rs and s05.rs (`@@intc`, `@@ilp32`) use it; bits/wordsize.h.in, sys/sysmacros.h.in.
- `spec/tools/header_checks/data_model.py`: twins, limits, widths, formats, every header alone under -m32;
  gcc/g++/clang-19/clang++-19, amd64 and m32 (m32 skipped, with the reason printed, without gcc-multilib).
- xtask unit test `headers::tests::ilp32_values_follow_the_compiler_model`.
- D-X.290 records the switch, what follows the compiler and every type left on the ABI's `long` with the reason.
- Release note `docs/release-notes.d/HEADERS-M32-DATA-MODEL.md`.
- Plants `handoff/HEADERS-M32-DATA-MODEL.plants` (8, one per rule); results `handoff/HEADERS-M32-DATA-MODEL-plants.txt`.

## Decisions in force (D-X.290)
- Left on the ABI's `long` on purpose: int_fast16/32_t (+ limits, formats), register_t, off_t/ino_t/time_t/clock_t/
  dev_t and the other word-sized types, sig_atomic_t, __syscall_slong_t/__kernel_long_t, Lmid_t. Structure layouts
  and ioctl numbers stay x86-64's. link.h rejected under i386 (__int128 in La_x86_64_regs).

## Open
- INFORMATIONAL: clang -std=gnu2x with clang's <limits.h> first: our <limits.h> redefines BOOL_WIDTH
  (-Wmacro-redefined), both models; pre-existing, not this story.

## Next step
None beyond landing: jobs headers-m32-data-model-gate, -plants, -hc on keke prove the final head.
