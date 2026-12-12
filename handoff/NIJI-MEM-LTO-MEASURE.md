# NIJI-MEM-LTO-MEASURE: niji-mem inside LTO gains nothing measured (no code change)

Branch `task/niji-mem-lto-measure`. The variant (60738fbd4) and its revert (bdfa37321) are both on the branch, so the
net diff against next is this note and its report only.

## Premise check (true, but it costs nothing measured)

On rustc 1.99.1 a `#![no_builtins]` crate stays out of LTO. Toy probe on mei, fat LTO, staticlib: the control leaf
crate merged into the one LTO object and its function was internalised. The `no_builtins` leaf kept its own archive
member and its function stayed global. So niji-mem's loops are never inlined into their callers after link.

## Which functions need the guard

- Need it: `copy_u8`/`copy_i32`, `copy_back_*`, `move_*` and `fill_*`. Each is a load/store or store loop that
  LLVM's loop idiom recogniser can rewrite into a memcpy/memmove/memset call, and in the product that call would
  reach the library's own export.
- Don't need it: `find_u8`, `compare_u8` and `compare_i32` (and the `words`/`zero_bytes` helpers). LLVM has no
  memchr or memcmp loop idiom, and the XOR-OR block test is not an icmp chain that MergeICmps would fold.
- The variant moved exactly these into `niji::bytes::scan`, so they join LTO. The guarded loops stayed in niji-mem.

## Measured (release products, fat LTO, `cargo xtask bench --counters-only --count-runs 3`, mei, instructions:u per call)

| set | rows | equal | fewer instr | more instr |
|---|---|---|---|---|
| cbench_hot + cbench_memref + cbench_startup | 180 | 170 | 0 | 10 |

Rows that moved (base origin/next 207202317 -> variant 60738fbd4):

| row | base | variant | delta |
|---|---|---|---|
| cbench_hot setenv_getenv_2000 | 18902.7 | 18904.3 | +1.6 |
| cbench_hot unsetenv_miss_2000 | 12331.8 | 12332.4 | +0.6 |
| cbench_memref memchr_64k | 5165.4 | 5166.0 | +0.6 |
| cbench_memref memcmp_64k | 8247.5 | 8248.5 | +1.0 |
| cbench_memref memcpy_64k | 84.5 | 85.9 | +1.4 |
| cbench_memref memmove_64k | 5726.2 | 5727.0 | +0.8 |
| cbench_memref memset_64k | 32.4 | 33.0 | +0.6 |
| cbench_memref strlen_64k | 4662.1 | 4662.7 | +0.6 |
| cbench_memref strnlen_64k | 5705.1 | 5705.7 | +0.6 |
| cbench_startup startup_kinstr_c | 140728.0 | 140729.0 | +1.0 |

`getline_80` (213.3) and `getline_long` (6401.9) are equal. Every moved row is +0.6 to +1.6 instructions on a path
whose code the variant did not touch (the machine kernels), so I read them as per-call averaging noise, not an
effect. Either way, no row gains. Time was not booked: the brief's decision rule was already answered by the
instruction counts.

## Why nothing moves

None of the hot byte paths reach niji-mem:
- memcpy, memmove, mempcpy and memset use the machine kernels (`hot::move_bytes`/`set_bytes`, D-4.22).
- memchr, memcmp, bcmp and `__memcmpeq` use `liella_machine_memchr`/`memcmp` (D-4.17).
- getdelim/getline pass the C layer's vector memchr to `read_until_with` (GETDELIM).

niji-mem is left with the wmem* functions (no cbench row) and the core's internal `bytes::copy`/`fill`/`compare`
callers.

## Decisions in force / not to redo

- D-4.11 unchanged. Splitting niji-mem so its scan and compare loops join LTO was measured at zero gain. Don't
  re-measure it unless a hot path starts calling niji-mem again (e.g. a wmem* row is added, or a byte kernel moves
  back to Rust).
- Existing guard check: `xtask/src/copies.rs` (the internal entries never call a mem* name). It doesn't look at
  niji-mem's own functions. That wasn't needed here, because nothing landed.

## Next step

None for this story. If wide-character rows are ever wanted, add a `wmemcmp`/`wmemcpy` row to cbench_memref first;
only then is niji-mem on a measured path.
