# HEADERS-M32-DATA-MODEL handoff (leg 1 -> refresh)

Branch `task/headers-m32-data-model`, stacked on `task/headers-size-type-m32` (not landed: sync with
`--base origin/task/headers-size-type-m32`). Head: the commit after 70d9a711d (WIP code commit + this note). Role keke:~/w/n1.
After every sync: `cargo xtask headers-gen` on keke, then `rsync -rc keke:w/n1/libc-include/ libc-include/` and commit.

## Done (70d9a711d)
- `xtask/src/headers/datamodel.rs` (new, the one place): `ILP32` = `defined __ILP32__` (gcc 13 and clang-19 define it
  for -m32 and -mx32, not for x86-64: probed on keke); `compiler_type` (moved from typedefs.rs; dead `n == name` guards
  removed: review note 2) now also maps quad_t/u_quad_t, u_intN_t, the 64-bit file types (__off64_t, __ino64_t,
  blkcnt64/fsblkcnt64/fsfilcnt64/rlim64, loff_t, __suseconds64_t, public twins), int_fast64_t/uint_fast64_t and ELF
  Xword/Sxword/Elf64_Addr/Off/Relr to __[U]INT64_TYPE__; `COMPILER_VALUES` (limits from __SIZE_MAX__ etc., widths from
  __*_WIDTH__); `ilp32_value` (PRI/SCN: 64/LEAST64/FAST64/MAX "ll", PTR no modifier; other long/unsigned long values
  outside 32 bits -> __LONG_MAX__ forms or the truncated sign-extended value; anything else is a generator error);
  `ilp32_intc` (INT64_C, INTMAX_C `c ## LL`); `define()` writes `#if defined __ILP32__ / ILP32 / #else / tables / #endif`.
- emit.rs `macro_def` and s05.rs `@@intc` use it; macro-alias path (SSIZE_MAX as LONG_MAX) takes `compiler_value`.
- `@@ilp32` inline token (s05) used by bits/wordsize.h.in: __WORDSIZE 32/64; __SYSCALL_WORDSIZE by __x86_64__.
- sys/sysmacros.h.in: the `>> 32` / `<< 32` of gnu_dev_major/makedev in unsigned long long (they failed -m32).
- `spec/tools/header_checks/data_model.py`: twins (+ FILE64 == 8 bytes), limits (value, promoted type, #if, == compiler
  macro, INTn_C type, __WORDSIZE), widths (C2x, C only), formats (printf/scanf every PRI/SCN under -Wformat -Werror),
  alone (every slice header under -m32; link.h excluded: x86-64 audit types hold __int128, i386 has none), each in
  amd64 and m32, gcc/g++/clang-19/clang++-19. `header_check.py --only "data model|compiler types"` on keke: 0 failed.

## Decisions in force (to write into D-X.290)
- Left on the ABI's `long` on purpose: int_fast16/32_t (+limits "l", ILP32 limits from __LONG_MAX__), register_t,
  off_t/ino_t/time_t/clock_t/dev_t and the other word-sized types (4 bytes under ILP32, as the i386 psABI's long),
  sig_atomic_t, __syscall_slong_t/__kernel_long_t (x32's kernel long is 64-bit: x32 not targeted), Lmid_t.
  Structure layouts and ioctl numbers stay x86-64's (no 32-bit library). __WORDSIZE_TIME64_COMPAT32 unchanged.
- link.h under i386: rejected (__int128 in La_x86_64_regs), named in the check's I386_REJECTS.
- INFORMATIONAL: clang -std=gnu2x with clang's <limits.h> first: our <limits.h> redefines BOOL_WIDTH (-Wmacro-redefined),
  both models; pre-existing, not this story.
- Refused command (hook): a heredoc in a command that also ran ssh; redone as a scratch-file script + separate ssh.

## Next steps (exact)
1. Rewrite records/decisions/D-X/D-X.290.toml body: add the data-model paragraph (switch, lists above, reasons); tests
   += data_model.py. Release note: append to docs/release-notes.d/HEADERS-SIZE-TYPE-M32.md? No: new
   docs/release-notes.d/HEADERS-M32-DATA-MODEL.md.
2. Rust unit tests in xtask/src/headers/tests.rs for `ilp32_value` (PRId64 -> "lld", PRIxPTR -> "x", LONG_MAX,
   PAGE_MASK 18446744073709547520 -> 4294963200UL, bad value -> Err) and `compiler_type("u_int64_t")`.
3. Plants file handoff/HEADERS-M32-DATA-MODEL.plants (docs/plants.md format), one per rule, each caught by
   `python3 spec/tools/header_check.py --only "data model"` after `cargo xtask headers-gen` (check docs/plants.md for how
   a generator plant regenerates): (a) datamodel.rs PRI "ll" -> "l" (formats), (b) COMPILER_VALUES SIZE_MAX ->
   a hard-coded 18446744073709551615UL (limits), (c) "quad_t" arm removed (twins), (d) ILP32 const -> "0" (WORDSIZE
   / limits), (e) "off64_t" arm removed (FILE64), (f) sysmacros `unsigned long long int) __dev` -> `unsigned long int)
   __dev` (alone). Run `cargo xtask plants`; commit results as handoff/HEADERS-M32-DATA-MODEL-plants.txt.
4. cargo xtask clippy, precheck; gate `headers-m32-data-model-gate` (jobrun, developer-flow step 4); plants job
   `headers-m32-data-model-plants`. Then report json, `ops handback-check`, hand-back with JOBS: both labels.
