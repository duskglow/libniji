# RELRO-STRPOOL-CORE (docs/plans/RELRO-TABLES.md S2): handoff

Branch `task/relro-strpool-core-2` (continues `task/relro-strpool-core`); head: the commit carrying this note; jobs
relro-strpool-core-2-gate2 and -plants2 on it (gate and plants on ab9422618 green: 10,613 tests, 7/7 CAUGHT; later commits:
handoff only). Role: keke:~/w/n1 (Zen 1, EPYC 7551). The branch's diff against next is the story's files only
(checked against origin/next e44b1489c: 19 files, crates/core, crates/kernel strpool, xtask so/errno, spec/errno, handoff).

## Second leg (review CR-RELRO-STRPOOL-CORE-R1, both blocking findings fixed)

* **One column helper (blocking 1).** `niji_kernel::const_column!(TABLE, |row| expr)` takes a column of a const
  table at build time as an array sized by the table; all six split sites (tunables, ASCII equivalents, portable
  names, resolver type/class/rcode/opcode/option) use it and every size is `TABLE.len()`. The six private const
  fns are gone. A macro, not a const fn: a const fn cannot take the per-table projection (no const closures).
* **c_text exact (blocking 2).** `niji_kernel::strpool::c_text` (moved from dns/text.rs): the build fails unless
  the last byte is the only NUL (`b"A"`, `b""`, inner NULs). Proven by a `compile_fail` doctest (`b"A"`) and
  `c_text_takes_exactly_one_nul_at_the_end`; plants c-text-no-nul (the reviewed defect) and c-text-inner-nul.
* **Lookups (review note, taken cheaply).** `Pool::find` (first row equal) and `Pool::search_sorted` (binary
  search) replace the tunable name scan and the portable-name binary search. The key-column lookups
  (`keys.iter().position` + `get`/`get_c`: sym_name, p_rcode, p_option, derived_translit) stay as they are: one
  line each, no shared helper gains anything yet; revisit in S4.
* Plants: handoff/RELRO-STRPOOL-CORE-2-plants.txt (7: the 5 new or moved ones, and two unchanged-code ones rerun).

## Measured (first leg, Zen 1; this leg changes no emitted data: the pools' text and rows are the same consts)

RELRO 6 -> **5** pages (span 16,952 bytes, 568 over the 4-page line); string-table words 598 -> 327; start
faults fast 47 -> 46, release 45 -> 44. Bounds: `LIBC_RELRO_PAGES` 5, `LIBC_RELRO_STRING_WORDS` 327.
Skylake-SP not measured. The RELRO bound applies on every libc.so.6 link (`LibcSoChecks::relro_pages`).

## Open (non-blocking review notes, not done in this leg)

* docs/plans/RELRO-TABLES.md section 3 still gives the S2 forecast (6 -> 4, S1+S2+S3 16,328 bytes); add the
  measured 6 -> 5 / 16,952 bytes to the S2 row.
* crates/core/tests/data/hot_text_bounds.tsv: the DYN_TRUE_BOUND comment should name the measuring host (Zen 1)
  and that Skylake-SP was not measured.
* spec/errno/: the pinned UAPI headers name GPL-2.0 WITH Linux-syscall-note; the tree carries neither text
  (spec/cldr and spec/unicode ship theirs). Needs the licence texts from a non-libc source.
* `affected` rows for `spec/errno/` -> `errno-gen-check`: outside the Touches; static runs the check.

## Next step

Land S2 once this leg's gate and plants are green. Then S3 (switch tables) for the 4th page; S4 (T7, T8 in
crates/legacy and crates/boundary) uses `const_column!` and `c_text`.
