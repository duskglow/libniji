# LIBC-SO-STATICS-DIRECT: GOT reads of libc.so.6's own statics, measured by build profile

Branch `task/libc-so-statics-direct`, base `3a05e4b2b` (next). No build change: the measurement below answers the
premise (flag #11186); the one code change is the release check `xtask/src/gotdata.rs` (below). Host keke, role n4. Jobs: `libc-so-statics-direct-so0` (`cargo xtask so`, the default
`fast` profile), `libc-so-statics-direct-sorel0` (`NIJI_FULL_PROFILE=1 cargo xtask so`, the `release` profile that
`cargo xtask bench` and the packages build), `libc-so-statics-direct-counts` (the count below, from both products). Final head (6987bcb12): `-gate3`, `-plants3`
(3 plants), `-relcheck3` (the check on a release build). `xtask/src/gotdata.rs` is in `affected`'s
`STATIC_CHECKERS` (it names csys symbols).

## Method

Every `R_X86_64_GOTPCREL`/`GOTPCRELX`/`REX_GOTPCRELX` relocation of `libc.a` (after the `so` passes, the same
objects `libc.so.6` is linked from), classified by the target's symbol type in the archive (FUNC/OBJECT) and by
whether `libc.so.6` exports the name (`readelf --dyn-syms`). A data GOT load becomes `lea sym(%rip)` + the access
after the linker relaxes it: one instruction more than a direct `mov sym(%rip)`. A relaxed GOT call is
`addr32 call`: the same instruction count, one byte longer.

## Counts (relocations in libc.a)

| target | fast (thin LTO, 16 CGUs) | release (fat LTO, 1 CGU) |
|---|---|---|
| internal data (OBJECT, not exported) | 3147 | 120 |
| of those, Rust-defined statics (`_R...`) | ~3000 (`thread::OWNED_HERE` 802, `global_locale::C` 156, `heap::DEBUG` 70, `mode::ALONE` 30, ...) | **0** |
| exported data (`__libc_single_threaded` 111, `environ` 92, `stdin`/`stdout`/`stderr`, ...) | 379 | 345 (must stay: copy relocations) |
| function calls/jumps via GOT (relaxed to `addr32 call`) | 20569 | 7215 |

Release's 120 internal data loads all name C/assembly-defined objects (`niji_machine_*` tunables, `__rseq_offset`,
`__rseq_size`, `__libc_stack_end`, `_res`) or linker-defined symbols (`__init_array_start`, `_end`, ...). Their
sites (157 `lea` in the linked `libc.so.6`) are cold or once per process: `cpu::init_with`,
`dispatch::resolve_fold_slow`, `runtime::start`, `fork`, `aio`, and the large-copy entries (`copy_large`,
`move_large`, `fill_large`, `niji_hot_*_rest`: one `avx2` flag read per large copy).

Hot rows in the release product, read from the disassembly: `malloc` tests the heap's debugging word with
`mov DEBUG+0x30(%rip),%eax` (direct; the fast build has `lea DEBUG(%rip)` + `mov 0x30(%rax)`); every read of the
mode byte `ALONE` is `movzbl ALONE(%rip)` / `movb $0, ALONE(%rip)` (the fast build: 30 `lea ALONE`).

## What this means for the brief

- The premise (HEAP-LARGE-MODE-2's 17655 relaxed GOT calls, the 4-instruction mode read) was measured on the
  `fast` products. The shipped and benchmarked product already reads all of its Rust statics directly: fat LTO
  makes them internal. Nothing on the malloc/free, mode-byte or stdio-lock rows is left to gain in `release`.
- The `fast` products cannot be fixed with stable rustc 1.99.1. `-Crelocation-model=pie` does not make another
  crate's static direct: the interpreter's `pie` archive (`ld-pie/fast/libld_so.a`) still has 218 internal data GOT
  loads, `ALONE` and `OWNED_HERE` among them. Hidden default visibility and direct access to external data are
  nightly-only flags (`-Z`). Fat LTO is the profile `fast` exists to avoid.
- Instruction profiles of hot paths (probe counts, step traces) should run on `NIJI_FULL_PROFILE=1` products: the
  `fast` products add one `lea` to every read of another crate's static, so they overstate those paths.

## Done after the coordinator's answer to #11186

- No change to the build. The release ratchet: `xtask/src/gotdata.rs` (D-X.244), run by `cargo xtask so` for the
  `release` profile after libc.so.6's link. Every GOT relocation of `libc-so-input.a` whose target is neither a
  function nor exported must name an `ALLOWED` object (the C, assembly and linker names above, grouped with their
  reasons; the second leg types targets from libc.so.6's own `.symtab`: `handoff/LIBC-SO-STATICS-DIRECT-2.md`); a Rust-mangled target always fails. On the final head's release build
  (`libc-so-statics-direct-relcheck3`): 0 Rust statics, 345 exported-data and 141 named loads kept. Exported data is counted, not listed (copy relocations). Plants:
  `handoff/LIBC-SO-STATICS-DIRECT-plants.txt`.
- Profiling rule: instruction profiles and counts of hot paths use `NIJI_FULL_PROFILE=1` products, never the
  `fast` ones (stated in D-X.244). Proposed one line for the developer-flow reference (liella-ops is read-only to
  task agents, so the coordinator applies it): "Profile and count hot paths on NIJI_FULL_PROFILE=1 products: the fast
  profile reads other crates' statics through the GOT (+1 instruction per read, D-X.244)."

## Not done

- The 120 C/assembly data loads could become direct only by defining those objects in Rust. They are cold: not worth it.

## Next step

None.
