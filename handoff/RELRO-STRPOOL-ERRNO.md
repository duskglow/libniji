# RELRO-STRPOOL-ERRNO (docs/plans/RELRO-TABLES.md S1): handoff

Branch `task/relro-strpool-errno`, code head 2f0d1d081 (later commits: handoff only). Role: keke:~/w/n1 (Zen 1).

## Done

* `niji_kernel::strpool` (D-X.1001): `str_pool!(Name = SRC)` over a `const [&str; N]` (build-time only; `""` is an
  absent row) gives `Pool::TEXT` (NUL-terminated strings back to back, `.rodata`) and `Pool::ROWS` (`(u16 offset,
  u16 len)`); `get` / `get_c` / `addr` read a row; `strpool::mismatch` is the run-time readback (string, C string,
  address) for every row.
* `Pool::addr` (this leg): C callers that return only the address (strerror, strerror_r, strerrordesc_np,
  strerrorname_np) take the row's offset without the text bounds check; diag's `row()` rejects negatives with the
  same compare. strerror was +7 instructions per call through `get_c`, now +2.
* T2: `cargo xtask errno-gen [--check] [--uapi <dir>]` writes errno_list.rs from the UAPI headers; names are the
  `Names` pool; `Errno::name` is a direct index; `Errno::name_c`, `Errno::name_addr`.
* T1: diag.rs holds only `DESCRIPTION_SRC` (the `Descriptions` pool); names come from the kernel's pool (D-2.16).
* Guard (D-X.1002, amends D-X.224), release `cargo xtask so`: RELRO span <= `LIBC_RELRO_PAGES` (6) and string-table
  words <= `LIBC_RELRO_STRING_WORDS` (598, lowered this leg from 629 to the measured count). The so lines print:
  `RELRO spans 6 pages (0x53d0 bytes; 6 written, 1143 relocated words)`, `string tables ... 598`.
* Bounds (crates/core/tests/data/hot_text_bounds.tsv): `DYN_TRUE_BOUND` =52/50 -> =47/45 (measured, Zen 1, both
  profiles; 2 attributed to this change, 3 not attributed); `DYN_RATIO` true/locale/tool lowered by 2 faults each
  against the reference count (1355 -> 1313, 1410 -> 1380, 1440 -> 1410).
* Plants: handoff/RELRO-STRPOOL-ERRNO-plants.txt (7).

## Measured

| | before (next 6818c6cea) | after |
|---|---|---|
| RELRO span / pages (guard) | 28,888 B / 8 | 21,456 B / 6 |
| string-table words (guard count) | n/a | 598 |
| libc writable pages faulted, ls/sed/gawk --version, en and C, Zen 1 and Skylake-SP | 11 every run | 9 every run |
| strerror(2), instr/call (static, Zen 1; host C library 698) | 23.0 | 25.0 |
| strerror over 0..133 | 27.4 | 29.4 |
| strerrorname_np over 0..133 (host C library 27.0) | 23.9 | 23.9 |

Whole-process fault medians (5 runs; run-to-run spread is about 10) Zen 1 before -> after: ls en 135 -> 136, ls C
117 -> 106, sed en 133 -> 135, sed C 122 -> 114, gawk en 200 -> 194, gawk C 175 -> 170. Skylake-SP: ls en 132 ->
130, ls C 117 -> 112, sed en 139 -> 135, sed C 121 -> 114, gawk en 201 -> 194, gawk C 177 -> 171. The fault maps
were taken with the def42821c products (Pool::addr does not change the data layout).
Scripts and outputs: keke and mei ~/work/RELRO-STRPOOL-ERRNO/ (faults.sh, libcmap.py, strerr.sh, *-zen1.txt,
faults-skx.txt).

## Open

* The dynamic probe's DYN_TRUE drop of 5 was measured on Zen 1 only; the merge base was not measured with the probe.
* hot_text_products also prints `lower the bound to` for the dynamic start system-call rows (24 of 25, 51 of 52);
  not this story's.

## Next step

None for S1 after the final jobs (keke relro-strpool-errno-gate4 under `~/bin/gate 24G`: the 16G gate was stopped at its memory limit twice, peak 17.19 GB; -plants3: 7 of 7 caught; both on 2f0d1d081) are green. S2-S5 are their own stories; each lowers
`LIBC_RELRO_PAGES` / `LIBC_RELRO_STRING_WORDS`.
